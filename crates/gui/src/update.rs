//! Whether a newer release of the application is published, which the navbar answers with an "Update Available"
//! button. `gui_tauri`'s `src/update.rs` (the check) and the button in `features/navbar/Navbar.tsx`.
//!
//! Here rather than in `opai`: only this front end asks. `cli` never checks, and neither did the Go/Wails reference's.
//!
//! **Once per launch.** [`start`] is called from the launch path, not when the navbar mounts, so "once" holds by
//! construction rather than by the navbar never being rebuilt, and a test can set the answer without a request of
//! GitHub's sixty an hour for an unauthenticated caller. The request runs on the tokio runtime and nothing waits for it:
//! the button appears whenever, or if ever, the answer arrives. It is not retried.
//!
//! **The button is drawn by the shell, over the navbar.** Its pulse is a repeating animation, which redraws the view
//! that drew it every frame, and GPUI redraws every view above a redrawn one too. Inside
//! [`Navbar`](crate::navbar::Navbar), even as a view of its own, it would redraw the navbar every frame, which the
//! navbar's place as a cached view in the shell exists to prevent. So [`UpdateButton`] is the shell's child, laid over
//! the navbar's right end, and the navbar keeps an empty slot as wide as the button in the row where the reference draws
//! it. The button reports its width to [`width`], which the navbar reads, so the navbar is redrawn only when the width
//! changes: when the button first lays out, and when the language changes.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use gpui_kit::base::animation::cubic_bezier;
use gpui_kit::*;
use rust_i18n::t;

use crate::links::{self, Link, OWNER, REPO};
use crate::runtime;
use crate::ui::{Button, ButtonSize, ButtonVariant};

/// What the launch's check has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateCheck {
    /// Not answered yet, or never asked.
    #[default]
    Unknown,
    /// A newer release is published: the navbar offers it.
    Outdated,
    /// No newer release is known: the running build is the latest, or the check could not answer.
    Current,
}

/// The application's [`UpdateCheck`], as a global handle, and whether the launch has asked yet.
struct Checked {
    state: Entity<UpdateCheck>,
    /// The button's width as last laid out, which the navbar keeps its slot at.
    width: Entity<Pixels>,
    asked: bool,
}

impl Global for Checked {}

/// The application's [`UpdateCheck`], created [`Unknown`](UpdateCheck::Unknown) on first use.
pub fn check(cx: &mut App) -> Entity<UpdateCheck> {
    if let Some(checked) = cx.try_global::<Checked>() {
        return checked.state.clone();
    }
    let state = cx.new(|_| UpdateCheck::Unknown);
    let width = cx.new(|_| px(0.0));
    cx.set_global(Checked { state: state.clone(), width, asked: false });
    state
}

/// The width of [`UpdateButton`] as last laid out: what the navbar's slot for it is as wide as. Zero before it has been.
pub fn width(cx: &mut App) -> Entity<Pixels> {
    check(cx);
    cx.global::<Checked>().width.clone()
}

/// Sets the answer, notifying its observers only when it changes.
pub fn set(answer: UpdateCheck, cx: &mut App) {
    check(cx).update(cx, |state, cx| {
        if *state != answer {
            *state = answer;
            cx.notify();
        }
    });
}

/// Asks GitHub, once per launch, whether a newer release than the running build is published.
///
/// The request runs on the tokio runtime; a GPUI task awaits it and sets [`UpdateCheck`]. With no runtime there is
/// nothing to ask on: that is [`Current`](UpdateCheck::Current), logged as a failed check is.
pub fn start(cx: &mut App) {
    start_with(
        |cx| ask_on(runtime::handle(cx), rust_sak::github::is_outdated_release(OWNER, REPO, opai::version())),
        cx,
    );
}

