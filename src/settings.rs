//! What can be changed without touching the code: `~/.config/mac-viewer/settings.conf`.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The file that `install` creates. Its settings are comments that show the usual values.
pub const TEMPLATE: &str = include_str!("../settings.example.conf");

/// Where Tailscale's program is: from its website or the App Store, and from Homebrew.
const TAILSCALE: [&str; 3] = [
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/local/bin/tailscale",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    pub https_port: u16,
    pub port: u16,
    pub vnc: String,
    pub tailscale: Option<String>,
}

impl Settings {
    /// Reads lines like `port = 6080`. Settings that aren't there keep their usual value.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut settings = Self {
            name: "Mac Viewer".into(),
            https_port: 443,
            port: 6080,
            vnc: "127.0.0.1:5900".into(),
            tailscale: None,
        };
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if !line.is_empty() && !line.starts_with('#') {
                settings.change(line).map_err(|error| format!("Line {}: {error}", index + 1))?;
            }
        }
        Ok(settings)
    }

    fn change(&mut self, line: &str) -> Result<(), String> {
        let (setting, value) =
            line.split_once('=').ok_or("expected something like \"port = 6080\".")?;
        let (setting, value) = (setting.trim(), value.trim());
        if value.is_empty() {
            return Err(format!("\"{setting}\" has no value."));
        }
        match setting {
            "name" if value.contains(['<', '>', '&', '"', '\\']) => {
                return Err("the name can't contain < > & \" or \\.".into());
            }
            "name" => self.name = value.into(),
            "https_port" => self.https_port = port(value)?,
            "port" => self.port = port(value)?,
            "vnc" => self.vnc = value.into(),
            "tailscale" => self.tailscale = Some(value.into()),
            _ => return Err(format!("there's no setting called \"{setting}\".")),
        }
        Ok(())
    }

    pub fn file() -> Result<PathBuf, String> {
        let home = std::env::home_dir().ok_or("Can't find your home folder.")?;
        Ok(home.join(".config/mac-viewer/settings.conf"))
    }

    /// Reads the settings file. Without one, everything has its usual value.
    pub fn load() -> Result<Self, String> {
        let file = Self::file()?;
        let text = match fs::read_to_string(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            text => text.map_err(|error| format!("Can't read {}: {error}", file.display()))?,
        };
        Self::read(&text).map_err(|error| format!("{}\n{error}", file.display()))
    }

    /// The address to open, for this Mac's name on the Tailscale network.
    pub fn origin(&self, name: &str) -> String {
        match self.https_port {
            443 => format!("https://{name}"),
            port => format!("https://{name}:{port}"),
        }
    }
}

fn port(value: &str) -> Result<u16, String> {
    let port = value.parse().ok().filter(|port| *port > 0);
    port.ok_or_else(|| format!("\"{value}\" isn't a port number."))
}

/// `chosen` comes from the settings.
pub fn find_tailscale(
    chosen: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> Result<String, String> {
    if let Some(chosen) = chosen {
        return exists(chosen)
            .then(|| chosen.into())
            .ok_or_else(|| format!("Tailscale isn't at {chosen}. Correct it in the settings."));
    }
    TAILSCALE.into_iter().find(|path| exists(path)).map(Into::into).ok_or_else(|| {
        "Can't find Tailscale. Get it from https://tailscale.com/download and sign in first.".into()
    })
}
