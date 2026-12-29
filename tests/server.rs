use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::time::Duration;

use futures_util::StreamExt;
use mac_viewer::server::{Config, router};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message};

const ORIGIN: &str = "https://mac-viewer.example.ts.net";
const SOON: Duration = Duration::from_secs(5);

async fn start_helper(vnc: String) -> SocketAddr {
    start_helper_with(vnc, Duration::from_secs(30)).await
}

async fn start_helper_with(vnc: String, ping_every: Duration) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(Config {
        origin: ORIGIN.into(),
        vnc,
        ping_every,
        tailscale: "/usr/bin/false".into(),
        name: "Studio Mac".into(),
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

async fn get(address: SocketAddr, path: &str) -> String {
    get_with(address, path, "").await
}

/// Sends the path exactly as written, which an HTTP library would tidy up first.
async fn get_with(address: SocketAddr, path: &str, header: &str) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n{header}\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).await.unwrap();
    String::from_utf8_lossy(&reply).into_owned()
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

async fn open_socket(address: SocketAddr, origin: Option<&str>) -> Result<Socket, Error> {
    let mut request = format!("ws://{address}/websockify").into_client_request().unwrap();
    if let Some(origin) = origin {
        request.headers_mut().insert("Origin", origin.parse().unwrap());
    }
    tokio_tungstenite::connect_async(request).await.map(|(socket, _)| socket)
}

fn refused_with(result: Result<Socket, Error>) -> u16 {
    match result {
        Err(Error::Http(response)) => response.status().as_u16(),
        Err(other) => panic!("expected an HTTP refusal, got {other}"),
        Ok(_) => panic!("expected an HTTP refusal, but the socket opened"),
    }
}

#[tokio::test]
async fn serves_the_page_and_only_lets_it_load_its_own_files() {
    let reply = get(start_helper("127.0.0.1:1".into()).await, "/").await.to_lowercase();
    assert!(reply.starts_with("http/1.1 200"), "{reply}");
    assert!(reply.contains("content-type: text/html"), "{reply}");
    assert!(reply.contains("content-security-policy: default-src 'self'"), "{reply}");
    assert!(reply.contains("frame-ancestors 'none'"), "{reply}");
}

/// Until the page's script runs, the browser itself would send the form: into the address.
#[tokio::test]
async fn a_half_loaded_page_can_not_put_the_password_in_the_address() {
    let reply = get(start_helper("127.0.0.1:1".into()).await, "/").await;
    assert!(reply.contains("form-action 'none'"), "{reply}");
    let button = reply.split("<button").find(|part| part.contains("id=\"connect\"")).unwrap();
    assert!(button.split('>').next().unwrap().contains(" disabled"), "{button}");
}

#[tokio::test]
async fn shows_the_name_from_the_settings_on_the_page_and_the_home_screen() {
    let address = start_helper("127.0.0.1:1".into()).await;
    let page = get(address, "/").await;
    assert!(page.contains("<title>Studio Mac</title>"), "{page}");
    assert!(page.contains("<h1>Studio Mac</h1>"), "{page}");
    let manifest = get(address, "/manifest.webmanifest").await;
    let manifest: serde_json::Value =
        serde_json::from_str(manifest.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(manifest["name"], "Studio Mac");
    assert_eq!(manifest["short_name"], "Studio Mac");
}

#[tokio::test]
async fn the_page_knows_nobody_s_username() {
    let page = get(start_helper("127.0.0.1:1".into()).await, "/").await;
    let field = page.split("<input").find(|part| part.contains("id=\"username\"")).unwrap();
    assert!(!field.split('>').next().unwrap().contains("value="), "{field}");
}

#[tokio::test]
async fn serves_scripts_as_javascript() {
    let address = start_helper("127.0.0.1:1".into()).await;
    let reply = get(address, "/vendor/novnc/core/rfb.js").await;
    assert!(reply.starts_with("HTTP/1.1 200"), "{}", &reply[..200]);
    assert!(reply.contains("content-type: text/javascript"), "{}", &reply[..400]);
}

#[tokio::test]
async fn does_not_send_a_file_again_when_the_phone_already_has_it() {
    let address = start_helper("127.0.0.1:1".into()).await;
    let first = get(address, "/vendor/novnc/core/rfb.js").await;
    let tag = first.lines().find_map(|line| line.strip_prefix("etag: ")).expect("an etag");
    let header = format!("If-None-Match: {tag}\r\n");
    let second = get_with(address, "/vendor/novnc/core/rfb.js", &header).await;
    assert!(second.starts_with("HTTP/1.1 304"), "{}", &second[..200]);
    assert!(second.len() < 1000, "the file was sent again");
}

#[tokio::test]
async fn unknown_paths_and_files_outside_the_page_are_not_found() {
    let address = start_helper("127.0.0.1:1".into()).await;
    for path in ["/missing.js", "/../Cargo.toml", "/%2e%2e/Cargo.toml", "/vendor"] {
        let reply = get(address, path).await;
        assert!(reply.starts_with("HTTP/1.1 404"), "{path}: {reply}");
    }
}

#[tokio::test]
async fn lists_every_file_so_the_phone_can_keep_the_page() {
    let address = start_helper("127.0.0.1:1".into()).await;
    let reply = get(address, "/files.json").await;
    let list = reply.split("\r\n\r\n").nth(1).unwrap();
    let files: Vec<String> = serde_json::from_str(list).expect("a JSON list");
    for expected in ["index.html", "app.js", "vendor/novnc/core/rfb.js"] {
        assert!(files.iter().any(|file| file == expected), "{expected} is missing");
    }
    for file in files {
        let reply = get(address, &format!("/{file}")).await;
        assert!(reply.starts_with("HTTP/1.1 200"), "{file}");
    }
}

#[tokio::test]
async fn refuses_sockets_from_other_websites() {
    let address = start_helper("127.0.0.1:1".into()).await;
    assert_eq!(refused_with(open_socket(address, Some("https://example.com")).await), 403);
    assert_eq!(refused_with(open_socket(address, None).await), 403);
}

#[tokio::test]
async fn says_when_screen_sharing_is_off() {
    // Port 1 is reserved, so no other test can start listening on it.
    let address = start_helper("127.0.0.1:1".into()).await;
    let mut socket = open_socket(address, Some(ORIGIN)).await.unwrap();
    let message = timeout(SOON, socket.next()).await.unwrap().unwrap().unwrap();
    let Message::Close(Some(frame)) = message else { panic!("expected a close, got {message:?}") };
    assert_eq!(u16::from(frame.code), 4001);
}

#[tokio::test]
async fn closes_the_page_side_when_the_mac_disconnects() {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = start_helper(vnc.local_addr().unwrap().to_string()).await;
    let mut socket = open_socket(address, Some(ORIGIN)).await.unwrap();
    drop(vnc.accept().await.unwrap());
    let ended = timeout(SOON, async {
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
    });
    assert!(ended.await.is_ok(), "the page was left waiting");
}

#[tokio::test]
async fn disconnects_from_the_mac_when_the_page_closes() {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = start_helper(vnc.local_addr().unwrap().to_string()).await;
    let socket = open_socket(address, Some(ORIGIN)).await.unwrap();
    let (mut stream, _) = vnc.accept().await.unwrap();
    drop(socket);
    let read = timeout(SOON, stream.read(&mut [0; 1])).await;
    assert!(matches!(read, Ok(Ok(0) | Err(_))), "the Mac session was left open");
}

#[tokio::test]
async fn disconnects_from_the_mac_when_the_phone_loses_signal() {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vnc_address = vnc.local_addr().unwrap().to_string();
    let address = start_helper_with(vnc_address, Duration::from_millis(50)).await;
    // This socket stays open but is never read, so it answers no pings.
    let _silent = open_socket(address, Some(ORIGIN)).await.unwrap();
    let (mut stream, _) = vnc.accept().await.unwrap();
    let read = timeout(SOON, stream.read(&mut [0; 1])).await;
    assert!(matches!(read, Ok(Ok(0) | Err(_))), "the Mac session was left open");
}

#[tokio::test]
async fn stays_connected_while_nothing_happens() {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vnc_address = vnc.local_addr().unwrap().to_string();
    let address = start_helper_with(vnc_address, Duration::from_millis(50)).await;
    let mut socket = open_socket(address, Some(ORIGIN)).await.unwrap();
    let (mut stream, _) = vnc.accept().await.unwrap();
    // Reading the socket is what answers the pings, as a browser does by itself.
    let quiet = async {
        while let Some(Ok(message)) = socket.next().await {
            assert!(message.is_ping(), "got {message:?}");
        }
    };
    assert!(timeout(Duration::from_secs(1), quiet).await.is_err(), "the page was disconnected");
    let read = timeout(Duration::from_millis(100), stream.read(&mut [0; 1])).await;
    assert!(read.is_err(), "the Mac was disconnected");
}

#[tokio::test]
async fn a_slow_phone_is_not_cut_off() {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vnc_address = vnc.local_addr().unwrap().to_string();
    let address = start_helper_with(vnc_address, Duration::from_millis(100)).await;
    let mut socket = open_socket(address, Some(ORIGIN)).await.unwrap();
    let _mac = vnc.accept().await.unwrap();
    // While a large picture loads, pings wait behind it. This phone answers five pings late.
    tokio::time::sleep(Duration::from_millis(550)).await;
    let later = async {
        while let Some(Ok(message)) = socket.next().await {
            assert!(message.is_ping(), "got {message:?}");
        }
    };
    assert!(timeout(Duration::from_millis(500), later).await.is_err(), "the phone was cut off");
}

#[test]
fn the_program_is_not_reachable_from_the_network() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut program = Command::new(env!("CARGO_BIN_EXE_mac-viewer"))
        .args(["serve", "--origin", ORIGIN, "--port", &port.to_string()])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let reachable = |host: &str| {
        (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(40));
            std::net::TcpStream::connect((host, port)).is_ok()
        })
    };
    let on_this_mac = reachable("127.0.0.1");

    // A UDP "connection" sends nothing; it only reveals this Mac's network address.
    let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let network = probe.connect("192.0.2.1:9").and_then(|()| probe.local_addr());
    let on_the_network =
        network.is_ok_and(|a| std::net::TcpStream::connect((a.ip(), port)).is_ok());

    program.kill().unwrap();
    program.wait().unwrap();
    assert!(on_this_mac, "the helper did not start");
    assert!(!on_the_network, "the helper is open to the network");
}
