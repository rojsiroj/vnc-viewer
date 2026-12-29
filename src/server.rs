//! Serves the embedded page, and lets only that page open the relay.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use include_dir::{Dir, include_dir};

use crate::relay::relay;

static WEB: Dir = include_dir!("$CARGO_MANIFEST_DIR/web");

/// `form-action 'none'` because a browser that sends the form by itself, before the page's script
/// runs, puts the password in the address.
const PAGE_RULES: &str = "default-src 'self'; img-src 'self' data: blob:; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Clone)]
pub struct Config {
    /// The only address whose page may open the relay, such as `https://mac-viewer.example.ts.net`.
    pub origin: String,
    /// Where Screen Sharing listens, such as `127.0.0.1:5900`.
    pub vnc: String,
    /// How often to check that the page is still there. This also keeps idle connections alive.
    pub ping_every: Duration,
    /// Tailscale's program, which tells how the phone is connected.
    pub tailscale: String,
    /// What the page and its icon on the home screen are called.
    pub name: String,
}

/// The second part is set once pictures must be passed on as they are.
type Shared = (Config, Arc<AtomicBool>);

pub fn router(config: Config) -> Router {
    Router::new()
        .route("/files.json", get(list_files))
        .route("/websockify", get(open_relay))
        .fallback(page_file)
        .with_state((config, Arc::default()))
}

async fn page_file(State((config, _)): State<Shared>, uri: Uri, headers: HeaderMap) -> Response {
    let path = match uri.path() {
        "/" => "index.html",
        path => path.trim_start_matches('/'),
    };
    let Some(file) = WEB.get_file(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let contents = match file.contents_utf8() {
        Some(text) if matches!(path, "index.html" | "manifest.webmanifest") => {
            Cow::from(text.replace("Mac Viewer", &config.name).into_bytes())
        }
        _ => Cow::from(file.contents()),
    };
    let mut hasher = DefaultHasher::new();
    contents.hash(&mut hasher);
    let tag = format!("\"{:x}\"", hasher.finish());
    let common = [
        (header::ETAG, tag.as_str()),
        (header::CACHE_CONTROL, "no-cache"),
        (header::CONTENT_SECURITY_POLICY, PAGE_RULES),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    if headers.get(header::IF_NONE_MATCH).is_some_and(|seen| seen == tag.as_str()) {
        return (StatusCode::NOT_MODIFIED, common).into_response();
    }
    (common, [(header::CONTENT_TYPE, content_type(path))], contents).into_response()
}

/// Every file of the page, so the phone can keep a copy for when the Mac can't be reached.
async fn list_files() -> Response {
    fn add(folder: &Dir, paths: &mut Vec<String>) {
        paths.extend(folder.files().map(|file| file.path().to_string_lossy().into_owned()));
        folder.dirs().for_each(|folder| add(folder, paths));
    }
    let mut paths = Vec::new();
    add(&WEB, &mut paths);
    let list = serde_json::to_string(&paths).expect("paths are plain text");
    ([(header::CONTENT_TYPE, "application/json")], list).into_response()
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("webmanifest") => "application/manifest+json",
        _ => "text/plain; charset=utf-8",
    }
}

async fn open_relay(
    State((config, pass_through)): State<Shared>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    // Browsers let any website open a socket here, so check which page is asking.
    if headers.get(header::ORIGIN).is_none_or(|origin| origin != config.origin.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Tailscale Serve sets this. It becomes an argument of a program, so accept only an address.
    let viewer = headers.get("x-forwarded-for").and_then(|value| value.to_str().ok()?.parse().ok());
    upgrade.on_upgrade(async move |socket| relay(socket, config, viewer, &pass_through).await)
}
