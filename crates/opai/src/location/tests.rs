//! Resolving, choosing, changing and deleting a storage location, each in a folder of the test's own.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::change::{self, InUse};
use super::delete::{DeletionProgress, OnDeleted, Targets};
use super::record::{Pending, RECORD_FILE, Record};
use super::*;
use crate::app::CLI;
use crate::deps::folders;
use crate::deps::hf_server::HfServer;
use crate::instance::tests::child_holding;
use crate::models::test_support::kyoto;
use crate::providers::ExecutionProvider;
use crate::providers::tests::machine_supporting;
use crate::sessions::build::BuildRequest;
use crate::sessions::{Interest, SessionCache, Sessions};
use crate::storage::Usage;
use crate::{ModelTrust, Opai};

/// The application's name in these tests.
pub(super) const NAME: &str = "opai-location-test";

/// Every file and folder under `root`, relative to it, sorted.
pub(super) fn listing(root: &Path) -> Vec<PathBuf> {
    let options = rust_sak::fs::ListOptions::new().recursive(true).files(true).dirs(true);
    let mut found: Vec<PathBuf> = rust_sak::fs::list_path(root, &options)
        .unwrap()
        .into_iter()
        .map(|path| path.strip_prefix(root).unwrap().to_path_buf())
        .collect();
    found.sort();
    found
}

/// Makes a folder unwritable, so nothing can be created in it or removed from it, until the guard drops.
#[cfg(unix)]
pub(super) struct ReadOnly(PathBuf);

#[cfg(unix)]
impl ReadOnly {
    pub(super) fn new(dir: &Path) -> Self {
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

/// A machine of the test's own: a default location, and a folder `other` that can be chosen.
struct Machine {
    root: tempfile::TempDir,
    base: Base,
}

impl Machine {
    /// One where the application never ran: its folder exists, as the settings and logs make it.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = Base::at(&root.path().join("default"), NAME);
        std::fs::create_dir_all(base.home()).unwrap();
        std::fs::create_dir_all(root.path().join("other")).unwrap();
        Self { root, base }
    }

    fn other(&self) -> PathBuf {
        self.root.path().join("other")
    }

    /// The default location's folders.
    fn default_place(&self) -> Place {
        self.base.place(self.base.default_location())
    }

    /// The folders of the location at `other`.
    fn other_place(&self) -> Place {
        self.base.place(self.base.location(&self.other()))
    }

    fn record(&self) -> Record {
        Record::read(&self.base.home()).unwrap().unwrap()
    }

    fn write_record(&self, text: &str) {
        std::fs::write(self.base.home().join(RECORD_FILE), text).unwrap();
    }
}

/// Writes `bytes` bytes to `path`, creating its folders.
fn put(path: &Path, bytes: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![0_u8; bytes]).unwrap();
}

/// The bytes [`fill`] writes.
const FILLED: u64 = 1111;

/// Puts one file of each kind in `place`.
fn fill(place: &Place) {
    put(&place.dirs.root.join("onnx/1.0/libonnxruntime.so"), 1000);
    put(&place.dirs.data.join("models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx"), 100);
    put(&place.dirs.data.join("engines/up_kyoto_4x_fp32/engine.bin"), 5);
    put(&place.dirs.data.join("cache/store.redb"), 4);
    put(&place.dirs.data.join("model-usage.json"), 2);
}

/// Puts what stays in the application's fixed folder there.
fn fill_home(home: &Path) {
    put(&home.join("gui-settings.json"), 7);
    put(&home.join("logs/opai.log"), 8);
}

fn pending(parent: &Path, shared_attempted: bool) -> Pending {
    Pending { parent: parent.to_path_buf(), shared_attempted }
}

/// A callback that collects every report, with the collection.
fn recording() -> (OnDeleted, Arc<Mutex<Vec<DeletionProgress>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (Arc::new(move |progress: &DeletionProgress| sink.lock().unwrap().push(*progress)), seen)
}

// --- the record ---

#[test]
fn the_default_location_is_the_same_whatever_is_recorded_and_creates_nothing() {
    let root = tempfile::tempdir().unwrap();
    let base = Base::at(&root.path().join("default"), NAME);
    assert_eq!(base.default_location().parent(), root.path().join("default"));
    assert!(listing(root.path()).is_empty(), "reading the default location created something");

    let machine = Machine::new();
    for location in [machine.other(), machine.root.path().join("unplugged")] {
        machine.write_record(&serde_json::json!({ "location": location }).to_string());
        let before = (listing(machine.root.path()), machine.record());

        let default = machine.base.default_location();

        assert!(default.is_default());
        assert_eq!(default.parent(), machine.root.path().join("default"));
        assert_eq!((listing(machine.root.path()), machine.record()), before);
    }
}

