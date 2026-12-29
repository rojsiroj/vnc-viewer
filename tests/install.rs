use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use mac_viewer::install::{login_item, origin_in, tailscale_name, used_by_another};

/// Asks macOS itself to read the login item, and returns one value from it.
fn value(login_item: &str, key: &str) -> String {
    let mut plutil = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    plutil.stdin.take().unwrap().write_all(login_item.as_bytes()).unwrap();
    let output = plutil.wait_with_output().unwrap();
    assert!(output.status.success(), "{key} is missing from:\n{login_item}");
    String::from_utf8(output.stdout).unwrap().trim_end().into()
}

#[test]
fn login_item_starts_the_helper_and_restarts_it() {
    let item = login_item(
        Path::new("/Users/me/A & B <x>/mac-viewer"),
        "https://mac-viewer.example.ts.net",
        Path::new("/Users/me/Library/Logs/mac-viewer.log"),
    );
    assert_eq!(value(&item, "Label"), "local.mac-viewer");
    assert_eq!(value(&item, "ProgramArguments.0"), "/Users/me/A & B <x>/mac-viewer");
    assert_eq!(value(&item, "ProgramArguments.1"), "serve");
    assert_eq!(value(&item, "ProgramArguments.2"), "--origin");
    assert_eq!(value(&item, "ProgramArguments.3"), "https://mac-viewer.example.ts.net");
    assert_eq!(value(&item, "RunAtLoad"), "true");
    assert_eq!(value(&item, "KeepAlive"), "true");
    assert_eq!(value(&item, "ThrottleInterval"), "30");
    assert_eq!(value(&item, "StandardErrorPath"), "/Users/me/Library/Logs/mac-viewer.log");
}

#[test]
fn reads_the_tailscale_name_without_its_final_dot() {
    let status = r#"{"Self":{"DNSName":"mac-viewer.example.ts.net."},
        "CertDomains":["mac-viewer.example.ts.net"]}"#;
    let found = tailscale_name(status).unwrap();
    assert_eq!(found.name, "mac-viewer.example.ts.net");
    assert!(found.https);
}

#[test]
fn notices_when_https_is_off() {
    for domains in ["", r#","CertDomains":null"#, r#","CertDomains":[]"#] {
        let status = format!(r#"{{"Self":{{"DNSName":"mac-viewer.example.ts.net."}}{domains}}}"#);
        assert!(!tailscale_name(&status).unwrap().https, "{status}");
    }
}

#[test]
fn has_no_name_when_tailscale_is_signed_out() {
    assert!(tailscale_name("").is_none());
    assert!(tailscale_name(r#"{"Self":{"DNSName":""}}"#).is_none());
}

#[test]
fn finds_the_address_of_an_earlier_installation() {
    let item = |origin| login_item(Path::new("/x/mac-viewer"), origin, Path::new("/x/log"));
    for origin in ["https://mac.example.ts.net", "https://mac.example.ts.net:8443"] {
        assert_eq!(origin_in(&item(origin)).as_deref(), Some(origin));
    }
    assert_eq!(origin_in("something else"), None);
}

/// Taking an address that already shows something else would break that.
#[test]
fn notices_when_the_address_is_used_by_something_else() {
    let status = r#"{"TCP":{"443":{"HTTPS":true},"5432":{"TCPForward":"127.0.0.1:5432"}},"Web":{
        "mac.example.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}},
        "mac.example.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:6080"}}},
        "mac.example.ts.net:10000":{"Handlers":{"/files":{"Path":"/Users/me/files"}}}}}"#;
    let user = |https_port| used_by_another(status, "mac.example.ts.net", https_port, 6080);
    assert_eq!(user(443).as_deref(), Some("http://127.0.0.1:3000"));
    assert_eq!(user(8443), None, "this is ours");
    assert_eq!(user(9443), None, "this is free");
    assert_eq!(user(10000), None, "only another path is used");
    assert_eq!(user(5432).as_deref(), Some("127.0.0.1:5432"));
    assert_eq!(used_by_another("{}", "mac.example.ts.net", 443, 6080), None);
}
