use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit as gpui;
use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

use opai::SupportedProviders;

use super::{COPIED_FOR, Modal, Shell};
use crate::drawer::DRAWER_BLEEDING;
use crate::navbar;
use crate::settings;
use crate::setup::fixtures::{plan, progress};
use crate::setup::state::SetupRow;
use crate::setup::state::{RowState, Status};
use crate::setup::{Report, SetupError};

/// The shell at the window's default size. Its own `start` fails at once in a test, which has no runtime.
fn shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, None);
        crate::images::test_init(cx);
    });
    cx.update(crate::setup::location::scripted::Scripted::ensure);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.simulate_resize(size(px(1280.0), px(720.0)));
    cx.run_until_parked();
    (shell, cx)
}

/// The shell inside Kit's `Root`, as `gpui_kit::open_window` puts it: the root is what turns Tab into a focus move
/// and keeps it inside a focus trap.
fn shell_in_root(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, None);
        crate::images::test_init(cx);
    });
    let (shell, cx) = super::test_root_shell(cx);
    cx.run_until_parked();
    (shell, cx)
}

/// Puts the shell's setup at `status` with `reports` applied, and draws the frame.
fn replay(shell: &Entity<Shell>, status: Status, reports: Vec<Report>, cx: &mut VisualTestContext) {
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    cx.update(|_, cx| {
        setup.update(cx, |setup, cx| {
            setup.replay(status, reports);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// Ends the shell's setup with `error`, and draws the frame.
fn fail(shell: &Entity<Shell>, error: SetupError, cx: &mut VisualTestContext) {
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    cx.update(|_, cx| {
        setup.update(cx, |setup, cx| {
            setup.fail(error);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// What a machine with an RTX card offers: CUDA, and TensorRT on it.
fn rtx() -> SupportedProviders {
    SupportedProviders { cpu: true, coreml: false, cuda: true, tensorrt: true, webgpu: false }
}

/// Ends the shell's setup in success with `providers` offered, and draws the frame.
fn ready(shell: &Entity<Shell>, providers: SupportedProviders, cx: &mut VisualTestContext) {
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    cx.update(|_, cx| {
        setup.update(cx, |setup, cx| {
            setup.ready(providers);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn tensorrt_up(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("tensorrt-overlay").is_some()
}

fn dialog_holds_focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| shell.read(cx).dialog_focus.contains_focused(window, cx))
}

/// The failure `opai` reports for a transfer cut short, with the long reason a real one carries.
fn transfer() -> SetupError {
    SetupError::Initialize(opai::InitError::Transfer {
        dependency: "NVIDIA CUDA",
        reason: "error sending request for url (https://github.com/vegidio/open-photo-ai/releases/download/cuda/\
                     12.9.1/cuda-12.9.1-linux-x64.7z): connection closed before message completed"
            .into(),
    })
}

fn unrecoverable() -> SetupError {
    SetupError::Initialize(opai::InitError::UnsupportedPlatform {
        dependency: "ONNX Runtime",
        os: "plan9",
        arch: "mips",
    })
}

fn other() -> SetupError {
    SetupError::Initialize(opai::InitError::AlreadyRunning { holder: None })
}

/// The four-row plan with the runtime installed and CUDA part way through its download.
fn downloading_cuda() -> Vec<Report> {
    vec![
        plan(),
        progress("ONNX Runtime", RowState::Installed, 1.0),
        progress("NVIDIA CUDA", RowState::Downloading, 0.4),
    ]
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

fn status(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Status {
    cx.update(|_, cx| shell.read(cx).setup.read(cx).status())
}

/// Each row's height and whether it has a track.
fn rows(cx: &mut VisualTestContext) -> Vec<(f32, bool)> {
    const ROWS: [&str; 4] = ["setup-row-0", "setup-row-1", "setup-row-2", "setup-row-3"];
    const TRACKS: [&str; 4] = ["setup-row-0-track", "setup-row-1-track", "setup-row-2-track", "setup-row-3-track"];

    ROWS.iter()
        .zip(TRACKS)
        .map(|(row, track)| {
            let row = cx.debug_bounds(row).expect("every plan row is drawn");
            (f32::from(row.size.height), cx.debug_bounds(track).is_some())
        })
        .collect()
}

#[gpui::test]
fn the_canvas_fills_below_the_navbar_and_stops_above_the_drawer(cx: &mut TestAppContext) {
    let (_, cx) = shell(cx);

    let window = cx.update(|window, _| window.viewport_size());
    let region = cx.debug_bounds("canvas-region").expect("the canvas region is drawn");
    let preview = cx.debug_bounds("preview").expect("the canvas is drawn");

    assert_eq!(region.origin.y, navbar::HEIGHT);
    assert_eq!(region.size.height, window.height - navbar::HEIGHT);
    assert_eq!(preview.origin, region.origin);
    assert_eq!(preview.bottom(), window.height - DRAWER_BLEEDING);
    assert_eq!(region.size.width, window.width - crate::sidebar::WIDTH);
}

#[gpui::test]
fn the_setup_dialog_is_up_only_while_choosing_running_or_failed(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);

    for (state, shown) in [
        (Status::Idle, false),
        (Status::Choosing, true),
        (Status::Running, true),
        (Status::Failed, true),
        (Status::Ready, false),
    ] {
        replay(&shell, state, vec![plan()], cx);
        assert_eq!(cx.debug_bounds("setup-overlay").is_some(), shown, "{state:?}");
    }
}

#[gpui::test]
fn the_setup_dialog_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, vec![plan(), progress("NVIDIA CUDA", RowState::Downloading, 0.4)], cx);

    let card = cx.debug_bounds("setup-card").expect("the dialog is up");
    assert_eq!(card.size.width, crate::setup::dialog::WIDTH);
    assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog holds focus");

    cx.simulate_keystrokes("escape");
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(status(&shell, cx), Status::Running);
    assert!(cx.debug_bounds("setup-overlay").is_some());

    let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
    let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
    cx.simulate_click(switch.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
}

#[gpui::test]
fn the_dialog_gives_focus_back_when_it_closes_so_tab_moves_through_the_frame(cx: &mut TestAppContext) {
    let (shell, cx) = shell_in_root(cx);
    replay(&shell, Status::Running, vec![plan()], cx);
    assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog holds focus");

    replay(&shell, Status::Ready, vec![], cx);
    assert!(!cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog kept focus");

    crate::ui::test_press("tab", cx);
    let first = cx.update(|window, cx| window.focused(cx));
    crate::ui::test_press("tab", cx);
    let second = cx.update(|window, cx| window.focused(cx));
    assert!(first.is_some() && first != second, "Tab does not move through the frame");
}

#[gpui::test]
fn the_keyboard_cannot_reach_the_switch_behind_the_setup_dialog(cx: &mut TestAppContext) {
    let (shell, cx) = shell_in_root(cx);
    replay(&shell, Status::Running, vec![plan(), progress("NVIDIA CUDA", RowState::Downloading, 0.4)], cx);
    let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);

    for _ in 0..3 {
        crate::ui::test_press("tab", cx);
        crate::ui::test_press("space", cx);
    }
    cx.run_until_parked();

    assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "a key reached the switch");
    assert!(
        cx.update(|window, cx| shell.read(cx).dialog_focus.contains_focused(window, cx)),
        "Tab took focus out of the dialog"
    );
}

#[gpui::test]
fn only_working_rows_have_a_track_and_the_hand_off_is_one_frame(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    // The design's 40px and 54px rows: 10px vertical padding, the 13px name on a 1.5 line (19.5px), the 14px slot
    // while working, and the 1px bottom border.
    let (resting, working) = (40.5, 54.5);

    replay(
        &shell,
        Status::Running,
        vec![
            plan(),
            progress("ONNX Runtime", RowState::Installed, 1.0),
            progress("NVIDIA CUDA", RowState::Downloading, 0.4),
        ],
        cx,
    );
    assert_eq!(rows(cx), [(resting, false), (working, true), (resting, false), (resting, false)]);

    // CUDA has finished and cuDNN has not started: CUDA is held in its working state, track and all.
    replay(&shell, Status::Running, vec![progress("NVIDIA CUDA", RowState::Extracting, 1.0)], cx);
    assert_eq!(rows(cx), [(resting, false), (working, true), (resting, false), (resting, false)]);

    // cuDNN's first report: CUDA settles and cuDNN starts in the same frame.
    replay(&shell, Status::Running, vec![progress("NVIDIA cuDNN", RowState::Downloading, 0.0)], cx);
    assert_eq!(rows(cx), [(resting, false), (resting, false), (working, true), (resting, false)]);
}

#[gpui::test]
fn a_transfer_failure_keeps_the_card_height_and_marks_the_row_that_stopped(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    let (resting, working) = (40.5, 54.5);

    // The card's height, on the one-row plan every macOS launch has. One row because a test lays text out with no
    // real glyph widths, so a longer summary would wrap to a third line here that it does not on screen (checked
    // by screenshot for every shape).
    let runtime = Report::Plan(vec![SetupRow::queued("ONNX Runtime", 184_000_000)]);
    replay(&shell, Status::Running, vec![runtime, progress("ONNX Runtime", RowState::Downloading, 0.3)], cx);
    let before = cx.debug_bounds("setup-card").expect("the dialog is up").size.height;
    fail(&shell, transfer(), cx);
    let after = cx.debug_bounds("setup-card").expect("the failure dialog is up").size.height;
    assert_eq!(after, before, "the card changed height when the attempt failed");
    assert_eq!(f32::from(cx.debug_bounds("setup-row-0").unwrap().size.height), working);

    // The four-row plan, failed on CUDA.
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);
    // The stopped row keeps its height with the reason in the track's place, and no row has a track.
    assert_eq!(rows(cx), [(resting, false), (working, false), (resting, false), (resting, false)]);
    let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
    let stopped = cx.debug_bounds("setup-row-1").unwrap();
    assert!(stopped.contains(&reason.center()), "the reason is not in the stopped row");
}

#[gpui::test]
fn try_again_is_withheld_only_where_a_second_attempt_cannot_succeed(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);

    for (error, offered) in [(transfer(), true), (other(), true), (unrecoverable(), false)] {
        let kind = error.failure();
        fail(&shell, error, cx);
        assert_eq!(cx.debug_bounds("setup-retry").is_some(), offered, "{kind:?}");
    }
}

#[gpui::test]
fn the_throttling_note_is_shown_only_for_transfers(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);

    for (error, shown) in [(transfer(), true), (other(), false), (unrecoverable(), false)] {
        let kind = error.failure();
        fail(&shell, error, cx);
        assert_eq!(cx.debug_bounds("setup-note").is_some(), shown, "{kind:?}");
    }
}

#[gpui::test]
fn a_failure_with_no_stopped_row_puts_the_reason_under_the_list(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    // The hand-off: CUDA finished and cuDNN has not reported.
    replay(
        &shell,
        Status::Running,
        vec![
            plan(),
            progress("ONNX Runtime", RowState::Installed, 1.0),
            progress("NVIDIA CUDA", RowState::Extracting, 1.0),
        ],
        cx,
    );
    fail(&shell, other(), cx);

    let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
    let last = cx.debug_bounds("setup-row-3").unwrap();
    assert!(reason.top() > last.bottom(), "the reason is not under the list");
    assert_eq!(rows(cx), [(40.5, false); 4]);
}

#[gpui::test]
fn a_failure_after_every_row_installed_puts_the_reason_under_the_list(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    // `failure-none`: every component finished, then a failure that belongs to none of them.
    let mut reports = vec![plan(), progress("ONNX Runtime", RowState::Installed, 1.0)];
    reports.extend(
        ["NVIDIA CUDA", "NVIDIA cuDNN", "NVIDIA TensorRT"].map(|name| progress(name, RowState::Extracting, 1.0)),
    );
    replay(&shell, Status::Running, reports, cx);
    fail(&shell, other(), cx);

    let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
    let last = cx.debug_bounds("setup-row-3").unwrap();
    assert!(reason.top() > last.bottom(), "the reason is not under the list");
    assert_eq!(rows(cx), [(40.5, false); 4]);
    assert!(
        cx.debug_bounds("setup-note").is_none(),
        "the throttling note is shown for a failure of another kind"
    );
}

#[gpui::test]
fn the_failure_dialog_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);

    cx.simulate_keystrokes("escape");
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    assert_eq!(status(&shell, cx), Status::Failed);
    assert!(cx.debug_bounds("setup-overlay").is_some());

    let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
    let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
    cx.simulate_click(switch.center(), Modifiers::default());
    assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
}

#[gpui::test]
fn a_click_copies_the_whole_reason_and_confirms_it_for_a_while(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);
    let reason = cx.debug_bounds("setup-error-reason").unwrap().center();

    cx.simulate_click(reason, Modifiers::default());
    // The whole message, including the part the ellipsis hides.
    assert_eq!(clipboard(cx), Some(transfer().to_string()));
    assert!(cx.debug_bounds("setup-error-copied").is_some(), "Copied! is not up");

    // A second copy restarts the timer.
    cx.executor().advance_clock(COPIED_FOR - Duration::from_millis(400));
    cx.run_until_parked();
    cx.simulate_click(reason, Modifiers::default());
    cx.executor().advance_clock(COPIED_FOR - Duration::from_millis(400));
    cx.run_until_parked();
    assert!(cx.debug_bounds("setup-error-copied").is_some(), "the second copy did not restart the timer");

    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert!(cx.debug_bounds("setup-error-copied").is_none(), "Copied! outlived its timer");
}

#[gpui::test]
fn a_drag_across_the_reason_does_not_copy(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);
    let reason = cx.debug_bounds("setup-error-reason").unwrap();

    let from = point(reason.left() + px(4.0), reason.center().y);
    let to = point(reason.left() + px(120.0), reason.center().y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());

    assert_ne!(clipboard(cx), Some(transfer().to_string()));
    assert!(cx.debug_bounds("setup-error-copied").is_none());
}

#[gpui::test]
fn try_again_returns_to_progress_with_the_previous_rows_and_draws_a_second_failure(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);
    let at = cx.debug_bounds("setup-error-reason").unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    assert!(cx.debug_bounds("setup-error-copied").is_some());

    // Every state the setup passes through on the way.
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _observer = cx.update(|_, cx| {
        let seen = seen.clone();
        cx.observe(&setup, move |setup, cx| {
            let setup = setup.read(cx);
            seen.borrow_mut().push((setup.status(), setup.rows().len()));
        })
    });

    let at = cx.debug_bounds("setup-retry").unwrap().center();
    cx.simulate_click(at, Modifiers::default());

    // Back to Running with the previous plan's rows - and then, since a test has no async runtime, a second
    // failure of its own.
    assert_eq!(seen.borrow().first(), Some(&(Status::Running, 4)));
    assert_eq!(status(&shell, cx), Status::Failed);
    assert!(cx.debug_bounds("setup-overlay").is_some());
    assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog lost focus");
    assert!(cx.debug_bounds("setup-error-copied").is_none(), "Copied! survived Try again");

    // The second failure's reason is what is drawn and copied.
    let at = cx.debug_bounds("setup-error-reason").unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    assert_eq!(clipboard(cx).as_deref(), Some("the async runtime was never started"));
}

#[test]
fn the_rule_derives_at_most_one_dialog() {
    let none = SupportedProviders::detect(false, false);
    let cuda_only = SupportedProviders { tensorrt: false, ..rtx() };

    for providers in [None, Some(&none), Some(&cuda_only), Some(&rtx())] {
        for asked in [false, true] {
            // Installing or failed: the setup dialog, whatever else is true.
            for settings_open in [false, true] {
                assert_eq!(
                    Modal::of(Status::Running, providers, asked, settings_open.then_some(Modal::Settings)),
                    Some(Modal::Setup)
                );
                assert_eq!(
                    Modal::of(Status::Failed, providers, asked, settings_open.then_some(Modal::Settings)),
                    Some(Modal::Setup)
                );
            }
            // Before anything has reported work: nothing but Settings, if it is open.
            assert_eq!(Modal::of(Status::Idle, providers, asked, None), None);
            assert_eq!(Modal::of(Status::Idle, providers, asked, Some(Modal::Settings)), Some(Modal::Settings));
        }
    }

    // Ready: the question only where TensorRT is offered and it has not been answered, over Settings.
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), false, None), Some(Modal::TensorRt));
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), false, Some(Modal::Settings)), Some(Modal::TensorRt));
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), true, None), None);
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), true, Some(Modal::Settings)), Some(Modal::Settings));
    assert_eq!(Modal::of(Status::Ready, Some(&cuda_only), false, None), None);
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, None), None);
    assert_eq!(Modal::of(Status::Ready, None, false, None), None);

    // The Select faces dialog last: setup, the TensorRT question and Settings all take precedence.
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Faces)), Some(Modal::Faces));
    assert_eq!(Modal::of(Status::Running, Some(&none), false, Some(Modal::Faces)), Some(Modal::Setup));
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), false, Some(Modal::Faces)), Some(Modal::TensorRt));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Settings)), Some(Modal::Settings));

    // The Crop/Rotate dialog after every other.
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Crop)), Some(Modal::Crop));
    assert_eq!(Modal::of(Status::Running, Some(&none), false, Some(Modal::Crop)), Some(Modal::Setup));
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), false, Some(Modal::Crop)), Some(Modal::TensorRt));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Settings)), Some(Modal::Settings));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Faces)), Some(Modal::Faces));

    // The export dialog after every other.
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Export)), Some(Modal::Export));
    assert_eq!(Modal::of(Status::Running, Some(&none), false, Some(Modal::Export)), Some(Modal::Setup));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Settings)), Some(Modal::Settings));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Crop)), Some(Modal::Crop));

    // The About dialog after every other.
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::About)), Some(Modal::About));
    assert_eq!(Modal::of(Status::Idle, Some(&none), false, Some(Modal::About)), Some(Modal::About));
    assert_eq!(Modal::of(Status::Running, Some(&none), false, Some(Modal::About)), Some(Modal::Setup));
    assert_eq!(Modal::of(Status::Ready, Some(&rtx()), false, Some(Modal::About)), Some(Modal::TensorRt));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Settings)), Some(Modal::Settings));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Faces)), Some(Modal::Faces));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Crop)), Some(Modal::Crop));
    assert_eq!(Modal::of(Status::Ready, Some(&none), false, Some(Modal::Export)), Some(Modal::Export));
}

