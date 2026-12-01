//! The root view: the window's four regions, as `gui_tauri`'s `App.tsx` arranges them.
//!
//! The navbar over `main`, a row of the canvas region and the sidebar. The canvas region positions both the canvas,
//! inset 48px from its bottom, and the drawer drawn over that inset, so the canvas keeps its size whatever the drawer
//! does. All four regions are present whatever is loaded: what they contain changes, where each one sits does not.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::drawer::Drawer;
use crate::navbar::Navbar;
use crate::preview::Preview;
use crate::setup::{Setup, dialog};
use crate::sidebar::Sidebar;

/// Whether an image is open: never, until opening images lands. Each region derives its unavailable controls from this
/// one value, which that change replaces with the real query.
const HAS_IMAGE: bool = false;

/// How long "Copied!" stays up: long enough to read, short enough not to sit over the row.
const COPIED_FOR: Duration = Duration::from_millis(1600);

/// The window's content.
pub struct Shell {
    navbar: Entity<Navbar>,
    sidebar: Entity<Sidebar>,
    /// The application's start-up, which this view starts and draws the setup dialog for.
    setup: Entity<Setup>,
    /// Held by the setup dialog while it is up, so no key reaches anything behind it.
    dialog_focus: FocusHandle,
    /// The timer that takes the failure dialog's "Copied!" down, while it is up. View state, not setup state: dropping
    /// it cancels the timer, which is what Try again does.
    copied: Option<Task<()>>,
    _setup: Subscription,
}

impl Shell {
    /// The shell, which starts the application: `Opai::initialize` begins as soon as the window exists, with no prompt.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let setup = cx.new(|_| Setup::default());
        let subscription = cx.observe_in(&setup, window, |this, setup, window, cx| {
            // The dialog is derived from the status; it has no "is open" flag of its own.
            if setup.read(cx).status().shows_dialog() {
                this.dialog_focus.focus(window, cx);
            } else if this.dialog_focus.is_focused(window) {
                // Gone with the dialog, as Radix gives focus back when its dialog closes: a handle that is no longer
                // drawn keeps every key, Tab included, from reaching the window.
                window.blur(cx);
            }
            cx.notify();
        });
        setup.update(cx, |setup, cx| setup.start(cx));

        Self {
            navbar: cx.new(|_| Navbar::default()),
            sidebar: cx.new(|cx| Sidebar::new(HAS_IMAGE, cx)),
            setup,
            dialog_focus: cx.focus_handle(),
            copied: None,
            _setup: subscription,
        }
    }

    /// Writes the whole failure message to the clipboard and holds "Copied!" up for [`COPIED_FOR`]. A second copy
    /// restarts the timer.
    fn copy(&mut self, message: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(message));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Try again: the bubble goes with the failure state, and the setup begins a new attempt.
    fn retry(&mut self, cx: &mut Context<Self>) {
        self.copied = None;
        self.setup.update(cx, |setup, cx| setup.start(cx));
        cx.notify();
    }

    /// What the failure state's reason line and Try again call back into.
    fn failure_actions(&self, cx: &mut Context<Self>) -> dialog::FailureActions {
        let shell = cx.entity().downgrade();
        let retry = shell.clone();
        dialog::FailureActions {
            copied: self.copied.is_some(),
            on_copy: Rc::new(move |message, _, cx| {
                let _ = shell.update(cx, |shell, cx| shell.copy(message, cx));
            }),
            on_retry: Rc::new(move |_, cx| {
                let _ = retry.update(cx, |shell, cx| shell.retry(cx));
            }),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = self.failure_actions(cx);
        let setup = self.setup.clone();
        // Last, so it is drawn over everything, the navbar included.
        let setup_dialog = setup
            .read(cx)
            .status()
            .shows_dialog()
            .then(|| cx.update_entity(&setup, |setup, cx| dialog::overlay(setup, &self.dialog_focus, actions, cx)));
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.navbar.clone())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    // The positioning context for both the inset canvas and the drawer over it.
                    .child(
                        div()
                            .debug_selector(|| "canvas-region".into())
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Preview::new(HAS_IMAGE))
                            .child(Drawer::new(HAS_IMAGE)),
                    )
                    .child(self.sidebar.clone()),
            )
            .children(setup_dialog)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit as gpui;
    use gpui_kit::{AppContext, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

    use super::{COPIED_FOR, Shell};
    use crate::drawer::DRAWER_BLEEDING;
    use crate::navbar;
    use crate::settings;
    use crate::setup::state::{RowState, Status};
    use crate::setup::{PlanRow, ProgressRow, Report, SetupError};

    /// The shell at the window's default size. Its own `start` fails at once in a test, which has no runtime.
    fn shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
        });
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
        });
        let shell = Rc::new(RefCell::new(None));
        let (_, cx) = cx.add_window_view({
            let shell = shell.clone();
            move |window, cx| {
                let view = cx.new(|cx| Shell::new(window, cx));
                *shell.borrow_mut() = Some(view.clone());
                gpui_kit::base::Root::new(view, window, cx)
            }
        });
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();
        let shell = shell.take().expect("the shell is built");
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

    fn plan() -> Report {
        Report::Plan(
            [
                ("ONNX Runtime", 184_000_000),
                ("NVIDIA CUDA", 612_000_000),
                ("NVIDIA cuDNN", 412_000_000),
                ("NVIDIA TensorRT", 1_000_000),
            ]
            .into_iter()
            .map(|(name, size)| PlanRow { name: name.into(), size })
            .collect(),
        )
    }

    fn progress(name: &str, state: RowState, fraction: f64) -> Report {
        Report::Progress(ProgressRow { name: name.into(), state, fraction })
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
    fn the_setup_dialog_is_up_only_while_running_or_failed(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);

        for (state, shown) in
            [(Status::Idle, false), (Status::Running, true), (Status::Failed, true), (Status::Ready, false)]
        {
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
        // The design's 40px and 54px rows, as the browser lays `ComponentRow` out: `py-2.5`, the 13px name on the
        // inherited 1.5 line (19.5px), the 14px slot while working, and the 1px `border-b`.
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
        let runtime = Report::Plan(vec![PlanRow { name: "ONNX Runtime".into(), size: 184_000_000 }]);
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
}