#[test]
fn the_applications_default_location_is_the_configuration_directory() {
    let default = default_location().unwrap();

    assert!(default.is_default());
    assert_eq!(default.parent(), rust_sak::fs::user_config_dir(crate::APP_NAME, "").unwrap().parent().unwrap());
}

#[test]
fn a_record_survives_a_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let record = Record { location: Some("/Volumes/Photos".into()), pending: vec![pending(Path::new("/old"), true)] };

    record.write(dir.path()).unwrap();

    assert_eq!(Record::read(dir.path()).unwrap(), Some(record));
    assert_eq!(listing(dir.path()), [PathBuf::from(RECORD_FILE)], "the write left something beside the record");
}

#[test]
fn a_missing_record_is_none_and_a_null_location_is_the_default() {
    let machine = Machine::new();
    assert_eq!(Record::read(&machine.base.home()).unwrap(), None);

    for text in ["{}", r#"{"location": null}"#, r#"{"location": null, "pending": []}"#] {
        machine.write_record(text);
        assert_eq!(machine.record(), Record::default(), "{text}");
        assert_eq!(state(&machine.base), LocationState::Available(machine.base.default_location()), "{text}");
    }
}

#[test]
fn a_malformed_record_is_an_error() {
    let machine = Machine::new();
    for text in ["", "not json", "[]", r#"{"location": 3}"#] {
        machine.write_record(text);
        assert_eq!(Record::read(&machine.base.home()).unwrap_err().kind(), io::ErrorKind::InvalidData, "{text:?}");
    }
}