#[gpui::test]
fn the_tensorrt_question_is_up_only_when_ready_with_tensorrt_and_unanswered(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    // A test's own start fails at once: the setup dialog, never the question.
    assert!(cx.debug_bounds("setup-overlay").is_some());
    assert!(!tensorrt_up(cx));

    // Ready without TensorRT.
    ready(&shell, SupportedProviders { tensorrt: false, ..rtx() }, cx);
    assert!(!tensorrt_up(cx));

    // Ready with it, and unanswered.
    ready(&shell, rtx(), cx);
    assert!(tensorrt_up(cx));
    assert!(cx.debug_bounds("setup-overlay").is_none(), "both dialogs are up");
    let card = cx.debug_bounds("tensorrt-card").expect("the card is drawn");
    assert_eq!(card.size.width, crate::tensorrt::WIDTH);

    // Answered on an earlier launch.
    cx.update(|_, cx| settings::answer_tensorrt(cx, true));
    cx.run_until_parked();
    assert!(!tensorrt_up(cx));
}

#[gpui::test]
fn the_tensorrt_question_is_never_up_while_the_setup_dialog_is(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);

    for status in [Status::Running, Status::Failed] {
        replay(&shell, status, downloading_cuda(), cx);
        assert!(cx.debug_bounds("setup-overlay").is_some(), "{status:?}");
        assert!(!tensorrt_up(cx), "{status:?}");
    }
}

