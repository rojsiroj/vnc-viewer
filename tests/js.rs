//! Runs every `tests/js/*.test.js` with the JavaScript engine that comes with macOS.

use std::process::Command;

const JSC: &str =
    "/System/Library/Frameworks/JavaScriptCore.framework/Versions/Current/Helpers/jsc";

#[test]
fn javascript_tests_pass() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/js");
    let mut ran = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().ends_with(".test.js") {
            continue;
        }
        let output = Command::new(JSC).arg("-m").arg(&path).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        // jsc exits with 0 even when a promise is rejected, so also look for the closing line.
        assert!(
            output.status.success() && text.contains("all passed"),
            "{}\n{text}{}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        print!("{text}");
        ran += 1;
    }
    assert!(ran > 0, "no JavaScript tests found in {folder}");
}