#[test]
fn fields_this_build_does_not_know_are_ignored() {
    let machine = Machine::new();
    machine.write_record(r#"{"location": "/x", "later": 1, "pending": [{"parent": "/y", "later": true}]}"#);

    let expected = Record { location: Some("/x".into()), pending: vec![pending(Path::new("/y"), false)] };
    assert_eq!(machine.record(), expected);
}

#[test]
#[cfg(unix)]
fn a_failed_write_leaves_the_earlier_record() {
    let machine = Machine::new();
    let earlier = Record { location: Some("/earlier".into()), pending: Vec::new() };
    earlier.write(&machine.base.home()).unwrap();

    let error = {
        let _locked = ReadOnly::new(&machine.base.home());
        Record::default().write(&machine.base.home()).unwrap_err()
    };

    assert!(matches!(error, LocationError::Io { .. }), "got {error:?}");
    assert_eq!(machine.record(), earlier);
}

// --- the folders ---

#[test]
fn the_default_location_is_where_earlier_releases_keep_everything() {
    let base = Base::of(APP_NAME).unwrap();
    let dirs = base.place(base.default_location()).dirs;

    assert_eq!(dirs.home, rust_sak::fs::user_config_dir(APP_NAME, "").unwrap());
    assert_eq!(dirs.data, dirs.home);
    assert_eq!(dirs.root, rust_sak::fs::user_config_dir(folders::ROOT, "").unwrap());
}

#[test]
fn a_custom_location_moves_everything_but_the_fixed_folder() {
    let machine = Machine::new();
    let dirs = machine.other_place().dirs;

    assert_eq!(dirs.home, machine.base.home());
    assert_eq!(dirs.data, machine.other().join(NAME));
    assert_eq!(dirs.root, machine.other().join("io.vinicius.ai"));
}

#[test]
#[cfg(unix)]
fn the_default_dependency_root_is_created_for_this_user_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let machine = Machine::new();
    let place = machine.default_place();

    place.create_root().unwrap();

    let mode = std::fs::metadata(&place.dirs.root).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

// --- the state ---

#[test]
fn a_new_user_has_not_chosen() {
    let machine = Machine::new();
    fill_home(&machine.base.home());
    let before = listing(machine.root.path());

    assert_eq!(state(&machine.base), LocationState::NotChosen);
    assert_eq!(listing(machine.root.path()), before, "reading the state created something");
}

#[test]
fn a_user_who_upgrades_is_at_the_default_location() {
    let machine = Machine::new();
    put(&machine.base.home().join("instance.lock"), 0);
    let before = listing(machine.root.path());

    assert_eq!(state(&machine.base), LocationState::Available(machine.base.default_location()));
    assert_eq!(listing(machine.root.path()), before);
}

#[test]
fn a_location_on_a_missing_drive_is_unavailable_and_named() {
    let machine = Machine::new();
    let drive = machine.root.path().join("drive");
    Record { location: Some(drive.clone()), pending: Vec::new() }
        .write(&machine.base.home())
        .unwrap();
    let before = listing(machine.root.path());

    assert_eq!(state(&machine.base), LocationState::Unavailable { path: Some(drive) });
    assert_eq!(listing(machine.root.path()), before);
}

#[test]
fn an_empty_mount_point_is_unavailable_and_stays_empty() {
    let machine = Machine::new();
    Record { location: Some(machine.other()), pending: Vec::new() }
        .write(&machine.base.home())
        .unwrap();

    assert_eq!(state(&machine.base), LocationState::Unavailable { path: Some(machine.other()) });
    assert!(listing(&machine.other()).is_empty());
}

#[test]
fn a_record_that_cannot_be_read_is_unavailable_and_never_the_default() {
    let machine = Machine::new();
    put(&machine.base.home().join("instance.lock"), 0);
    machine.write_record("{");

    assert_eq!(state(&machine.base), LocationState::Unavailable { path: None });
}

#[test]
fn a_recorded_relative_path_is_unavailable() {
    let machine = Machine::new();
    machine.write_record(r#"{"location": "drive"}"#);

    assert_eq!(state(&machine.base), LocationState::Unavailable { path: Some("drive".into()) });
}

// --- free space ---

#[test]
fn free_space_is_read_for_a_folder_and_for_one_that_does_not_exist_yet() {
    let dir = tempfile::tempdir().unwrap();
    put(&dir.path().join("file"), 1);

    assert!(free_space(dir.path()).unwrap() > 0);
    assert!(free_space(&dir.path().join("not/yet")).unwrap() > 0);
    assert!(free_space(&dir.path().join("file/below")).unwrap() > 0);
    assert!(!dir.path().join("not").exists());
}

// --- starting up ---

#[test]
fn an_unavailable_location_creates_nothing_and_works_once_it_is_back() {
    let machine = Machine::new();
    let drive = machine.root.path().join("drive");
    Record { location: Some(drive.clone()), pending: Vec::new() }
        .write(&machine.base.home())
        .unwrap();

    let error = claim(&machine.base, CLI).unwrap_err();

    assert!(
        matches!(&error, InitError::LocationUnavailable { path: Some(path) } if *path == drive),
        "got {error:?}"
    );
    let message = error.to_string();
    for part in [&*drive.display().to_string(), "connect its drive", "choose another location"] {
        assert!(message.contains(part), "{message}");
    }
    assert!(!drive.exists());
    assert!(!machine.default_place().dirs.root.exists(), "the default location was installed into");
    assert_eq!(machine.record().location, Some(drive.clone()), "the choice was forgotten");

    std::fs::create_dir_all(drive.join(NAME)).unwrap();
    let (place, _claims) = claim(&machine.base, CLI).unwrap();
    assert_eq!(place.location.parent(), drive);
}

#[test]
fn an_unreadable_record_still_says_what_to_do() {
    let message = InitError::LocationUnavailable { path: None }.to_string();

    assert!(message.contains("the storage location is not available"), "{message}");
    assert!(message.contains("choose another location"), "{message}");
}

#[test]
fn two_homes_sharing_one_location_refuse_the_second() {
    // The first user is another process, holding the claim on the shared folder under a home of its own.
    let machine = Machine::new();
    let shared = machine.other_place().dirs.data;
    std::fs::create_dir_all(&shared).unwrap();
    Record { location: Some(machine.other()), pending: Vec::new() }
        .write(&machine.base.home())
        .unwrap();
    let mut held = child_holding(&shared);
    let before = listing(&machine.other());

    let error = claim(&machine.base, CLI).unwrap_err();

    assert!(matches!(error, InitError::AlreadyRunning { .. }), "got {error:?}");
    assert_eq!(listing(&machine.other()), before);

    let _ = held.kill();
    let _ = held.wait();
    assert!(claim(&machine.base, CLI).is_ok(), "the location is still refused once it is free");
}

/// Initializes `machine`, up to loading the runtime, which is installed from `server`.
async fn start(machine: &Machine, server: &HfServer) -> Opai {
    start_reporting(machine, server, None).await
}

/// [`start`], handing the install plan to `on_plan`.
async fn start_reporting(machine: &Machine, server: &HfServer, on_plan: Option<crate::OnPlan>) -> Opai {
    let plan = |root| crate::setup::Plan { root, ..crate::tests::runtime_only(server) };
    let installed = Opai::install_at(&machine.base, NAME, CLI, plan, ModelTrust::Published, None, on_plan).await;
    installed.unwrap().0
}

#[tokio::test]
async fn with_a_custom_location_only_the_claim_is_written_in_the_fixed_folder() {
    let server = HfServer::start();
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();

    let opai = start(&machine, &server).await;
    opai.inner.usage.touch("up_kyoto_4x_fp32");

    let mut expected = ["instance.holder", "instance.lock", RECORD_FILE].map(PathBuf::from).to_vec();
    expected.sort();
    assert_eq!(listing(opai.config_dir()), expected);
    let dirs = machine.other_place().dirs;
    assert!(dirs.data.join("cache").is_dir());
    assert!(dirs.data.join("model-usage.json").is_file());
    assert!(dirs.root.join("onnx").is_dir());
    assert!(!machine.default_place().dirs.root.exists());
}

// --- choosing ---

#[test]
fn a_withdrawn_claim_leaves_a_new_user_who_has_not_chosen() {
    let machine = Machine::new();
    let home = machine.base.home();
    let claim = instance::claim(&home, CLI).unwrap();
    assert!(instance::was_claimed(&home));

    instance::withdraw(claim, &home);

    assert_eq!(state(&machine.base), LocationState::NotChosen);
    assert!(listing(&home).is_empty());
    assert!(instance::claim(&home, CLI).is_ok());
}

#[test]
fn a_chosen_location_is_what_the_next_initialization_uses() {
    let machine = Machine::new();

    let chosen = choose(&machine.base, CLI, Some(&machine.other())).unwrap();

    assert_eq!(chosen.parent(), machine.other());
    assert_eq!(state(&machine.base), LocationState::Available(chosen.clone()));
    let (place, _claims) = claim(&machine.base, CLI).unwrap();
    assert_eq!(place.location, chosen);
    assert!(place.dirs.data.is_dir() && place.dirs.root.is_dir());
}

#[test]
fn choosing_the_default_records_no_path() {
    let machine = Machine::new();
    let default = machine.base.parent().to_path_buf();

    for parent in [None, Some(default.as_path())] {
        choose(&machine.base, CLI, Some(&machine.other())).unwrap();
        let chosen = choose(&machine.base, CLI, parent).unwrap();
        assert!(chosen.is_default());
        assert_eq!(machine.record().location, None);
    }
}

#[test]
fn the_default_can_be_chosen_over_a_location_that_is_missing_or_unreadable() {
    let machine = Machine::new();
    for record in [r#"{"location": "/no/such/drive"}"#, "{"] {
        machine.write_record(record);
        choose(&machine.base, CLI, None).unwrap();
        assert_eq!(state(&machine.base), LocationState::Available(machine.base.default_location()));
    }
}

#[test]
fn choosing_is_refused_while_another_process_runs() {
    let machine = Machine::new();
    choose(&machine.base, CLI, None).unwrap();
    let mut held = child_holding(&machine.base.home());

    let error = choose(&machine.base, CLI, Some(&machine.other())).unwrap_err();

    assert!(matches!(error, LocationError::AlreadyRunning { .. }), "got {error:?}");
    assert_eq!(machine.record(), Record::default());
    assert!(listing(&machine.other()).is_empty());

    let _ = held.kill();
    let _ = held.wait();
}

#[test]
fn a_refused_choice_keeps_the_earlier_one() {
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    let before = machine.record();

    assert!(choose(&machine.base, CLI, Some(&machine.root.path().join("missing"))).is_err());

    assert_eq!(machine.record(), before);
}

#[tokio::test]
async fn a_runtime_already_in_the_chosen_folder_is_not_downloaded_again() {
    let server = HfServer::start();
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    drop(start(&machine, &server).await);
    let downloads = server.downloads().len();
    assert!(downloads > 0);

    // Away and back, as another user's choice of the same folder would be.
    choose(&machine.base, CLI, None).unwrap();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    drop(start(&machine, &server).await);

    assert_eq!(server.downloads().len(), downloads);
}

// --- deleting ---

#[test]
fn deleting_the_default_location_leaves_what_stays_there() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    fill_home(&old.dirs.home);
    put(&old.dirs.home.join("instance.lock"), 0);
    put(&old.location.parent().join("neighbour/file"), 9);
    let (on_progress, seen) = recording();

    let left = Targets::unused(&old.dirs, &machine.other_place().dirs, true).delete(Some(&on_progress));

    assert_eq!(left, Vec::<PathBuf>::new());
    let files: Vec<PathBuf> = listing(old.location.parent())
        .into_iter()
        .filter(|path| old.location.parent().join(path).is_file())
        .collect();
    let home = Path::new(NAME);
    let mut kept = vec![
        PathBuf::from("neighbour/file"),
        home.join("gui-settings.json"),
        home.join("instance.lock"),
        home.join("logs/opai.log"),
    ];
    kept.sort();
    assert_eq!(files, kept);
    assert!(!old.dirs.root.exists());

    let seen = seen.lock().unwrap();
    assert_eq!(seen.first(), Some(&DeletionProgress { bytes: 0, total: FILLED }));
    assert_eq!(seen.last(), Some(&DeletionProgress { bytes: FILLED, total: FILLED }));
    assert!(seen.is_sorted_by_key(|progress| progress.bytes));
}

#[test]
fn an_emptied_custom_location_loses_both_folders_and_nothing_else() {
    let machine = Machine::new();
    let old = machine.other_place();
    fill(&old);
    put(&old.dirs.data.join("instance.lock"), 0);
    put(&old.dirs.data.join("instance.holder"), 3);
    put(&machine.other().join("Photos/a.jpg"), 9);

    let left = Targets::unused(&old.dirs, &machine.default_place().dirs, true).delete(None);

    assert_eq!(left, Vec::<PathBuf>::new());
    assert_eq!(listing(&machine.other()), [PathBuf::from("Photos"), PathBuf::from("Photos/a.jpg")]);
}

#[test]
fn a_custom_folder_that_holds_something_else_is_kept() {
    let machine = Machine::new();
    let old = machine.other_place();
    fill(&old);
    put(&old.dirs.data.join("notes.txt"), 1);

    let left = Targets::unused(&old.dirs, &machine.default_place().dirs, true).delete(None);

    assert_eq!(left, Vec::<PathBuf>::new(), "a folder with something else in it is not a failure");
    assert_eq!(listing(&machine.other()), [PathBuf::from(NAME), Path::new(NAME).join("notes.txt")]);
}

#[test]
#[cfg(unix)]
fn a_link_is_removed_and_its_target_survives() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let outside = machine.root.path().join("outside");
    put(&outside.join("file"), 50);
    std::os::unix::fs::symlink(&outside, old.dirs.data.join("models/linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("file"), old.dirs.root.join("linked")).unwrap();

    let left = Targets::unused(&old.dirs, &machine.other_place().dirs, true).delete(None);

    assert_eq!(left, Vec::<PathBuf>::new());
    assert!(!old.dirs.root.exists() && !old.dirs.data.join("models").exists());
    assert!(outside.join("file").is_file());
}

#[test]
#[cfg(unix)]
fn a_folder_the_current_location_reaches_through_a_link_is_not_deleted() {
    let machine = Machine::new();
    let (old, new) = (machine.default_place(), machine.other_place());
    fill(&old);
    std::os::unix::fs::symlink(&old.dirs.root, &new.dirs.root).unwrap();

    Targets::unused(&old.dirs, &new.dirs, true).delete(None);

    assert!(new.dirs.root.join("onnx/1.0/libonnxruntime.so").is_file());
    assert!(!old.dirs.data.join("models").exists());
}

#[test]
#[cfg(unix)]
fn a_file_that_cannot_be_deleted_does_not_stop_the_rest() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let stuck = old.dirs.root.join("onnx/1.0");
    let (on_progress, seen) = recording();

    let left = {
        let _locked = ReadOnly::new(&stuck);
        Targets::unused(&old.dirs, &machine.other_place().dirs, true).delete(Some(&on_progress))
    };

    assert!(left.contains(&stuck.join("libonnxruntime.so")), "{left:?}");
    assert!(left.iter().all(|path| path.starts_with(&old.dirs.root)), "{left:?}");
    assert!(stuck.join("libonnxruntime.so").is_file());
    for gone in ["models", "engines", "cache", "model-usage.json"] {
        assert!(!old.dirs.data.join(gone).exists(), "{gone} was left");
    }
    assert_eq!(seen.lock().unwrap().last(), Some(&DeletionProgress { bytes: FILLED - 1000, total: FILLED }));
}

// --- changing ---

/// An empty session cache, as an application that has run nothing holds.
fn no_sessions() -> SessionCache<u32> {
    SessionCache::default()
}

/// [`change::change`], for an application that records its models' uses in `old`.
fn change<S, E>(
    old: &Place,
    sessions: &SessionCache<S, E>,
    changing: &AtomicBool,
    parent: Option<&Path>,
    on_progress: Option<&OnDeleted>,
) -> Result<(), LocationError> {
    let usage = Usage::new(&old.dirs.data);
    change::change(old, &InUse { sessions, usage: &usage, changing }, parent, on_progress)
}

/// Changes the location of `machine`, which uses `old`, with nothing in use.
fn change_to(old: &Place, parent: Option<&Path>) -> Result<(), LocationError> {
    change(old, &no_sessions(), &AtomicBool::new(false), parent, None)
}

#[test]
fn a_change_records_the_new_location_before_the_first_deletion() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    fill_home(&old.dirs.home);
    let home = machine.base.home();
    let first = Arc::new(Mutex::new(None));
    let on_progress: OnDeleted = {
        let first = Arc::clone(&first);
        let model = old.dirs.data.join("models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx");
        Arc::new(move |_: &DeletionProgress| {
            let now = || (Record::read(&home).unwrap().unwrap(), model.is_file());
            first.lock().unwrap().get_or_insert_with(now);
        })
    };

    change(&old, &no_sessions(), &AtomicBool::new(false), Some(&machine.other()), Some(&on_progress)).unwrap();

    let (record, still_there) = first.lock().unwrap().take().unwrap();
    assert!(still_there, "something was deleted before the first report");
    let expected = Record { location: Some(machine.other()), pending: vec![pending(old.location.parent(), false)] };
    assert_eq!(record, expected);

    assert_eq!(machine.record(), Record { location: Some(machine.other()), pending: Vec::new() });
    assert!(!old.dirs.root.exists() && !old.dirs.data.join("models").exists());
    assert!(old.dirs.home.join("gui-settings.json").is_file());
    assert_eq!(state(&machine.base), LocationState::Available(machine.other_place().location));
}