#[gpui::test]
fn the_tensorrt_question_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    ready(&shell, rtx(), cx);
    assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");

    cx.simulate_keystrokes("escape");
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(tensorrt_up(cx), "dismissed without an answer");
    assert!(!cx.update(|_, cx| settings::tensorrt_asked(cx)), "a dismissal was recorded as an answer");

    let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
    let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
    cx.simulate_click(switch.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
}

#[gpui::test]
fn tab_stays_inside_the_tensorrt_question(cx: &mut TestAppContext) {
    let (shell, cx) = shell_in_root(cx);
    ready(&shell, rtx(), cx);
    assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");

    for press in 0..4 {
        crate::ui::test_press("tab", cx);
        assert!(dialog_holds_focus(&shell, cx), "Tab {press} took focus out of the question");
    }
    assert!(tensorrt_up(cx));
}

/// Answers the question with the button `answer` and checks it is down with `processor` recorded.
fn answer_sets(answer: &'static str, processor: opai::ExecutionProvider, cx: &mut TestAppContext) {
    let (shell, cx) = shell_in_root(cx);
    // A processor neither answer sets, so each answer is seen to write its own.
    cx.update(|_, cx| settings::update(cx, |settings| settings.processor = opai::ExecutionProvider::CoreMl));
    ready(&shell, rtx(), cx);

    let at = cx.debug_bounds(answer).expect("the answer is drawn").center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();

    assert!(!tensorrt_up(cx), "{answer} left the question up");
    assert_eq!(cx.update(|_, cx| settings::get(cx).processor), processor, "{answer}");
    assert!(cx.update(|_, cx| settings::tensorrt_asked(cx)), "{answer} was not recorded");
    assert!(!dialog_holds_focus(&shell, cx), "{answer}: the question kept focus");
}

