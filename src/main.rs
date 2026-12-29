use std::net::Ipv4Addr;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use mac_viewer::install::{install, uninstall};
use mac_viewer::server::{Config, router};
use mac_viewer::settings::{Settings, find_tailscale};
use tokio::net::TcpListener;

const USAGE: &str = "\
Usage:
  mac-viewer install     Start at login, with a private Tailscale address.
                         Run it again after changing the settings.
  mac-viewer uninstall   Undo that
  mac-viewer serve --origin URL [--port PORT] [--vnc ADDRESS]
                         Run it here, for development

Settings: ~/.config/mac-viewer/settings.conf (install creates it)";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.first().map(String::as_str) {
        Some("install") => install(),
        Some("uninstall") => uninstall(),
        Some("serve") => serve(&arguments[1..]).await,
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(options: &[String]) -> Result<(), String> {
    let Settings { name, mut port, mut vnc, tailscale, .. } = Settings::load()?;
    // Without it, everything works except telling how the phone is connected.
    let tailscale =
        find_tailscale(tailscale.as_deref(), |path| Path::new(path).exists()).unwrap_or_default();
    let mut origin = None;
    for option in options.chunks(2) {
        match option {
            [name, value] if name == "--origin" => origin = Some(value.clone()),
            [name, value] if name == "--port" => {
                port = value.parse().map_err(|_| format!("Not a port number: {value}"))?;
            }
            [name, value] if name == "--vnc" => vnc = value.clone(),
            _ => return Err(USAGE.into()),
        }
    }
    let origin = origin.ok_or(USAGE)?;

    // Only this Mac can connect. Tailscale Serve is the one way in from other devices.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| format!("Can't listen on port {port}: {error}"))?;
    println!("Serving {origin} on 127.0.0.1:{port}");
    let config = Config { origin, vnc, ping_every: Duration::from_secs(15), tailscale, name };
    axum::serve(listener, router(config)).await.map_err(|error| error.to_string())
}
