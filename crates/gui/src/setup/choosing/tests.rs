//! From the window opening to the initialization, with a scripted location and attempts ended by hand.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit as gpui;
use gpui_kit::{AppContext, Entity, TestAppContext};
use opai::{InitError, LibraryPath, LocationError};

use super::{Choosing, Message, RESTART_GRACE, Why};
use crate::images::backend::scripted::Scripted as Picker;
use crate::setup::Setup;
use crate::setup::fixtures::{plan, progress};
use crate::setup::location::scripted::{DEFAULT, Scripted, default_folder};
use crate::setup::location::{Folder, Standing};
use crate::setup::state::{RowState, Status};
use crate::setup::tests::{Attempts, succeed};

/// A setup that was started, and what it asks.
struct Started {
    setup: Entity<Setup>,
    locations: Scripted,
    picker: Picker,
    attempts: Attempts,
}

impl Started {
    fn status(&self, cx: &TestAppContext) -> Status {
        self.setup.read_with(cx, |setup, _| setup.status())
    }

    /// The location screen's state. Panics if it is not up.
    fn screen(&self, cx: &TestAppContext) -> Choosing {
        self.setup
            .read_with(cx, |setup, _| setup.choosing().expect("the location screen is up").clone())
    }

    fn act(&self, action: fn(&mut Setup, &mut gpui::Context<Setup>), cx: &mut TestAppContext) {
        self.setup.update(cx, action);
        cx.run_until_parked();
    }

    /// Browse… with the picker answering `path`.
    fn browse(&self, path: Option<&str>, cx: &mut TestAppContext) {
        self.picker.pick_folder_next(path);
        self.act(Setup::browse, cx);
    }

    fn chosen(&self) -> Vec<Folder> {
        self.locations.state().chosen.borrow().clone()
    }
}

fn custom(path: &str) -> Folder {
    Folder { path: path.into(), is_default: false }
}

fn unwritable(path: &str) -> LocationError {
    LocationError::NotWritable { path: path.into(), source: std::io::Error::other("denied") }
}

/// A setup started where the location stands as `standing`, or could not be read, after `script` changed the answers.
fn started_with(standing: Option<Standing>, script: impl FnOnce(&Scripted), cx: &mut TestAppContext) -> Started {
    let (locations, picker) = cx.update(|cx| {
        crate::settings::init_in(cx, None);
        (Scripted::install(cx), Picker::install(cx))
    });
    *locations.state().standing.borrow_mut() = standing;
    script(&locations);
    let attempts = Attempts::default();
    let setup = cx.new(|_| Setup::scripted(&attempts));
    setup.update(cx, |setup, cx| setup.start(cx));
    cx.run_until_parked();
    Started { setup, locations, picker, attempts }
}

fn started(standing: Standing, cx: &mut TestAppContext) -> Started {
    started_with(Some(standing), |_| {}, cx)
}

/// Where the missing location was.
fn unplugged() -> Option<PathBuf> {
    Some("/Volumes/Photos".into())
}

fn unavailable() -> InitError {
    InitError::LocationUnavailable { path: unplugged() }
}

#[gpui::test]
fn an_available_location_initializes_without_a_dialog(cx: &mut TestAppContext) {
    let app = started(Standing::Available, cx);

    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.status(cx), Status::Idle);
    assert!(app.chosen().is_empty());
}

#[gpui::test]
fn a_new_user_is_asked_and_nothing_begins(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);

    assert_eq!(app.status(cx), Status::Choosing);
    assert_eq!(app.screen(cx), Choosing::new(Why::New, default_folder()));
    assert_eq!(app.attempts.count(), 0);
    assert!(app.chosen().is_empty());
}