#[gpui::test]
fn yes_takes_the_question_down_and_sets_the_automatic_processor(cx: &mut TestAppContext) {
    answer_sets("tensorrt-yes", opai::ExecutionProvider::Auto, cx);
}

#[gpui::test]
fn no_takes_the_question_down_and_sets_cuda(cx: &mut TestAppContext) {
    answer_sets("tensorrt-no", opai::ExecutionProvider::Cuda, cx);
}

#[gpui::test]
fn a_retry_that_succeeds_after_a_failure_asks_the_question(cx: &mut TestAppContext) {
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, downloading_cuda(), cx);
    fail(&shell, transfer(), cx);
    assert!(cx.debug_bounds("setup-overlay").is_some());
    assert!(!tensorrt_up(cx));

    ready(&shell, rtx(), cx);
    assert!(cx.debug_bounds("setup-overlay").is_none());
    assert!(tensorrt_up(cx));
    assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");
}

/// The shell in Kit's `Root`, set up on a machine without TensorRT, with its settings in `dir` (or this session's
/// only).
fn settings_shell(dir: Option<std::path::PathBuf>, cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, dir);
        crate::images::test_init(cx);
    });
    let (shell, cx) = super::test_root_shell(cx);
    ready(&shell, SupportedProviders::detect(false, false), cx);
    (shell, cx)
}

