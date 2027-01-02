//! The command run while the chosen storage location's drive is not connected.
//!
//! Unix only: the process is given a configuration directory of the test's own through its environment, which Windows
//! does not resolve it from.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn an_unavailable_location_fails_naming_it_and_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let config = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".config")
    };
    let missing = root.path().join("drive");
    let record = config.join("io.vinicius.opai/storage-location.json");
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, format!(r#"{{"location": "{}"}}"#, missing.display())).unwrap();
    let photo = root.path().join("photo.jpg");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test.dat"), &photo).unwrap();
    let out = root.path().join("out.png");

    let run = Command::new(env!("CARGO_BIN_EXE_opai"))
        .arg(&photo)
        .args(["--up", "--no-analytics", "-o"])
        .arg(&out)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        // Nothing listens there, so neither the update check nor a download that should not happen reaches the network.
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    for part in [&*missing.display().to_string(), "connect its drive", "choose another location"] {
        assert!(stderr.contains(part), "{stderr}");
    }
    assert!(!out.exists(), "an output was written");
    assert!(!missing.exists(), "something was created at the missing location");
    assert!(!config.join("io.vinicius.ai").exists(), "the default location was installed into");
}