#[gpui::test]
fn a_missing_location_is_asked_about_with_the_default_selected(cx: &mut TestAppContext) {
    for path in [unplugged(), None] {
        let app = started(Standing::Unavailable(path.clone()), cx);

        assert_eq!(app.screen(cx), Choosing::new(Why::Missing(path), default_folder()));
        assert_eq!(app.attempts.count(), 0);
        assert!(app.chosen().is_empty(), "the record was changed before the user continued");
    }
}

#[gpui::test]
fn a_standing_that_cannot_be_read_goes_on_to_initialize(cx: &mut TestAppContext) {
    let app = started_with(None, |_| {}, cx);

    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.status(cx), Status::Idle);
}

#[gpui::test]
fn a_location_that_goes_missing_during_an_attempt_or_a_retry_is_asked_about(cx: &mut TestAppContext) {
    let app = started(Standing::Available, cx);
    app.attempts.fail(unavailable());
    cx.run_until_parked();
    assert_eq!(app.screen(cx).why, Why::Missing(unplugged()));

    let app = started(Standing::Available, cx);
    app.attempts.fail(InitError::Transfer { dependency: "ONNX Runtime", reason: "reset".into() });
    cx.run_until_parked();
    assert_eq!(app.status(cx), Status::Failed);
    app.act(Setup::start, cx);
    assert_eq!((app.attempts.count(), app.status(cx)), (2, Status::Running));
    app.attempts.fail(unavailable());
    cx.run_until_parked();
    assert_eq!(app.screen(cx).why, Why::Missing(unplugged()));
}

#[gpui::test]
fn a_new_user_with_no_default_location_to_offer_goes_on_to_initialize(cx: &mut TestAppContext) {
    let app = started_with(Some(Standing::NotChosen), |locations| locations.state().no_default.set(true), cx);

    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.status(cx), Status::Idle);
}

#[gpui::test]
fn a_missing_location_with_no_default_to_offer_is_a_failed_setup(cx: &mut TestAppContext) {
    let missing = Some(Standing::Unavailable(unplugged()));
    let app = started_with(missing, |locations| locations.state().no_default.set(true), cx);
    assert_eq!(app.attempts.count(), 1);

    app.attempts.fail(unavailable());
    cx.run_until_parked();

    assert_eq!(app.status(cx), Status::Failed);
    assert_eq!(app.attempts.count(), 1, "the attempt was repeated by itself");
}

#[gpui::test]
fn starting_again_while_the_user_is_asked_does_nothing(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    let before = app.screen(cx);

    app.act(Setup::start, cx);

    assert_eq!(app.screen(cx), before);
    assert_eq!(app.attempts.count(), 0);
}

#[gpui::test]
fn a_picked_folder_is_selected_with_its_free_space_and_the_default_can_come_back(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.locations.land_space(DEFAULT, Some(312));
    cx.run_until_parked();
    assert_eq!(app.screen(cx).free, Some(312));

    app.browse(Some("/Volumes/Big"), cx);
    assert_eq!(app.screen(cx).selected, custom("/Volumes/Big"));
    assert_eq!(app.screen(cx).free, None, "the default location's free space is shown for another folder");
    app.locations.land_space("/Volumes/Big", Some(1600));
    cx.run_until_parked();
    assert_eq!(app.screen(cx).free, Some(1600));

    app.act(Setup::use_default, cx);
    assert_eq!(app.screen(cx).selected, default_folder());
    app.locations.land_space(DEFAULT, Some(311));
    cx.run_until_parked();
    assert_eq!(app.screen(cx).free, Some(311));
}