#[test]
fn a_change_back_to_the_default_records_no_path() {
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    let old = machine.other_place();
    fill(&old);
    put(&machine.other().join("Photos/a.jpg"), 9);

    change_to(&old, None).unwrap();

    assert_eq!(machine.record(), Record::default());
    assert_eq!(listing(&machine.other()), [PathBuf::from("Photos"), PathBuf::from("Photos/a.jpg")]);
}

#[test]
fn a_change_that_fails_its_check_changes_nothing() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    choose(&machine.base, CLI, None).unwrap();
    let before = listing(machine.root.path());

    let changing = AtomicBool::new(false);
    let missing = machine.root.path().join("missing");
    let error = change(&old, &no_sessions(), &changing, Some(&missing), None).unwrap_err();
    assert!(matches!(error, LocationError::NotAFolder { .. }), "got {error:?}");

    let error = change(&old, &no_sessions(), &changing, None, None).unwrap_err();
    assert!(matches!(error, LocationError::AlreadyInUse { .. }), "got {error:?}");

    assert_eq!(listing(machine.root.path()), before);
    assert_eq!(machine.record(), Record::default());
    assert!(!changing.load(Ordering::SeqCst), "a refused change cannot be tried again");
}

#[test]
#[cfg(unix)]
fn a_change_to_a_link_to_the_current_location_is_refused() {
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    let old = machine.other_place();
    fill(&old);
    let link = machine.root.path().join("link");
    std::os::unix::fs::symlink(machine.other(), &link).unwrap();

    let error = change_to(&old, Some(&link)).unwrap_err();

    assert!(matches!(error, LocationError::AlreadyInUse { .. }), "got {error:?}");
    assert!(old.dirs.root.join("onnx/1.0/libonnxruntime.so").is_file());
    assert_eq!(machine.record().location, Some(machine.other()));
}