/// GPUI 0.3.14 lays out a deferred draw after a re-rendering parent has stopped forcing its cached children to
/// redraw, so a cached view inside the overlay would replay a range saved in an older frame: the wrong output, or
/// a panic in `Scene` (the crash this guards against). The dialog is drawn uncached there, so it is rebuilt every
/// time the modal layer is.
#[gpui::test]
fn the_dialog_is_rebuilt_every_time_the_modal_layer_is(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    press("navbar-settings", cx);
    let (navbar, modal_layer, dialog) = cx.update(|_, cx| {
        let shell = shell.read(cx);
        (shell.navbar.clone(), shell.modal_layer.clone(), shell.settings_dialog().unwrap().clone())
    });
    let frame = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        })
    };
    let renders =
        |cx: &mut VisualTestContext| cx.update(|_, cx| (modal_layer.read(cx).renders, dialog.read(cx).renders));
    frame(cx);
    let before = renders(cx);
    // Frames in which other views change, then one in which the modal layer alone redraws, the dialog unchanged.
    for _ in 0..3 {
        cx.update(|_, cx| navbar.update(cx, |_, cx| cx.notify()));
        frame(cx);
    }
    cx.update(|_, cx| modal_layer.update(cx, |_, cx| cx.notify()));
    frame(cx);
    frame(cx);

    let after = renders(cx);
    let (layer, dialog) = (after.0 - before.0, after.1 - before.1);
    assert!(layer > 0, "the modal layer never redrew");
    assert_eq!(
        dialog, layer,
        "the dialog replayed an older frame instead of being rebuilt with the modal layer"
    );
    assert!(settings_up(cx), "the dialog is not drawn");
}

fn settings_up(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("settings-overlay").is_some()
}