#[gpui::test]
fn a_refused_folder_keeps_the_earlier_selection_and_says_why(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.browse(Some("/Volumes/Big"), cx);

    *app.locations.state().refusal.borrow_mut() = Some(unwritable("/System"));
    app.browse(Some("/System"), cx);
    assert_eq!(app.screen(cx).selected, custom("/Volumes/Big"));
    assert_eq!(app.screen(cx).message, Some(Message::NotWritable));

    // A dismissal is not an answer to it.
    app.browse(None, cx);
    assert_eq!(app.screen(cx).message, Some(Message::NotWritable));

    // An accepted folder is, and so is going back to the default.
    app.browse(Some("/Volumes/Other"), cx);
    assert_eq!(app.screen(cx).message, None);
    *app.locations.state().refusal.borrow_mut() = Some(LocationError::InsideApplication { path: DEFAULT.into() });
    app.browse(Some("/inside"), cx);
    assert_eq!(app.screen(cx).message, Some(Message::InsideApplication));
    app.act(Setup::use_default, cx);
    assert_eq!(app.screen(cx).message, None);
}

#[test]
fn every_refusal_has_its_own_message_and_the_rest_share_one() {
    let io = || std::io::Error::other("denied");
    let path = || PathBuf::from("/a");
    for (error, message) in [
        (unwritable("/a"), Message::NotWritable),
        (LocationError::NotAFolder { path: path() }, Message::NotAFolder),
        (LocationError::InsideApplication { path: path() }, Message::InsideApplication),
        (LocationError::AlreadyRunning { holder: None }, Message::AlreadyRunning),
        (LocationError::NotAbsolute { path: path() }, Message::Other),
        (LocationError::Io { path: path(), source: io() }, Message::Other),
        (LocationError::Cancelled, Message::Other),
    ] {
        assert_eq!(Message::of(&error), message, "{error:?}");
    }
}

#[gpui::test]
fn a_dismissed_picker_changes_nothing(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.browse(Some("/Volumes/Big"), cx);
    let before = app.screen(cx);

    app.browse(None, cx);

    assert_eq!(app.screen(cx), before);
}

#[gpui::test]
fn a_late_answer_for_another_folder_is_dropped(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);

    // The default location's free space, after another folder was selected.
    app.browse(Some("/Volumes/Big"), cx);
    app.locations.land_space(DEFAULT, Some(312));
    cx.run_until_parked();
    assert_eq!(app.screen(cx).free, None);

    // A folder whose check ends after the user went back to the default.
    app.setup.update(cx, |setup, cx| {
        setup.pick("/Volumes/Slow".into(), cx);
        setup.use_default(cx);
    });
    cx.run_until_parked();
    assert_eq!(app.screen(cx).selected, default_folder());
}

#[gpui::test]
fn the_download_size_is_kept_once_known_and_its_absence_is_no_error(cx: &mut TestAppContext) {
    let size = |app: &Started, cx: &TestAppContext| app.setup.read_with(cx, |setup, _| setup.download_size());

    let known = started_with(Some(Standing::NotChosen), |locations| locations.state().size.set(Some(9_000_000)), cx);
    assert_eq!(size(&known, cx), Some(9_000_000));

    let unknown = started(Standing::NotChosen, cx);
    assert_eq!(size(&unknown, cx), None);
    assert_eq!(unknown.screen(cx).message, None);
    unknown.act(Setup::confirm, cx);
    assert_eq!(unknown.attempts.count(), 1, "Continue waited for the size");
}

#[gpui::test]
fn continue_records_the_selection_and_the_first_transfer_brings_the_setup_dialog(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.browse(Some("/Volumes/Big"), cx);

    app.act(Setup::confirm, cx);
    assert_eq!(app.chosen(), [custom("/Volumes/Big")]);
    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.locations.state().restarts.get(), 0, "a path that is ready restarted");
    assert!(app.screen(cx).busy);

    app.attempts.report(plan());
    app.attempts.report(progress("ONNX Runtime", RowState::Installed, 1.0));
    cx.run_until_parked();
    assert!(app.screen(cx).busy, "the screen went before there was work to show");

    app.attempts.report(progress("NVIDIA CUDA", RowState::Downloading, 0.0));
    cx.run_until_parked();
    assert_eq!(app.status(cx), Status::Running);
}

