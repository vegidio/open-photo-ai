//! The storage requests through the application handle, over a configuration directory of their own.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;

use super::usage::USAGE_FILE;
use super::usage::tests::Hands;
use super::*;
use crate::ModelTrust;
use crate::deps::hf_server::{HfServer, MODEL};
use crate::instance::tests::claimed;
use crate::models::test_support::kyoto;
use crate::providers::ExecutionProvider;
use crate::providers::tests::machine_supporting;
use crate::sessions::build::BuildRequest;
use crate::sessions::{Interest, Sessions};
use crate::tests::runtime_only;
use rust_sak::ai::Tuning;

const KYOTO: ModelRef = ModelRef { family: Family::Upscale, codename: "kyoto" };
const SAITAMA: ModelRef = ModelRef { family: Family::Upscale, codename: "saitama" };
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// An initialized handle over a fresh configuration directory, with the runtime installed from a local server.
async fn opai() -> (Opai, PathBuf, TempDir, HfServer) {
    let server = HfServer::start();
    let root = tempfile::tempdir().unwrap();
    let app_dir = root.path().join("opai-storage-test");

    let (opai, _) = Opai::install(
        "opai-storage-test",
        app_dir.clone(),
        claimed(&app_dir),
        runtime_only(&server),
        ModelTrust::Published,
        None,
    )
    .await
    .unwrap();

    (opai, app_dir, root, server)
}

/// Writes `bytes` bytes to `config_dir/relative`, creating its folders.
fn put(config_dir: &Path, relative: &str, bytes: usize) {
    let path = config_dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![0_u8; bytes]).unwrap();
}

#[tokio::test]
async fn installed_models_reports_each_models_size_and_latest_use() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
    put(&app_dir, "models/up_kyoto_2x_fp16/up_kyoto_2x_fp16.onnx", 300);
    put(&app_dir, "engines/up_kyoto_4x_fp32/engine.bin", 20);
    put(&app_dir, "models/dn_stockholm_fp32/dn_stockholm_fp32.onnx", 400);

    // The handle's own record, so the listing reads what the sessions would have written.
    let hands = Hands::new();
    let usage = Usage::with_clock(&app_dir, hands.clock());
    usage.touch("up_kyoto_4x_fp32");
    hands.advance(Duration::from_secs(2 * 60 * 60));
    usage.touch("up_kyoto_2x_fp16");

    let listed = installed_models(&app_dir, &usage).unwrap();

    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(
        (listed[0].family, listed[0].codename, listed[0].label),
        (Family::Denoise, "stockholm", "Stockholm")
    );
    assert_eq!(listed[0].bytes, 400);
    assert_eq!(listed[0].last_used, None);
    assert_eq!(listed[1].model(), KYOTO);
    assert_eq!(listed[1].bytes, 1320);
    assert_eq!(listed[1].last_used, Some(hands.now()), "the latest artifact is not the model's last use");

    // Through the handle, whose record reads the same file.
    let through_handle = opai.installed_models().await.unwrap();
    assert_eq!(through_handle.iter().map(|model| model.bytes).collect::<Vec<_>>(), [400, 1320]);
    assert_eq!(through_handle[1].last_used, Some(hands.now()));
}

#[tokio::test]
async fn a_reinstall_that_replaces_a_models_folder_keeps_its_last_use() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
    opai.inner.usage.touch("up_kyoto_4x_fp32");
    let used = opai.installed_models().await.unwrap()[0].last_used;
    assert!(used.is_some());

    // A newer published version: the folder's contents replaced wholesale.
    std::fs::remove_dir_all(app_dir.join("models/up_kyoto_4x_fp32")).unwrap();
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1200);

    let listed = opai.installed_models().await.unwrap();
    assert_eq!(listed[0].bytes, 1200);
    assert_eq!(listed[0].last_used, used);
}

#[tokio::test]
async fn nothing_installed_lists_nothing() {
    let (opai, _app_dir, _root, _server) = opai().await;

    assert_eq!(opai.installed_models().await.unwrap(), Vec::new());
}

/// Sessions installing Kyoto at 4x from `server` into `app_dir`, opening each as a fake numbered session.
fn fake_sessions(server: &HfServer, app_dir: &Path) -> Sessions<u32> {
    server.put_model(&format!("{}.onnx", kyoto()), MODEL);
    let build = Arc::new(|_: BuildRequest| Ok(1_u32));

    Sessions::serving(app_dir.to_path_buf(), machine_supporting(false, false, false), server.models(), build)
}