#[test]
#[cfg(unix)]
fn a_change_that_cannot_be_recorded_deletes_nothing_and_lets_work_go_on() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let sessions = no_sessions();
    let changing = AtomicBool::new(false);

    let error = {
        let _locked = ReadOnly::new(&old.dirs.home);
        change(&old, &sessions, &changing, Some(&machine.other()), None).unwrap_err()
    };

    // The default location's own folder cannot be written to either, but it is the record that fails.
    assert!(matches!(&error, LocationError::Io { path, .. } if path.ends_with(RECORD_FILE)), "got {error:?}");
    assert!(old.dirs.data.join("models/up_kyoto_4x_fp32").is_dir());
    assert!(!changing.load(Ordering::SeqCst));
    // And the door is open again.
    change(&old, &sessions, &changing, Some(&machine.other()), None).unwrap();
}

#[test]
fn a_record_that_cannot_be_read_after_the_deletion_does_not_become_the_default() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let path = machine.base.home().join(RECORD_FILE);
    let on_progress: OnDeleted = Arc::new(move |_: &DeletionProgress| std::fs::write(&path, "{").unwrap());

    change(&old, &no_sessions(), &AtomicBool::new(false), Some(&machine.other()), Some(&on_progress)).unwrap();

    assert_eq!(machine.record(), Record { location: Some(machine.other()), pending: Vec::new() });
}