fn press(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// The open dialog's draft, edited with every preference General holds away from its default.
fn edit_general(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let dialog = cx.update(|_, cx| shell.read(cx).settings_dialog().expect("the dialog is open").clone());
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.edit(
                |draft| {
                    draft.language = crate::i18n::Language::from_tag("de");
                    draft.background = settings::Background::Dotted;
                    draft.analytics = false;
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_settings_button_opens_the_dialog_on_general(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    assert!(!settings_up(cx));

    press("navbar-settings", cx);

    assert!(settings_up(cx), "the button did not open the dialog");
    let card = cx.debug_bounds("settings-card").expect("the card is drawn");
    assert_eq!(card.size, size(super::settings::dialog::WIDTH, super::settings::dialog::HEIGHT));
    assert!(cx.debug_bounds("settings-page-title").is_some() && cx.debug_bounds("settings-page-description").is_some());
    assert!(cx.debug_bounds("settings-language-trigger").is_some(), "General is not the page showing");
    assert!(dialog_holds_focus(&shell, cx), "the dialog does not hold focus");
}

#[gpui::test]
fn a_backdrop_press_leaves_the_dialog_up_and_escape_and_the_close_control_discard_it(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);

    press("navbar-settings", cx);
    edit_general(&shell, cx);
    cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
    cx.run_until_parked();
    assert!(settings_up(cx), "a backdrop press closed the dialog");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!settings_up(cx), "Escape did not close the dialog");
    assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default(), "Escape kept the draft");
    assert!(!dialog_holds_focus(&shell, cx), "the closed dialog kept focus");

    press("navbar-settings", cx);
    edit_general(&shell, cx);
    press("settings-close", cx);
    assert!(!settings_up(cx), "the close control did not close the dialog");
    assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default(), "closing kept the draft");
}

#[gpui::test]
fn reopening_starts_on_general_with_a_fresh_draft(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    press("navbar-settings", cx);
    edit_general(&shell, cx);
    press("settings-cancel", cx);

    press("navbar-settings", cx);
    let dialog = cx.update(|_, cx| shell.read(cx).settings_dialog().unwrap().clone());
    assert_eq!(cx.update(|_, cx| dialog.read(cx).draft()), settings::Settings::default());
}

#[gpui::test]
fn cancel_after_changing_all_three_leaves_the_store_and_the_file_unchanged(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-cancel").unwrap();
    let (shell, cx) = settings_shell(Some(dir.path().to_path_buf()), cx);

    press("navbar-settings", cx);
    edit_general(&shell, cx);
    press("settings-cancel", cx);

    assert!(!settings_up(cx));
    assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default());
    assert!(!dir.path().join(settings::FILE).exists(), "Cancel wrote the settings file");
}

#[gpui::test]
fn save_writes_all_three_and_switches_the_interface_language(cx: &mut TestAppContext) {
    let _serial = settings::test_ordered_writes();
    // `apply` records rather than switches in a test: the locale is process-wide, and the tests beside this one draw
    // in it.
    let dir = rust_sak::fs::mk_temp_dir("gui-settings-save").unwrap();
    let (shell, cx) = settings_shell(Some(dir.path().to_path_buf()), cx);

    press("navbar-settings", cx);
    edit_general(&shell, cx);
    press("settings-save", cx);

    assert!(!settings_up(cx), "Save did not close the dialog");
    let saved = cx.update(|_, cx| settings::get(cx));
    assert_eq!(saved.language.map(crate::i18n::Language::tag), Some("de"));
    assert_eq!(saved.background, settings::Background::Dotted);
    assert!(!saved.analytics);
    assert_eq!(
        crate::i18n::test_applied(),
        crate::i18n::Language::from_tag("de").into_iter().collect::<Vec<_>>(),
        "the interface was not switched to German"
    );

    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(settings::FILE)).unwrap()).unwrap();
    assert_eq!(written["language"], "de");
    assert_eq!(written["background"], "dotted");
    assert_eq!(written["analytics"], false);
}

// ── Usage events ──

#[gpui::test]
fn the_application_becomes_ready_once_with_what_it_runs_with_and_the_windows_size(cx: &mut TestAppContext) {
    let recording = crate::test_log::Recording::start();
    let (shell, cx) = shell(cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));
    assert!(recording.recorded().sent("app_ready").is_empty(), "sent before setup was ready");

    ready(&shell, SupportedProviders::detect(false, false), cx);
    ready(&shell, SupportedProviders::detect(false, false), cx);

    let sent = recording.recorded().sent("app_ready");
    let [ready] = sent.as_slice() else { panic!("expected one app_ready: {sent:#?}") };
    let expected = settings::Settings::default();
    assert_eq!(ready.field("processor"), Some("auto"));
    assert_eq!(ready.field("background"), Some("dotted"));
    assert_eq!(ready.field("autopilot"), Some(expected.autopilot.to_string().as_str()));
    assert_eq!(ready.field("language"), Some(crate::i18n::Language::detected().tag()));
    assert_eq!((ready.field("window_width"), ready.field("window_height")), (Some("1280"), Some("720")));
}

#[gpui::test]
fn a_save_that_changes_nothing_sends_nothing(cx: &mut TestAppContext) {
    let (_, cx) = settings_shell(None, cx);
    let recording = crate::test_log::Recording::start();

    press("navbar-settings", cx);
    press("settings-save", cx);

    assert!(!settings_up(cx));
    assert!(recording.recorded().sent_names().is_empty(), "{:?}", recording.recorded().sent_names());
}