/// Every file under `dir`, relative to it, sorted.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = rust_sak::fs::list_path(dir, &rust_sak::fs::ListOptions::new().recursive(true))
        .unwrap()
        .into_iter()
        .map(|file| file.strip_prefix(dir).unwrap().to_path_buf())
        .collect();
    files.sort();
    files
}

/// Makes `dir` unwritable, so nothing in it can be removed, until the guard drops.
#[cfg(unix)]
struct ReadOnly(PathBuf);

#[cfg(unix)]
impl ReadOnly {
    fn new(dir: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        Self(dir.to_path_buf())
    }
}

#[cfg(unix)]
impl Drop for ReadOnly {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

// --- delete ---

#[tokio::test]
async fn deleting_a_model_removes_its_artifacts_its_engines_and_its_uses() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
    put(&app_dir, "models/up_kyoto_2x_fp16/up_kyoto_2x_fp16.onnx", 300);
    put(&app_dir, "models/up_kyoto_4x_fp32.lock", 0);
    put(&app_dir, "engines/up_kyoto_4x_fp32/engine.bin", 20);
    put(&app_dir, "models/up_tokyo_4x_fp32/up_tokyo_4x_fp32.onnx", 50);
    opai.inner.usage.touch("up_kyoto_4x_fp32");
    opai.inner.usage.touch("up_tokyo_4x_fp32");

    let deleted = opai.delete_model(KYOTO).await.unwrap();

    assert_eq!(deleted.bytes, 1320);
    for gone in ["models/up_kyoto_4x_fp32", "models/up_kyoto_2x_fp16", "engines/up_kyoto_4x_fp32"] {
        assert!(!app_dir.join(gone).exists(), "{gone} is still on disk");
    }
    assert!(app_dir.join("models/up_kyoto_4x_fp32.lock").is_file(), "the install lock went too");
    assert!(app_dir.join("models/up_tokyo_4x_fp32").is_dir(), "another model went too");
    assert_eq!(opai.inner.usage.last_used(|artifact| artifact.starts_with("up_kyoto_")), None);
    assert!(opai.inner.usage.last_used(|artifact| artifact.starts_with("up_tokyo_")).is_some());

    let listed: Vec<&str> = opai.installed_models().await.unwrap().iter().map(|model| model.codename).collect();
    assert_eq!(listed, ["tokyo"]);
}

#[tokio::test]
async fn an_artifact_installed_after_the_scan_is_deleted_with_the_rest() {
    // The order a run finishing an install of another scale produces: the delete scanned, then the folder appeared,
    // then the delete reserved the model. What goes is what is on disk under the reservation, not what the scan saw.
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
    let scanned = installed::scan_one(&app_dir, KYOTO, "Kyoto").unwrap().expect("Kyoto is installed");
    put(&app_dir, "models/up_kyoto_2x_fp16/up_kyoto_2x_fp16.onnx", 300);

    let deleted = remove(&app_dir, opai.inner.sessions.cache(), &opai.inner.usage, scanned).await.unwrap();

    assert_eq!(deleted.bytes, 1300);
    for gone in ["models/up_kyoto_4x_fp32", "models/up_kyoto_2x_fp16"] {
        assert!(!app_dir.join(gone).exists(), "{gone} is still on disk");
    }
}

#[tokio::test]
async fn a_model_gone_since_the_scan_is_not_installed() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
    let scanned = installed::scan_one(&app_dir, KYOTO, "Kyoto").unwrap().expect("Kyoto is installed");
    std::fs::remove_dir_all(app_dir.join("models/up_kyoto_4x_fp32")).unwrap();

    let removed = remove(&app_dir, opai.inner.sessions.cache(), &opai.inner.usage, scanned).await;

    assert!(matches!(removed, Err(StorageError::NotInstalled)), "{removed:?}");
}

#[tokio::test]
async fn deleting_a_model_that_is_not_installed_changes_nothing() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_tokyo_4x_fp32/up_tokyo_4x_fp32.onnx", 50);

    assert!(matches!(opai.delete_model(KYOTO).await, Err(StorageError::NotInstalled)));
    assert!(app_dir.join("models/up_tokyo_4x_fp32/up_tokyo_4x_fp32.onnx").is_file());
}