/// Runs `check` on the tokio runtime `handle` is, answering what [`answered`] makes of its result. With no runtime, or
/// a check that panicked or was cancelled, the answer is no newer release known, and the reason is logged.
fn ask_on<E>(
    handle: Result<tokio::runtime::Handle, SharedString>,
    check: impl Future<Output = Result<bool, E>> + Send + 'static,
) -> Pin<Box<dyn Future<Output = bool>>>
where
    E: std::fmt::Display + Send + 'static,
{
    match handle {
        Ok(handle) => {
            let join = handle.spawn(check);
            Box::pin(async move {
                match join.await {
                    Ok(result) => answered(result),
                    Err(error) => answered(Err(format!("the check did not finish: {error}"))),
                }
            })
        }
        Err(reason) => {
            let outdated = answered(Err(reason));
            Box::pin(async move { outdated })
        }
    }
}

/// [`start`], with what asks passed in so a test can count the asking. Answers whether it asked: only the first call
/// of the application's life does.
fn start_with<F>(ask: impl FnOnce(&mut App) -> F, cx: &mut App) -> bool
where
    F: Future<Output = bool> + 'static,
{
    check(cx);
    let checked = cx.global_mut::<Checked>();
    if checked.asked {
        return false;
    }
    checked.asked = true;

    let answer = ask(cx);
    cx.spawn(async move |cx| {
        let outdated = answer.await;
        cx.update(|cx| set(if outdated { UpdateCheck::Outdated } else { UpdateCheck::Current }, cx));
    })
    .detach();
    true
}

/// The check's result as the window reads it: never an error. A check that cannot answer - no network, a rate limit,
/// a tag that is not a version - is `false`, "no newer release known", and the reason goes to the log rather than to
/// the window, which has nothing to draw for it.
fn answered(result: Result<bool, impl std::fmt::Display>) -> bool {
    result.unwrap_or_else(|error| {
        tracing::warn!("could not check for a newer release of {OWNER}/{REPO}: {error}");

        false
    })
}

/// One pulse: Tailwind's `animate-pulse`, `2s cubic-bezier(0.4, 0, 0.6, 1) infinite`.
const PULSE: Duration = Duration::from_secs(2);

/// The opacity `progress` (0 to 1) through one pulse draws at: Tailwind's `pulse` keyframes, `50% { opacity: .5 }`,
/// with the easing applied to each half as CSS applies a timing function between keyframes.
fn pulse_opacity(progress: f32, ease: &impl Fn(f32) -> f32) -> f32 {
    if progress < 0.5 {
        1.0 - 0.5 * ease(progress * 2.0)
    } else {
        0.5 + 0.5 * ease((progress - 0.5) * 2.0)
    }
}

/// The navbar's "Update Available" button: `<Button size="sm" className="ml-1 animate-pulse">`, the default variant.
/// Pressing it opens the project's releases page and leaves it up, as the reference's does. The `ml-1` is the navbar's
/// slot's: the shell sets this button over that slot.
pub struct UpdateButton {
    width: Entity<Pixels>,
}

impl UpdateButton {
    pub fn new(cx: &mut App) -> Self {
        Self { width: width(cx) }
    }
}

impl Render for UpdateButton {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ease = cubic_bezier(0.4, 0.0, 0.6, 1.0);
        let width = self.width.clone();