#[gpui::test]
fn a_save_that_turns_analytics_on_and_changes_the_language_names_only_the_language(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.analytics = false));
    let recording = crate::test_log::Recording::start();

    press("navbar-settings", cx);
    let dialog = cx.update(|_, cx| shell.read(cx).settings_dialog().expect("the dialog is open").clone());
    cx.update(|_, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.edit(
                |draft| {
                    draft.analytics = true;
                    draft.language = crate::i18n::Language::from_tag("de");
                },
                cx,
            )
        })
    });
    press("settings-save", cx);

    let sent = recording.recorded().sent("settings_saved");
    let [saved] = sent.as_slice() else { panic!("{sent:#?}") };
    assert_eq!(saved.field("changed"), Some("language"));
    assert!(cx.update(|_, cx| settings::get(cx).analytics));
}

#[gpui::test]
fn a_save_that_turns_analytics_off_sends_no_event_and_still_saves(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    let recording = crate::test_log::Recording::start();

    press("navbar-settings", cx);
    edit_general(&shell, cx);
    press("settings-save", cx);

    assert!(recording.recorded().sent_names().is_empty(), "{:?}", recording.recorded().sent_names());
    let saved = cx.update(|_, cx| settings::get(cx));
    assert!(!saved.analytics);
    assert_eq!(saved.background, settings::Background::Dotted);
}

#[gpui::test]
fn answering_the_tensorrt_question_sends_the_answer(cx: &mut TestAppContext) {
    let recording = crate::test_log::Recording::start();

    answer_sets("tensorrt-no", opai::ExecutionProvider::Cuda, cx);

    let sent = recording.recorded().sent("tensorrt_prompt_answered");
    let [answered] = sent.as_slice() else { panic!("{sent:#?}") };
    assert_eq!(answered.field("accepted"), Some("false"));
}

#[gpui::test]
fn save_keeps_a_preference_outside_the_surface_that_changed_while_it_was_open(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    press("navbar-settings", cx);
    edit_general(&shell, cx);

    // Autopilot, behind the dialog, changed by another writer.
    cx.update(|_, cx| settings::update(cx, |settings| settings.autopilot = false));
    press("settings-save", cx);

    assert!(!cx.update(|_, cx| settings::get(cx).autopilot), "the stale draft overwrote Autopilot");
}

#[gpui::test]
fn the_animating_particle_field_redraws_none_of_the_regions_around_it(cx: &mut TestAppContext) {
    let (_, cx) = super::test_frame(cx);
    // The field only asks for frames in an active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let shell = cx.update(|window, cx| {
        let root = gpui_kit::base::Root::read(window, cx).view().clone();
        root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"))
    });
    let renders = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let shell = shell.read(cx);
            [
                shell.background.read(cx).renders,
                shell.navbar.read(cx).renders,
                shell.drawer.read(cx).renders,
                shell.sidebar.read(cx).renders,
            ]
        })
    };
    let before = renders(cx);

    for _ in 0..3 {
        cx.update(|window, cx| {
            assert!(window.simulate_next_frame(cx) > 0, "the particle field asked for no frame");
            window.draw(cx).clear(cx);
        });
    }

    let after = renders(cx);
    assert_eq!(after[0], before[0] + 3, "the background did not redraw on every frame");
    assert_eq!(after[1..], before[1..], "a frame of the particle field redrew the navbar, drawer or sidebar");
}