#[tokio::test]
async fn deleting_a_model_outside_the_catalogue_is_refused() {
    let (opai, _app_dir, _root, _server) = opai().await;

    let refused = opai.delete_model(ModelRef { family: Family::Upscale, codename: "berlin" }).await;

    assert!(
        matches!(&refused, Err(StorageError::UnknownModel { family: Family::Upscale, codename }) if codename == "berlin"),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_model_a_run_is_using_is_not_deleted() {
    let server = HfServer::start();
    let root = tempfile::tempdir().unwrap();
    let app_dir = root.path().join("opai-test");
    let sessions = fake_sessions(&server, &app_dir);
    let handle = sessions
        .session(&kyoto(), &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
        .await
        .unwrap();
    let before = files_under(&app_dir.join("models"));
    assert!(!before.is_empty());

    let refused = delete(&app_dir, sessions.cache(), sessions.usage(), KYOTO).await;

    assert!(matches!(refused, Err(StorageError::InUse)), "{refused:?}");
    assert_eq!(files_under(&app_dir.join("models")), before, "a refused delete removed files");
    assert_eq!(sessions.cache().resident(), 1, "a refused delete released the run's session");
    drop(handle);
}

#[tokio::test]
async fn a_deleted_model_installs_again_the_next_time_a_run_needs_it() {
    let server = HfServer::start();
    let root = tempfile::tempdir().unwrap();
    let app_dir = root.path().join("opai-test");
    let sessions = fake_sessions(&server, &app_dir);
    let model = app_dir.join("models").join(kyoto().as_str()).join(format!("{}.onnx", kyoto()));

    // Used and let go of: its session is resident and idle, which the delete releases rather than refuses over.
    drop(
        sessions
            .session(&kyoto(), &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
            .await
            .unwrap(),
    );
    let transferred = server.requests();

    delete(&app_dir, sessions.cache(), sessions.usage(), KYOTO).await.unwrap();
    assert!(!model.exists());
    assert_eq!(sessions.cache().resident(), 0, "the idle session was not released");

    sessions
        .session(&kyoto(), &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
        .await
        .unwrap();

    assert!(model.is_file(), "the deleted model was not installed again");
    assert!(server.requests() > transferred, "the model was not transferred again");
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_cannot_be_removed_fails_naming_it_and_keeps_the_models_uses() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/weights/up_kyoto_4x_fp32.onnx", 1000);
    opai.inner.usage.touch("up_kyoto_4x_fp32");
    let stuck = app_dir.join("models/up_kyoto_4x_fp32/weights");
    let read_only = ReadOnly::new(&stuck);

    let failed = opai.delete_model(KYOTO).await;
    drop(read_only);

    match failed {
        Err(StorageError::Io { path, .. }) => {
            assert_eq!(path, app_dir.join("models/up_kyoto_4x_fp32"), "the error names the wrong path");
        }
        other => panic!("expected an I/O failure, got {other:?}"),
    }
    assert!(opai.inner.usage.last_used(|artifact| artifact.starts_with("up_kyoto_")).is_some());
    assert!(
        opai.delete_model(KYOTO).await.is_ok(),
        "the model could not be deleted once it was writable again"
    );
}

// --- sweep ---

/// A record at `dir` whose clock a test moves, and the clock.
fn clocked(dir: &Path) -> (Arc<Usage>, Hands) {
    let hands = Hands::new();
    (Arc::new(Usage::with_clock(dir, hands.clock())), hands)
}

#[tokio::test]
async fn a_model_unused_for_longer_than_the_age_is_swept_and_a_recent_one_kept() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "models/up_saitama_4x_fp32/a.onnx", 700);
    put(root.path(), "models/up_kyoto_4x_fp32/a.onnx", 100);
    let (usage, hands) = clocked(root.path());
    let cache: SessionCache<u32> = SessionCache::default();

    usage.touch("up_saitama_4x_fp32");
    hands.advance(42 * DAY);
    usage.touch("up_kyoto_4x_fp32");
    hands.advance(3 * DAY);

    let swept = sweep(root.path(), &cache, &usage, 30 * DAY).await.unwrap();

    assert_eq!(swept.deleted, vec![(SAITAMA, 700)]);
    assert!(swept.skipped.is_empty(), "{:?}", swept.skipped);
    assert!(!root.path().join("models/up_saitama_4x_fp32").exists());
    assert!(root.path().join("models/up_kyoto_4x_fp32").is_dir());
}

#[tokio::test]
async fn the_first_sweep_over_unrecorded_models_deletes_none_and_starts_their_clocks() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "models/up_saitama_4x_fp32/a.onnx", 1);
    put(root.path(), "models/up_kyoto_4x_fp32/a.onnx", 1);
    put(root.path(), "engines/up_kyoto_2x_fp16/a.bin", 1);
    let (usage, hands) = clocked(root.path());
    let cache: SessionCache<u32> = SessionCache::default();

    let swept = sweep(root.path(), &cache, &usage, Duration::ZERO).await.unwrap();

    assert!(swept.deleted.is_empty() && swept.skipped.is_empty(), "{swept:?}");
    for artifact in ["up_saitama_4x_fp32", "up_kyoto_4x_fp32", "up_kyoto_2x_fp16"] {
        assert_eq!(usage.last_used(|used| used == artifact), Some(hands.now()), "{artifact} was not dated");
    }
    assert_eq!(usage.writes(), 1, "the clocks were started in more than one write");

    // And the clock runs from there: a full age later, both go.
    hands.advance(31 * DAY);
    let swept = sweep(root.path(), &cache, &usage, 30 * DAY).await.unwrap();
    assert_eq!(swept.deleted.len(), 2, "{swept:?}");
}

#[tokio::test]
async fn an_old_model_a_run_is_using_is_skipped_and_kept() {
    let server = HfServer::start();
    let root = tempfile::tempdir().unwrap();
    let app_dir = root.path().join("opai-test");
    let sessions = fake_sessions(&server, &app_dir);
    let handle = sessions
        .session(&kyoto(), &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
        .await
        .unwrap();
    // A record of its own, apart from the one the sessions write to, so the test owns the clock.
    let elsewhere = tempfile::tempdir().unwrap();
    let (usage, hands) = clocked(elsewhere.path());
    usage.touch(kyoto().as_str());
    hands.advance(45 * DAY);
    let before = files_under(&app_dir.join("models"));

    let swept = sweep(&app_dir, sessions.cache(), &usage, 30 * DAY).await.unwrap();

    assert!(swept.deleted.is_empty(), "{swept:?}");
    assert!(matches!(swept.skipped.as_slice(), [(KYOTO, Skipped::InUse)]), "{swept:?}");
    assert_eq!(files_under(&app_dir.join("models")), before);
    drop(handle);
}

#[cfg(unix)]
#[tokio::test]
async fn a_model_that_cannot_be_removed_does_not_stop_the_sweep() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "models/up_kyoto_4x_fp32/weights/a.onnx", 100);
    put(root.path(), "models/up_saitama_4x_fp32/a.onnx", 700);
    let (usage, hands) = clocked(root.path());
    let cache: SessionCache<u32> = SessionCache::default();
    usage.touch("up_kyoto_4x_fp32");
    usage.touch("up_saitama_4x_fp32");
    hands.advance(45 * DAY);
    let read_only = ReadOnly::new(&root.path().join("models/up_kyoto_4x_fp32/weights"));

    let swept = sweep(root.path(), &cache, &usage, 30 * DAY).await.unwrap();
    drop(read_only);

    assert_eq!(swept.deleted, vec![(SAITAMA, 700)]);
    assert!(
        matches!(swept.skipped.as_slice(), [(KYOTO, Skipped::Failed(StorageError::Io { .. }))]),
        "{swept:?}"
    );
    assert!(root.path().join("models/up_kyoto_4x_fp32").exists());
}