#[test]
fn a_change_is_refused_while_a_run_holds_no_session_yet() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let (sessions, changing) = (no_sessions(), AtomicBool::new(false));
    let before = listing(machine.root.path());
    let (first, second) = (sessions.run(), sessions.run());

    for running in [first, second] {
        let error = change(&old, &sessions, &changing, Some(&machine.other()), None).unwrap_err();
        assert!(matches!(error, LocationError::InUse), "got {error:?}");
        assert_eq!(listing(machine.root.path()), before);
        drop(running);
    }

    change(&old, &sessions, &changing, Some(&machine.other()), None).unwrap();
}

#[test]
fn a_use_recorded_late_does_not_bring_the_record_back() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let (sessions, usage, changing) = (no_sessions(), Usage::new(&old.dirs.data), AtomicBool::new(false));
    let in_use = InUse { sessions: &sessions, usage: &usage, changing: &changing };
    change::change(&old, &in_use, Some(&machine.other()), None).unwrap();

    usage.touch("up_kyoto_4x_fp32");

    assert!(!old.dirs.data.join("model-usage.json").exists());
}

#[test]
fn a_second_change_is_refused() {
    let machine = Machine::new();
    let old = machine.default_place();
    let (sessions, changing) = (no_sessions(), AtomicBool::new(false));
    change(&old, &sessions, &changing, Some(&machine.other()), None).unwrap();

    let third = machine.root.path().join("third");
    std::fs::create_dir_all(&third).unwrap();
    let error = change(&old, &sessions, &changing, Some(&third), None).unwrap_err();

    assert!(matches!(error, LocationError::Changing), "got {error:?}");
    assert_eq!(machine.record().location, Some(machine.other()));
}