/// The "Update Available" pulse redraws the button, which is its own view, and never the cached navbar around it.
#[gpui::test]
fn the_update_pulse_does_not_redraw_the_navbar(cx: &mut TestAppContext) {
    let (_, cx) = super::test_frame(cx);
    cx.update(|_, cx| crate::update::set(crate::update::UpdateCheck::Outdated, cx));
    cx.run_until_parked();
    let navbar = cx.update(|window, cx| {
        let root = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        shell.read(cx).navbar.clone()
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    let before = cx.update(|_, cx| navbar.read(cx).renders);

    for _ in 0..3 {
        cx.update(|window, cx| {
            assert!(window.simulate_next_frame(cx) > 0, "the pulse asked for no frame");
            window.draw(cx).clear(cx);
        });
    }

    assert_eq!(cx.update(|_, cx| navbar.read(cx).renders), before, "a frame of the pulse redrew the navbar");
    assert!(cx.debug_bounds("navbar-update").is_some(), "the cached navbar lost the button");
}

#[gpui::test]
fn the_animating_particle_field_does_not_redraw_the_dialog_over_it(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    ready(&shell, rtx(), cx);
    assert!(tensorrt_up(cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    // Past the dialog's own fade-in, which asks for frames of its own while it runs.
    cx.executor().advance_clock(Duration::from_secs(1));
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
    }
    let renders = |cx: &mut VisualTestContext| cx.update(|_, cx| shell.read(cx).modal_layer.read(cx).renders);
    let before = renders(cx);

    for _ in 0..3 {
        cx.update(|window, cx| {
            assert!(window.simulate_next_frame(cx) > 0, "the particle field asked for no frame");
            window.draw(cx).clear(cx);
        });
    }

    assert_eq!(renders(cx), before, "a frame of the particle field rebuilt the dialog");
    assert!(tensorrt_up(cx), "the cached dialog is no longer drawn");
}

#[gpui::test]
fn the_canvas_draws_the_particle_field_by_default_and_the_dots_when_chosen(cx: &mut TestAppContext) {
    let (_, cx) = settings_shell(None, cx);
    assert!(cx.debug_bounds("preview-particles").is_some(), "the default is not the particle field");
    assert!(cx.debug_bounds("preview-dotted").is_none());

    cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview-dotted").is_some(), "Dotted does not draw the dots");
    assert!(cx.debug_bounds("preview-particles").is_none());
}

#[gpui::test]
fn the_canvas_keeps_its_surface_until_save(cx: &mut TestAppContext) {
    let (_, cx) = settings_shell(None, cx);
    press("navbar-settings", cx);

    press("settings-background-dotted", cx);
    assert!(cx.debug_bounds("preview-particles").is_some(), "the canvas followed the draft");

    press("settings-save", cx);
    assert!(cx.debug_bounds("preview-dotted").is_some(), "the canvas did not follow Save");
}

#[gpui::test]
fn the_stored_background_is_chosen_when_the_dialog_opens(cx: &mut TestAppContext) {
    let (shell, cx) = settings_shell(None, cx);
    cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));

    press("navbar-settings", cx);
    let dialog = cx.update(|_, cx| shell.read(cx).settings_dialog().unwrap().clone());
    assert_eq!(cx.update(|_, cx| dialog.read(cx).draft().background), settings::Background::Dotted);
}

#[gpui::test]
fn escape_closes_the_language_menu_without_closing_the_dialog(cx: &mut TestAppContext) {
    let (_, cx) = settings_shell(None, cx);
    press("navbar-settings", cx);
    press("settings-language-trigger", cx);
    assert!(cx.debug_bounds("settings-language-menu").is_some(), "the menu did not open");
    for index in 0..14 {
        let item: &'static str = Box::leak(format!("settings-language-item-{index}").into_boxed_str());
        assert!(cx.debug_bounds(item).is_some(), "language {index} is not listed");
    }

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-language-menu").is_none(), "Escape left the menu open");
    assert!(settings_up(cx), "Escape on the menu closed the dialog");
}

#[gpui::test]
fn the_settings_dialog_never_opens_over_the_setup_dialog_or_the_tensorrt_question(cx: &mut TestAppContext) {
    let (shell, cx) = shell_in_root(cx);
    let open = |cx: &mut VisualTestContext| {
        let navbar = cx.update(|_, cx| shell.read(cx).navbar.clone());
        cx.update(|_, cx| navbar.update(cx, |_, cx| cx.emit(crate::navbar::OpenSettings)));
        cx.run_until_parked();
    };

    replay(&shell, Status::Running, downloading_cuda(), cx);
    open(cx);
    assert!(!settings_up(cx), "opened over the setup dialog");

    ready(&shell, rtx(), cx);
    open(cx);
    assert!(!settings_up(cx), "opened over the TensorRT question");

    cx.update(|_, cx| settings::answer_tensorrt(cx, true));
    cx.run_until_parked();
    assert!(!settings_up(cx), "a refused open came up later");
    open(cx);
    assert!(settings_up(cx), "Settings did not open once nothing else was up");
}

/// Presses the close button the application draws on GNOME's Wayland, and answers whether that closed the window.
fn close_button_closes(cx: &mut VisualTestContext) -> bool {
    let close = cx.debug_bounds("window-close").expect("the close button is drawn");
    cx.simulate_click(close.center(), Modifiers::default());
    cx.run_until_parked();
    cx.cx.windows().is_empty()
}

#[gpui::test]
fn the_window_can_be_closed_over_the_setup_dialog(cx: &mut TestAppContext) {
    cx.update(crate::window_controls::tests::simulate);
    let (shell, cx) = shell(cx);
    replay(&shell, Status::Running, vec![plan()], cx);
    assert!(cx.debug_bounds("setup-overlay").is_some());

    assert!(close_button_closes(cx), "the dialog took the press");
}

#[gpui::test]
fn the_window_can_be_closed_over_the_tensorrt_question(cx: &mut TestAppContext) {
    cx.update(crate::window_controls::tests::simulate);
    let (shell, cx) = shell(cx);
    ready(&shell, rtx(), cx);
    assert!(tensorrt_up(cx));

    assert!(close_button_closes(cx), "the question took the press");
}

/// A dialog with a way out covers the buttons as it does the rest of the navbar: a large card, such as Crop/Rotate's,
/// has its own close control where they are.
#[gpui::test]
fn a_dialog_that_can_be_dismissed_covers_the_window_controls(cx: &mut TestAppContext) {
    cx.update(crate::window_controls::tests::simulate);
    let (_, cx) = super::test_frame(cx);
    let about = cx.debug_bounds("navbar-about").expect("drawn").center();
    cx.simulate_click(about, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("about-overlay").is_some());

    assert!(!close_button_closes(cx), "the press went through the dialog's backdrop");
}