        div()
            .debug_selector(|| "navbar-update".into())
            .relative()
            .child(
                Button::new("navbar-update")
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Sm)
                    .label(t!("navbar.updateAvailable").to_string())
                    .on_click(|_, _, cx| {
                        // Whether people act on the notice.
                        crate::events::update_opened();
                        links::open(Link::Releases, cx);
                    }),
            )
            // Reports the width, which follows the language, for the navbar's slot. Only a change notifies.
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if *width.read(cx) != bounds.size.width {
                            width.update(cx, |width, cx| {
                                *width = bounds.size.width;
                                cx.notify();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .with_animation("navbar-update-pulse", Animation::new(PULSE).repeat(), move |this, delta| {
                this.opacity(pulse_opacity(delta, &ease))
            })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::App;
    use gpui_kit::TestAppContext;

    use super::{UpdateCheck, answered, ask_on, check, cubic_bezier, pulse_opacity, start, start_with};
    use crate::test_log::warnings_from;

    #[test]
    fn an_answer_passes_through_as_it_is() {
        assert!(answered(Ok::<_, String>(true)));
        assert!(!answered(Ok::<_, String>(false)));
    }

    #[test]
    fn a_failed_check_is_no_newer_release_known_and_is_logged() {
        let (outdated, logged) = warnings_from(|| answered(Err("GitHub API request failed: 403 rate limit exceeded")));

        assert!(!outdated);
        let [line] = logged.as_slice() else { panic!("expected one warning: {logged:?}") };
        assert!(line.contains("vegidio/open-photo-ai"), "the warning did not name the repository: {line}");
        assert!(line.contains("403 rate limit exceeded"), "the warning did not say why the check failed: {line}");
    }

    #[test]
    fn being_current_is_not_logged() {
        let (_, logged) = warnings_from(|| answered(Ok::<_, String>(false)));

        assert_eq!(logged, Vec::<String>::new());
    }

    #[gpui::test]
    fn the_launch_asks_at_most_once(cx: &mut TestAppContext) {
        let asked = Rc::new(Cell::new(0));
        let ask = |asked: Rc<Cell<usize>>| {
            move |_: &mut App| {
                asked.set(asked.get() + 1);
                async { true }
            }
        };

        assert!(cx.update(|cx| start_with(ask(asked.clone()), cx)));
        assert!(!cx.update(|cx| start_with(ask(asked.clone()), cx)), "a second start asked again");
        cx.run_until_parked();

        assert_eq!(asked.get(), 1);
        assert_eq!(cx.update(|cx| *check(cx).read(cx)), UpdateCheck::Outdated);
    }

    #[gpui::test]
    fn an_answer_of_no_is_current(cx: &mut TestAppContext) {
        cx.update(|cx| start_with(|_| async { false }, cx));
        cx.run_until_parked();

        assert_eq!(cx.update(|cx| *check(cx).read(cx)), UpdateCheck::Current);
    }

    #[gpui::test]
    fn with_no_runtime_the_check_is_current_and_logged(cx: &mut TestAppContext) {
        let ((), logged) = warnings_from(|| {
            cx.update(start);
            cx.run_until_parked();
        });

        assert_eq!(cx.update(|cx| *check(cx).read(cx)), UpdateCheck::Current);
        assert!(
            logged.iter().any(|line| line.contains("vegidio/open-photo-ai") && line.contains("runtime")),
            "the missing runtime was not logged: {logged:?}"
        );
    }

    /// The path a launch with a runtime takes, short of the request to GitHub: the check runs on tokio and its result,
    /// or its failure to finish, comes back as the answer.
    #[test]
    fn a_check_on_the_runtime_answers_through_answered() {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
        let ask =
            |result: Result<bool, String>| runtime.block_on(ask_on(Ok(runtime.handle().clone()), async { result }));

        assert!(ask(Ok(true)));
        assert!(!ask(Ok(false)));

        let (outdated, logged) = warnings_from(|| ask(Err("403 rate limit exceeded".to_string())));
        assert!(!outdated);
        let [line] = logged.as_slice() else { panic!("expected one warning: {logged:?}") };
        assert!(line.contains("vegidio/open-photo-ai") && line.contains("403 rate limit exceeded"), "{line}");
    }

    #[test]
    fn a_check_that_never_finished_is_no_newer_release_known_and_is_logged() {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
        let panics = async { panic!("the request panicked") };

        let (outdated, logged) =
            warnings_from(|| runtime.block_on(ask_on::<String>(Ok(runtime.handle().clone()), panics)));

        assert!(!outdated);
        let [line] = logged.as_slice() else { panic!("expected one warning: {logged:?}") };
        assert!(line.contains("did not finish"), "the warning did not say the check never finished: {line}");
    }

    #[test]
    fn the_pulse_follows_tailwinds_keyframes() {
        let ease = cubic_bezier(0.4, 0.0, 0.6, 1.0);
        let at = |progress: f32| pulse_opacity(progress, &ease);

        assert!((at(0.0) - 1.0).abs() < 1e-4);
        assert!((at(0.5) - 0.5).abs() < 1e-4);
        assert!((at(1.0) - 1.0).abs() < 1e-4);
        // The curve is symmetric, so each half passes its midpoint at the midpoint of its opacities.
        assert!((at(0.25) - 0.75).abs() < 1e-3);
        assert!((at(0.75) - 0.75).abs() < 1e-3);
    }
}
