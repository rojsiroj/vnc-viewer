//! Starts the helper at login, and gives it a private address on the user's Tailscale network.

use std::fs;
use std::io;
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use crate::settings::{Settings, TEMPLATE, find_tailscale};

const LABEL: &str = "local.mac-viewer";

/// This Mac's address on the Tailscale network.
#[derive(Debug)]
pub struct TailscaleName {
    pub name: String,
    /// Whether HTTPS certificates are turned on for the network.
    pub https: bool,
}

/// Reads the output of `tailscale status --json`.
pub fn tailscale_name(status_json: &str) -> Option<TailscaleName> {
    let status: serde_json::Value = serde_json::from_str(status_json).ok()?;
    let name = status["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    let https = status["CertDomains"].as_array().is_some_and(|domains| !domains.is_empty());
    (!name.is_empty()).then(|| TailscaleName { name: name.into(), https })
}

/// The address that an earlier installation's login item contains.
pub fn origin_in(login_item: &str) -> Option<String> {
    let start = login_item.find("<string>https://")? + "<string>".len();
    let origin = login_item[start..].split('<').next()?;
    Some(origin.into())
}

fn https_port(origin: &str) -> &str {
    origin.trim_start_matches("https://").split_once(':').map_or("443", |(_, port)| port)
}

/// What already uses the address, according to `tailscale serve status --json`. `None` when it's
/// free, or already leads to our own `port`.
pub fn used_by_another(
    status_json: &str,
    name: &str,
    https_port: u16,
    port: u16,
) -> Option<String> {
    let status: serde_json::Value = serde_json::from_str(status_json).ok()?;
    if let Some(target) = status["TCP"][https_port.to_string()]["TCPForward"].as_str() {
        return Some(target.into());
    }
    let handler = &status["Web"][format!("{name}:{https_port}")]["Handlers"]["/"];
    let target = ["Proxy", "Path", "Text"].iter().find_map(|kind| handler[kind].as_str())?;
    (target != format!("http://127.0.0.1:{port}")).then(|| target.into())
}

/// The launchd settings that run the helper at login and restart it if it stops.
pub fn login_item(binary: &Path, origin: &str, log: &Path) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let binary = escape(&binary.to_string_lossy());
    let origin = escape(origin);
    let log = escape(&log.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{binary}</string>
    <string>serve</string>
    <string>--origin</string>
    <string>{origin}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>30</integer>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
    )
}

struct Places {
    binary: PathBuf,
    login_item: PathBuf,
    log: PathBuf,
    /// launchd's name for the user's own login session.
    session: String,
}

impl Places {
    fn find() -> Result<Self, String> {
        let home = std::env::home_dir().ok_or("Can't find your home folder.")?;
        let user = fs::metadata(&home).map_err(|error| error.to_string())?.uid();
        Ok(Self {
            binary: home.join(".local/bin/mac-viewer"),
            login_item: home.join(format!("Library/LaunchAgents/{LABEL}.plist")),
            log: home.join("Library/Logs/mac-viewer.log"),
            session: format!("gui/{user}"),
        })
    }

    /// The address of the installation that is there now, if any.
    fn installed_origin(&self) -> Option<String> {
        origin_in(&fs::read_to_string(&self.login_item).ok()?)
    }

    fn stop_login_item(&self) {
        // This fails when it isn't running, which is fine.
        let _ = launchctl(&["bootout", &format!("{}/{LABEL}", self.session)]);
    }
}

fn launchctl(arguments: &[&str]) -> io::Result<bool> {
    Ok(Command::new("/bin/launchctl").args(arguments).output()?.status.success())
}

