//! `prepare_library_path` against the real configuration directory.
//!
//! An integration test, and the only one in its binary, because it mutates the process environment — the Windows arm
//! extends `PATH` — and `prepare_library_path`'s safety contract is that no other thread exists while it runs. In the
//! unit-test binary the harness runs tests concurrently and several of them read the environment to resolve a
//! configuration directory, which is exactly the race the contract rules out.

use std::path::PathBuf;

/// An application name nothing else uses, so the directories this creates are unambiguously its own.
const APP: &str = "opai-prepare-library-path-test";

#[test]
fn the_directories_are_created_and_the_restart_guard_short_circuits() {
    // Set first: on Linux `prepare_library_path` would otherwise replace this test binary's process image, and the
    // run would restart from the top rather than reaching a single assertion below. That the call returns at all is
    // the assertion — the guard is what makes the restart happen at most once however many times the entry point is
    // reached.
    //
    // SAFETY: this is the only test in this binary, so no other thread exists to observe the write.
    unsafe { std::env::set_var("OPAI_REEXEC", "1") };

    // The guard is only honoured with the search path a replacement would be running under, which starts with the
    // runtime's folder. Without it, the guard is one inherited from a process that used another storage location.
    let config = rust_sak::fs::user_config_dir("io.vinicius.ai", "").unwrap();
    // SAFETY: as above.
    #[cfg(target_os = "linux")]
    unsafe {
        std::env::set_var("LD_LIBRARY_PATH", config.join("onnx/1.30.1"));
    }

    an_unavailable_location_creates_nothing();
    following_on_macos_answers_ready_and_creates_nothing();

    // SAFETY: as above — no other thread exists in this process.
    let dirs = unsafe { opai::prepare_library_path(APP) }.unwrap();

    // The four version folders of the shared dependency root, in install order, whatever the application's name.
    let root = dirs[0].ancestors().nth(2).unwrap().to_path_buf();
    assert_eq!(root, config);
    let expected: Vec<PathBuf> = ["onnx/1.30.1", "cuda/13.3.0", "cudnn/9.23.1", "tensorrt/10.14.1"]
        .iter()
        .map(|sub| sub.split('/').fold(root.clone(), |path, part| path.join(part)))
        .collect();

    assert_eq!(dirs, expected, "the library folders were not the four in search-path order");

    // Created where a loader reads them, whether or not anything has been installed into them yet: a loader that
    // finds a search-path entry missing at startup skips it for the rest of the process's life.
    if cfg!(any(target_os = "linux", target_os = "windows")) {
        for dir in &dirs {
            assert!(dir.is_dir(), "{} was not created", dir.display());
        }
    }

    #[cfg(target_os = "windows")]
    {
        // `LoadLibrary` consults `PATH` when it is called rather than when the process starts, so the extension is
        // made in place and must be visible immediately.
        let path = std::env::var_os("PATH").unwrap();
        let entries: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(&entries[..dirs.len()], &dirs[..], "the library directories are not ahead of the inherited PATH");
    }
}

/// macOS has no search path to follow: the answer is always that the process can load the libraries, with nothing
/// created. Called by the one test of this binary, for the reason the module gives.
fn following_on_macos_answers_ready_and_creates_nothing() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let home = rust_sak::fs::user_config_dir(APP, "").unwrap();
    assert!(!home.exists());

    assert_eq!(opai::follow_library_path(APP).unwrap(), opai::LibraryPath::Ready);

    assert!(!home.exists(), "following the search path created the application's folder");
}

/// A chosen location whose drive is missing: refused, naming it, with nothing created there and the search path as it
/// was. Called by the one test of this binary rather than being a second one, for the reason the module gives.
fn an_unavailable_location_creates_nothing() {
    let drive = tempfile::tempdir().unwrap();
    let missing = drive.path().join("missing");
    let paths = || ["PATH", "LD_LIBRARY_PATH"].map(std::env::var_os);
    let before = paths();

    // In this test's own application folder, which goes again whatever happens below.
    struct Home(PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("storage-location.json"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let home = Home(rust_sak::fs::mk_user_config_dir(APP, "").unwrap());
    let record = serde_json::json!({ "location": missing }).to_string();
    std::fs::write(home.0.join("storage-location.json"), record).unwrap();

    // SAFETY: called from the only test of this binary, so no other thread exists in this process.
    let error = unsafe { opai::prepare_library_path(APP) }.unwrap_err();

    assert!(
        matches!(&error, opai::InitError::LocationUnavailable { path: Some(path) } if *path == missing),
        "got {error:?}"
    );
    assert_eq!(
        std::fs::read_dir(drive.path()).unwrap().count(),
        0,
        "something was created at the missing location"
    );
    assert_eq!(paths(), before, "the search path was changed");
}
