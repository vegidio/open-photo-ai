//! The root view: the window's four regions, as `gui_tauri`'s `App.tsx` arranges them.
//!
//! The navbar over `main`, a row of the canvas region and the sidebar. The canvas region positions both the canvas,
//! inset 48px from its bottom, and the drawer drawn over that inset, so the canvas keeps its size whatever the drawer
//! does. All four regions are present whatever is loaded: what they contain changes, where each one sits does not.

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

/// The window's content.
pub struct Shell {
    navbar: Entity<Navbar>,
    sidebar: Entity<Sidebar>,
    /// The application's start-up, which this view starts and draws the setup dialog for.
    setup: Entity<Setup>,
    /// Held by the setup dialog while it is up, so no key reaches anything behind it.
    dialog_focus: FocusHandle,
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
            }
            cx.notify();
        });
        setup.update(cx, |setup, cx| setup.start(cx));

        Self {
            navbar: cx.new(|_| Navbar::default()),
            sidebar: cx.new(|cx| Sidebar::new(HAS_IMAGE, cx)),
            setup,
            dialog_focus: cx.focus_handle(),
            _setup: subscription,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let setup = self.setup.read(cx);
        // Last, so it is drawn over everything, the navbar included.
        let setup_dialog = setup.status().shows_dialog().then(|| dialog::overlay(setup, &self.dialog_focus, cx));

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
    use gpui_kit as gpui;
    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

    use super::Shell;
    use crate::drawer::DRAWER_BLEEDING;
    use crate::navbar;
    use crate::settings;
    use crate::setup::state::{RowState, Status};
    use crate::setup::{PlanRow, ProgressRow, Report};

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
}
