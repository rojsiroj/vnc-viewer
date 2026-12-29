use mac_viewer::settings::{Settings, TEMPLATE, find_tailscale};

fn problem(text: &str) -> String {
    Settings::read(text).unwrap_err()
}

#[test]
fn everything_has_a_usual_value() {
    let usual = Settings::read("").unwrap();
    assert_eq!(usual.name, "Mac Viewer");
    assert_eq!(usual.port, 6080);
    assert_eq!(usual.https_port, 443);
    assert_eq!(usual.vnc, "127.0.0.1:5900");
    assert_eq!(usual.tailscale, None);
}

#[test]
fn the_new_file_changes_nothing_and_shows_every_usual_value() {
    let usual = Settings::read("").unwrap();
    assert_eq!(Settings::read(TEMPLATE).unwrap(), usual);
    // Removing the # in front of every setting must work too, and give the same values.
    let lines = TEMPLATE.lines().map(|line| line.strip_prefix('#').unwrap_or(line));
    let shown: Vec<&str> = lines.filter(|line| !line.starts_with(' ')).collect();
    let shown = Settings::read(&shown.join("\n")).unwrap();
    assert_eq!(Settings { tailscale: None, ..shown.clone() }, usual);
    assert!(shown.tailscale.is_some());
}

#[test]
fn reads_changed_values() {
    let text = "# My Mac\n\n name = Studio Mac \nport=7000\nhttps_port = 8443\n\
        vnc = 127.0.0.1:5901\ntailscale = /opt/homebrew/bin/tailscale\n";
    let settings = Settings::read(text).unwrap();
    assert_eq!(settings.name, "Studio Mac");
    assert_eq!(settings.port, 7000);
    assert_eq!(settings.https_port, 8443);
    assert_eq!(settings.vnc, "127.0.0.1:5901");
    assert_eq!(settings.tailscale.as_deref(), Some("/opt/homebrew/bin/tailscale"));
}

#[test]
fn says_which_line_is_wrong() {
    for (text, expected) in [
        ("name = A\nprot = 7000", "Line 2: there's no setting called \"prot\"."),
        ("port = many", "Line 1: \"many\" isn't a port number."),
        ("https_port = 0", "Line 1: \"0\" isn't a port number."),
        ("port", "Line 1: expected something like \"port = 6080\"."),
        ("name =", "Line 1: \"name\" has no value."),
        // The name becomes part of the page.
        ("name = <b>", "Line 1: the name can't contain < > & \" or \\."),
        ("name = A\"", "Line 1: the name can't contain < > & \" or \\."),
    ] {
        assert!(problem(text).starts_with(expected), "{text}: {}", problem(text));
    }
}

#[test]
fn the_address_names_the_port_only_when_it_is_unusual() {
    let origin = |text| Settings::read(text).unwrap().origin("mac.example.ts.net");
    assert_eq!(origin(""), "https://mac.example.ts.net");
    assert_eq!(origin("https_port = 8443"), "https://mac.example.ts.net:8443");
}

#[test]
fn finds_tailscale_from_the_app_or_from_homebrew() {
    let homebrew = "/opt/homebrew/bin/tailscale";
    let app = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
    assert_eq!(find_tailscale(None, |_| true).unwrap(), app);
    assert_eq!(find_tailscale(None, |path| path == homebrew).unwrap(), homebrew);
    assert_eq!(find_tailscale(Some("/my/tailscale"), |_| true).unwrap(), "/my/tailscale");
    // A wrong setting isn't silently replaced by another copy.
    let wrong = find_tailscale(Some("/my/tailscale"), |path| path == app).unwrap_err();
    assert!(wrong.contains("/my/tailscale"), "{wrong}");
    assert!(find_tailscale(None, |_| false).unwrap_err().contains("tailscale.com/download"));
}