/// Sessions installing Kyoto from `server` into `place`, each opened by `build`.
fn sessions(
    server: &HfServer,
    place: &Place,
    build: impl Fn(BuildRequest) -> Result<u32, crate::error::SessionError> + Send + Sync + 'static,
) -> Sessions<u32> {
    server.put_model(&format!("{}.onnx", kyoto()), b"weights");
    let machine = machine_supporting(false, false, false);
    Sessions::serving(place.dirs.data.clone(), machine, server.models(), Arc::new(build))
}

#[tokio::test]
async fn a_change_is_refused_while_a_session_is_held_and_then_keeps_the_model_out_of_the_old_folder() {
    let server = HfServer::start();
    let machine = Machine::new();
    let old = machine.default_place();
    choose(&machine.base, CLI, None).unwrap();
    let sessions = sessions(&server, &old, |_| Ok(1));
    let changing = AtomicBool::new(false);
    let request = |interest| {
        let sessions = &sessions;
        async move { sessions.session(&kyoto(), &Default::default(), ExecutionProvider::Cpu, interest).await }
    };
    let interest = Interest::default();
    let held = request(&interest).await.unwrap();
    // The use is recorded on a thread of its own, which the listing below must not race.
    while !old.dirs.data.join("model-usage.json").is_file() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let before = listing(machine.root.path());

    let error = change(&old, sessions.cache(), &changing, Some(&machine.other()), None).unwrap_err();

    assert!(matches!(error, LocationError::InUse), "got {error:?}");
    assert_eq!(listing(machine.root.path()), before);
    assert_eq!(machine.record(), Record::default());

    drop(held);
    change(&old, sessions.cache(), &changing, Some(&machine.other()), None).unwrap();

    // The request waits at the door rather than installing into the folder that was deleted.
    let waited = tokio::time::timeout(Duration::from_millis(200), request(&interest)).await;
    assert!(waited.is_err(), "a model was opened after the location changed");
    assert!(!old.dirs.data.join("models").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_refused_while_a_session_is_being_built() {
    let server = HfServer::start();
    let machine = Machine::new();
    let old = machine.default_place();
    let (building, started) = std::sync::mpsc::channel();
    let (finish, finished) = std::sync::mpsc::channel::<()>();
    let finished = Mutex::new(finished);
    let sessions = Arc::new(sessions(&server, &old, move |_| {
        building.send(()).unwrap();
        finished.lock().unwrap().recv().unwrap();
        Ok(1)
    }));
    let request = tokio::spawn({
        let sessions = Arc::clone(&sessions);
        async move {
            let interest = Interest::default();
            sessions
                .session(&kyoto(), &Default::default(), ExecutionProvider::Cpu, &interest)
                .await
                .map(drop)
        }
    });
    tokio::task::spawn_blocking(move || started.recv().unwrap()).await.unwrap();

    let error = change(&old, sessions.cache(), &AtomicBool::new(false), Some(&machine.other()), None).unwrap_err();

    assert!(matches!(error, LocationError::InUse), "got {error:?}");
    assert!(listing(&machine.other()).is_empty());

    finish.send(()).unwrap();
    request.await.unwrap().unwrap();
}

#[tokio::test]
async fn an_initialized_application_reports_and_changes_its_location() {
    let server = HfServer::start();
    let machine = Machine::new();
    let opai = start(&machine, &server).await;
    assert!(opai.location().is_default());
    put(&opai.config_dir().join("models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx"), 5000);
    let stored = opai.stored_bytes().await.unwrap();
    assert!(stored > 5000, "{stored}");
    let (on_progress, seen) = recording();

    opai.change_location(Some(&machine.other()), Some(on_progress)).await.unwrap();

    assert_eq!(seen.lock().unwrap().last(), Some(&DeletionProgress { bytes: stored, total: stored }));
    assert!(opai.location().is_default(), "this process keeps the location it started with");
    assert!(!machine.default_place().dirs.root.exists());
    drop(opai);

    let opai = start(&machine, &server).await;
    assert_eq!(opai.location().parent(), machine.other());
    assert!(!opai.location().is_default());
}

// --- finishing a deletion ---

/// The next launch of `machine`, up to the point where the runtime is installed.
fn relaunch(machine: &Machine) -> Place {
    let (place, _claims) = claim(&machine.base, CLI).unwrap();
    finish_pending(&place, CLI);
    place
}

#[test]
fn a_deletion_that_was_killed_is_finished_by_the_next_launch() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    fill_home(&old.dirs.home);
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    // What a change killed part-way leaves: the new record, and some of the files.
    std::fs::remove_dir_all(old.dirs.data.join("models")).unwrap();
    let pending = vec![pending(old.location.parent(), false)];
    Record { location: Some(machine.other()), pending }.write(&machine.base.home()).unwrap();

    let place = relaunch(&machine);

    assert_eq!(place.location.parent(), machine.other());
    for gone in [old.dirs.root, old.dirs.data.join("engines"), old.dirs.data.join("cache")] {
        assert!(!gone.exists(), "{} was left", gone.display());
    }
    assert!(old.dirs.home.join("gui-settings.json").is_file());
    assert_eq!(machine.record(), Record { location: Some(machine.other()), pending: Vec::new() });
}

#[tokio::test]
async fn a_pending_deletion_is_finished_before_anything_is_installed() {
    let server = HfServer::start();
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    let waiting = vec![pending(old.location.parent(), false)];
    Record { location: Some(machine.other()), pending: waiting }
        .write(&machine.base.home())
        .unwrap();
    let left = Arc::new(Mutex::new(None));
    let on_plan: crate::OnPlan = {
        let (left, root) = (Arc::clone(&left), old.dirs.root.clone());
        Arc::new(move |_: &[crate::PlannedDependency]| *left.lock().unwrap() = Some(root.exists()))
    };

    start_reporting(&machine, &server, Some(on_plan)).await;

    assert_eq!(*left.lock().unwrap(), Some(false), "the old libraries were still there when the install began");
}

#[test]
#[cfg(unix)]
fn the_shared_folder_is_tried_once_and_our_own_files_until_they_are_gone() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let (library, models) = (old.dirs.root.join("onnx/1.0"), old.dirs.data.join("models"));
    let locks = || (ReadOnly::new(&library), ReadOnly::new(&models));

    // Neither can be deleted by the change, nor by the first launch after it.
    {
        let _locked = locks();
        change_to(&old, Some(&machine.other())).unwrap();
        assert_eq!(machine.record().pending, [pending(old.location.parent(), false)]);
        relaunch(&machine);
        assert_eq!(machine.record().pending, [pending(old.location.parent(), true)]);
    }

    // Another application installs, and the second launch deletes our own files alone.
    put(&old.dirs.root.join("onnx/2.0/libonnxruntime.so"), 10);
    relaunch(&machine);

    assert!(!models.exists());
    assert!(old.dirs.root.join("onnx/2.0/libonnxruntime.so").is_file());
    assert_eq!(machine.record().pending, []);
}