#[gpui::test]
fn continuing_without_the_missing_drive_records_the_default(cx: &mut TestAppContext) {
    let app = started(Standing::Unavailable(unplugged()), cx);

    app.act(Setup::confirm, cx);

    assert_eq!(app.chosen(), [default_folder()]);
    assert_eq!(app.attempts.count(), 1);
}

#[gpui::test]
fn a_folder_with_everything_installed_goes_straight_to_ready(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _watching = cx.update(|cx| {
        let seen = seen.clone();
        cx.observe(&app.setup, move |setup, cx| seen.borrow_mut().push(setup.read(cx).status()))
    });

    app.act(Setup::confirm, cx);
    app.attempts.report(plan());
    for name in ["ONNX Runtime", "NVIDIA CUDA", "NVIDIA cuDNN", "NVIDIA TensorRT"] {
        app.attempts.report(progress(name, RowState::Installed, 1.0));
    }
    cx.run_until_parked();
    succeed(&app.setup, cx);

    assert_eq!(app.status(cx), Status::Ready);
    assert!(!seen.borrow().contains(&Status::Running), "the setup dialog was shown: {:?}", seen.borrow());
}

#[gpui::test]
fn a_record_that_fails_keeps_the_screen_usable_with_its_message(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    *app.locations.state().unrecorded.borrow_mut() = Some(LocationError::AlreadyRunning { holder: None });

    app.act(Setup::confirm, cx);
    assert_eq!(app.attempts.count(), 0);
    let screen = app.screen(cx);
    assert_eq!((screen.busy, screen.message), (false, Some(Message::AlreadyRunning)));

    app.act(Setup::confirm, cx);
    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.screen(cx).message, None);
}

#[gpui::test]
fn nothing_on_the_screen_works_while_it_is_busy(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.browse(Some("/Volumes/Big"), cx);
    app.act(Setup::confirm, cx);

    app.act(Setup::confirm, cx);
    app.act(Setup::use_default, cx);
    app.browse(Some("/Volumes/Other"), cx);

    assert_eq!(app.attempts.count(), 1, "a second Continue began another attempt");
    assert_eq!(app.chosen().len(), 1);
    assert_eq!(app.screen(cx).selected, custom("/Volumes/Big"));
}

#[gpui::test]
fn a_failed_attempt_after_continue_is_the_failure_dialog(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.act(Setup::confirm, cx);

    app.attempts.fail(InitError::Transfer { dependency: "ONNX Runtime", reason: "offline".into() });
    cx.run_until_parked();

    assert_eq!(app.status(cx), Status::Failed);
}

#[gpui::test]
fn a_search_path_that_cannot_follow_initializes_without_a_restart(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    *app.locations.state().unfollowed.borrow_mut() = Some(unavailable());

    app.act(Setup::confirm, cx);

    assert_eq!(app.chosen(), [default_folder()]);
    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.locations.state().restarts.get(), 0);
}

#[gpui::test]
fn a_location_this_process_cannot_load_from_restarts_once_and_installs_nothing(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.locations.state().library_path.set(LibraryPath::RestartNeeded);

    app.act(Setup::confirm, cx);
    cx.executor().advance_clock(RESTART_GRACE - Duration::from_millis(1));
    cx.run_until_parked();

    assert_eq!(app.chosen().len(), 1);
    assert_eq!(app.locations.state().restarts.get(), 1);
    assert_eq!(app.attempts.count(), 0, "something was installed before the restart");
    assert!(app.screen(cx).busy);
}

#[gpui::test]
fn a_restart_that_does_not_happen_goes_on_to_initialize(cx: &mut TestAppContext) {
    let app = started(Standing::NotChosen, cx);
    app.locations.state().library_path.set(LibraryPath::RestartNeeded);
    app.act(Setup::confirm, cx);

    cx.executor().advance_clock(RESTART_GRACE);
    cx.run_until_parked();

    assert_eq!(app.attempts.count(), 1);
    assert_eq!(app.locations.state().restarts.get(), 1);
}