#[tokio::test]
async fn the_sweep_through_the_handle_starts_the_clock_on_what_it_finds() {
    let (opai, app_dir, _root, _server) = opai().await;
    put(&app_dir, "models/up_kyoto_4x_fp32/a.onnx", 1);

    let swept = opai.sweep_models(30 * DAY).await.unwrap();

    assert!(swept.deleted.is_empty() && swept.skipped.is_empty(), "{swept:?}");
    assert!(opai.installed_models().await.unwrap()[0].last_used.is_some());
    assert!(app_dir.join(USAGE_FILE).is_file());
}

// --- the run cache ---

#[tokio::test]
async fn the_run_cache_reports_its_size_and_empties_through_the_handle() {
    let (opai, _app_dir, _root, _server) = opai().await;
    let memo = opai.inner.cache.handle().unwrap();
    let empty = opai.cache_usage().await;
    assert_eq!(empty.mode, CacheMode::Disk);

    // Incompressible, so the store outgrows the space its database file starts with.
    let value: Vec<u8> = (0..4_000_000_u32).map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    memo.set_bytes("result", &value, Duration::from_secs(60)).unwrap();
    let full = opai.cache_usage().await.bytes.unwrap();
    assert!(full > empty.bytes.unwrap(), "{empty:?} -> {full}");

    opai.clear_cache().await.unwrap();

    assert_eq!(memo.get_bytes("result").unwrap(), None);
    assert!(opai.cache_usage().await.bytes.unwrap() < full);
}