#[test]
#[cfg(unix)]
fn a_shared_folder_the_change_deleted_whole_is_not_tried_again() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    {
        let _locked = ReadOnly::new(&old.dirs.data.join("models"));
        change_to(&old, Some(&machine.other())).unwrap();
    }
    assert_eq!(machine.record().pending, [pending(old.location.parent(), true)]);

    // Another application installs before the next launch.
    put(&old.dirs.root.join("onnx/1.0/libonnxruntime.so"), 10);
    relaunch(&machine);

    assert!(old.dirs.root.join("onnx/1.0/libonnxruntime.so").is_file());
    assert!(!old.dirs.data.join("models").exists());
    assert_eq!(machine.record().pending, []);
}

#[test]
fn what_is_pending_in_the_location_in_use_is_dropped_and_kept_on_disk() {
    let machine = Machine::new();
    let old = machine.default_place();
    fill(&old);
    let record = Record { location: None, pending: vec![pending(old.location.parent(), false)] };
    record.write(&machine.base.home()).unwrap();
    let before = listing(machine.root.path());

    relaunch(&machine);

    assert_eq!(machine.record(), Record::default());
    // The claim's two files are what a launch adds.
    let after: Vec<PathBuf> = listing(machine.root.path())
        .into_iter()
        .filter(|path| !path.to_string_lossy().contains("instance."))
        .collect();
    assert_eq!(after, before);
}

#[test]
fn a_change_back_forgets_what_was_pending_there() {
    let machine = Machine::new();
    choose(&machine.base, CLI, Some(&machine.other())).unwrap();
    let pending = vec![pending(machine.base.parent(), true)];
    Record { location: Some(machine.other()), pending }.write(&machine.base.home()).unwrap();

    change_to(&machine.other_place(), None).unwrap();

    assert_eq!(machine.record(), Record::default());
}

#[test]
fn what_is_pending_on_a_missing_drive_or_in_use_by_someone_else_waits() {
    let machine = Machine::new();
    let missing = machine.root.path().join("missing");
    let old = machine.other_place();
    fill(&old);
    let waiting = vec![pending(&missing, false), pending(&machine.other(), false)];
    Record { location: None, pending: waiting.clone() }.write(&machine.base.home()).unwrap();
    let mut held = child_holding(&old.dirs.data);

    relaunch(&machine);

    assert_eq!(machine.record().pending, waiting);
    assert!(old.dirs.data.join("models").is_dir());

    let _ = held.kill();
    let _ = held.wait();
    relaunch(&machine);

    assert_eq!(machine.record().pending, [pending(&missing, false)]);
    assert!(listing(&machine.other()).is_empty());
}