pub fn install() -> Result<(), String> {
    let settings = Settings::load()?;
    let port = settings.port;
    let tailscale = find_tailscale(settings.tailscale.as_deref(), |path| Path::new(path).exists())?;
    let ask = |arguments: &[&str]| match Command::new(&tailscale).args(arguments).output() {
        Ok(output) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        Err(error) => Err(format!("Can't run {tailscale}: {error}")),
    };
    let TailscaleName { name, https } = tailscale_name(&ask(&["status", "--json"])?)
        .ok_or("Tailscale isn't signed in. Open it, sign in, and run this again.")?;
    let origin = settings.origin(&name);

    let places = Places::find()?;
    let earlier = places.installed_origin();
    if earlier.as_deref() != Some(&origin) {
        let status = ask(&["serve", "status", "--json"])?;
        if let Some(other) = used_by_another(&status, &name, settings.https_port, port) {
            return Err(format!(
                "{origin} already leads to {other}.\nChoose another https_port, such as 8443, in {}.",
                create_settings()?.display()
            ));
        }
    }
    let settings_file = create_settings()?;
    copy_program(&places.binary).map_err(|error| format!("Can't copy the program: {error}"))?;
    places.stop_login_item();
    let answers = || TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok();
    if !eventually(|| !answers()) {
        return Err(format!(
            "Another program is using port {port}. Choose another port in {}.",
            settings_file.display()
        ));
    }
    let item = login_item(&places.binary, &origin, &places.log);
    fs::create_dir_all(places.login_item.parent().unwrap())
        .and_then(|()| fs::write(&places.login_item, item))
        .map_err(|error| format!("Can't write the login item: {error}"))?;
    let path = places.login_item.to_string_lossy();
    // launchd refuses a new copy until it has finished with the old one.
    if !eventually(|| launchctl(&["bootstrap", &places.session, &path]).unwrap_or(false)) {
        return Err(format!("macOS didn't accept the login item {path}."));
    }
    if !eventually(answers) {
        return Err(format!("The helper didn't start. See {}.", places.log.display()));
    }
    println!("The helper is running, and starts when you log in.");

    if let Some(earlier) = earlier.filter(|earlier| https_port(earlier) != https_port(&origin)) {
        ask(&["serve", &format!("--https={}", https_port(&earlier)), "off"])?;
    }
    if !https {
        println!(
            "HTTPS is off in your Tailscale network, so Tailscale shows a link to turn it on."
        );
        println!("Open the link on any device. This continues by itself afterwards.");
    }
    let served = Command::new(&tailscale)
        .args(["serve", "--bg", &format!("--https={}", settings.https_port), &port.to_string()])
        .status()
        .is_ok_and(|status| status.success());
    if !served {
        return Err("Tailscale didn't accept the address. See its message above.".into());
    }
    if TcpStream::connect(&settings.vnc).is_err() {
        println!("Screen Sharing is off. Turn it on in System Settings > General > Sharing.");
    }
    println!("Settings: {}", settings_file.display());
    println!("Open {origin} on your phone. It needs Tailscale too.");
    Ok(())
}

/// Creates the settings file if there is none.
fn create_settings() -> Result<PathBuf, String> {
    let file = Settings::file()?;
    if !file.exists() {
        fs::create_dir_all(file.parent().unwrap())
            .and_then(|()| fs::write(&file, TEMPLATE))
            .map_err(|error| format!("Can't write {}: {error}", file.display()))?;
    }
    Ok(file)
}

pub fn uninstall() -> Result<(), String> {
    let places = Places::find()?;
    // Turns off only the address that `install` made. `serve reset` would also remove any others.
    let address_is_off = places.installed_origin().is_none_or(|origin| {
        let chosen = Settings::load().ok().and_then(|settings| settings.tailscale);
        find_tailscale(chosen.as_deref(), |path| Path::new(path).exists()).is_ok_and(|tailscale| {
            Command::new(tailscale)
                .args(["serve", &format!("--https={}", https_port(&origin)), "off"])
                .output()
                .is_ok_and(|output| output.status.success())
        })
    });
    places.stop_login_item();
    for file in [&places.login_item, &places.binary] {
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(format!("Can't remove {}: {error}", file.display()));
            }
            _ => {}
        }
    }
    println!("Mac Viewer is removed. Your settings are still in {}.", Settings::file()?.display());
    if !address_is_off {
        println!(
            "Tailscale didn't say that the address is off. Check it with: tailscale serve status"
        );
    }
    Ok(())
}

/// Replaces the file instead of writing into it, because macOS stops a program that changes while
/// it runs.
fn copy_program(to: &Path) -> io::Result<()> {
    let from = std::env::current_exe()?.canonicalize()?;
    if to.canonicalize().is_ok_and(|to| to == from) {
        return Ok(());
    }
    fs::create_dir_all(to.parent().unwrap())?;
    let new = to.with_extension("new");
    fs::copy(from, &new)?;
    fs::rename(new, to)
}

/// Tries for up to 10 seconds.
fn eventually(mut check: impl FnMut() -> bool) -> bool {
    (0..40).any(|_| {
        let done = check();
        if !done {
            sleep(Duration::from_millis(250));
        }
        done
    })
}
