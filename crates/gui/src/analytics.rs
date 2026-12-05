//! The analytics choice's effect on telemetry: started at launch, stopped by a Save that turns it off, and flushed when
//! the application quits.
//!
//! The choice is a preference like any other ([`Settings::analytics`]), read from memory: the settings are loaded
//! before telemetry is decided, so no separate file needs to mirror it.
//!
//! - **At launch** ([`begin`]), right after the settings: on starts `opai::telemetry`, so the initialization's own
//!   records are sent; off sends nothing for the whole session.
//! - **On a Save** ([`saved`]): off stops sending before anything about the Save is recorded, and the opt-out itself is
//!   never sent, as an event, a record or a span. On takes effect at the next launch, because telemetry starts once
//!   per process.
//! - **On quit** ([`install_quit`]): the run cache's last writes, the session's end, then the stop that sends what is
//!   held.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext, Global};
use opai::telemetry::{Sending, TelemetryError};

use crate::events;
use crate::settings::Settings;

/// Whether telemetry is not running because the user opted out: at launch, or since. Set by [`begin`] for a launch
/// that began off, and by [`saved`] when it stops telemetry.
static OPTED_OUT: AtomicBool = AtomicBool::new(false);

/// How long quitting waits for the run cache to finish writing the last results: a large result's encode and write.
const CACHE_SETTLE: Duration = Duration::from_secs(5);

// ── At launch ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// Starts telemetry if the stored choice is `enabled`, and records why not where it is off or cannot.
pub fn begin(enabled: bool) {
    begin_with(&OPTED_OUT, enabled, opai::telemetry::start);
}

/// [`begin`], against an opt-out flag and a start the test owns.
fn begin_with(opted_out: &AtomicBool, enabled: bool, start: impl FnOnce() -> Result<Sending, TelemetryError>) {
    if !enabled {
        opted_out.store(true, Ordering::SeqCst);
    }
    opai::telemetry::start_if(enabled, start);
}

// ── On a Save ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// A settings Save from `before` to `after`, where `apply` puts `after` in force and writes it.
///
/// - **Off:** telemetry is stopped first, off the main thread (it sends what it holds and can wait one export timeout),
///   and only then is `apply` run and the opt-out recorded, so neither reaches the collector. No `settings_saved` is
///   sent: whatever else the Save changed is part of an opt-out. Until the stop returns, the Save is **pending**
///   ([`settle_pending`]): quitting or opening Settings again applies it at once rather than lose it or draft over it.
/// - **Otherwise:** `settings_saved` names what changed, if anything did, then `apply` runs. Turning it on while
///   telemetry is not running records that it takes effect at the next launch.
///
/// Opens no span: a span would be one more thing about an opt-out that could leave the process.
pub fn saved(before: Settings, after: Settings, cx: &mut App, apply: impl FnOnce(&mut App) + 'static) {
    saved_with(&OPTED_OUT, before, after, cx, apply, opai::telemetry::stop);
}

/// What an opt-out Save runs once telemetry has stopped: the opt-out recorded and the settings put in force.
type ApplyOptOut = Box<dyn FnOnce(&mut App)>;

/// An opt-out Save waiting for telemetry to stop: what [`saved`] runs once it has.
#[derive(Default)]
struct PendingOptOut(Option<ApplyOptOut>);

impl Global for PendingOptOut {}

/// Applies an opt-out Save still waiting for telemetry to stop, if there is one; nothing otherwise.
///
/// Called where waiting would lose or contradict it: on quit, before the settings' last write, and when Settings
/// opens, before its draft is copied from the settings in force. Both follow a person's action, by which time the
/// stop has closed telemetry's gates (its first step) and only the sending of what was already held remains.
pub fn settle_pending(cx: &mut App) {
    let pending = cx.try_global::<PendingOptOut>().is_some().then(|| cx.global_mut::<PendingOptOut>().0.take());
    if let Some(Some(apply)) = pending {
        apply(cx);
    }
}

/// [`saved`], against an opt-out flag and a stop the test owns.
fn saved_with(
    opted_out: &'static AtomicBool,
    before: Settings,
    after: Settings,
    cx: &mut App,
    apply: impl FnOnce(&mut App) + 'static,
    stop: impl FnOnce() + Send + 'static,
) {
    if before.analytics && !after.analytics {
        cx.set_global(PendingOptOut(Some(Box::new(move |cx: &mut App| {
            opted_out.store(true, Ordering::SeqCst);
            apply(cx);
            tracing::info!("analytics was turned off; nothing more is sent this session");
        }))));
        let stopping = cx.background_spawn(async move { stop() });
        cx.spawn(async move |cx| {
            stopping.await;
            cx.update(settle_pending);
        })
        .detach();

        return;
    }

    let changed = events::changed_settings(&before, &after);
    if !changed.is_empty() {
        events::settings_saved(&changed);
    }
    apply(cx);

    if !before.analytics && after.analytics && opted_out.load(Ordering::SeqCst) {
        tracing::info!("analytics was turned on; it takes effect at the next launch");
    }
}

// ── On quit ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Registers what quitting does with telemetry: wait for the run cache's last writes, record the session's end, which
/// lasted since `began`, then stop telemetry, sending what it holds.
///
/// Registered before the runtime's own quit handler, which shuts the tokio runtime down: GPUI runs quit handlers in the
/// order they were registered, and the cache writes run on that runtime.
pub fn install_quit(began: Instant, cx: &mut App) {
    install_quit_with(began, cx, |_| opai::settle_cache_writes(CACHE_SETTLE), opai::telemetry::stop);
}

/// [`install_quit`], with the settle and the stop passed in so a test can watch them.
fn install_quit_with(
    began: Instant,
    cx: &mut App,
    settle: impl FnOnce(&mut App) -> bool + 'static,
    stop: impl FnOnce() + 'static,
) {
    let mut once = Some((settle, stop));
    cx.on_app_quit(move |cx| {
        if let Some((settle, stop)) = once.take() {
            // Before telemetry stops, so a write that had to be abandoned is still sent.
            if !settle(cx) {
                tracing::warn!(target: "gui", "the last results were still being cached and were abandoned");
            }
            closing(began.elapsed(), stop);
        }
        async {}
    })
    .detach();
}

/// Records the session's end, then stops telemetry through `stop`.
///
/// In that order, so the record reaches the collector in the flush the stop makes: a session that ended is then told
/// apart from one that stopped sending because it crashed. The target and the message are fixed: the session-length
/// dashboard panel reads them.
fn closing(uptime: Duration, stop: impl FnOnce()) {
    tracing::info!(target: "gui", ?uptime, "Open Photo AI is closing");

    stop();
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::Mutex;

    use gpui_kit::TestAppContext;
    use tracing::Level;

    use super::*;
    use crate::test_log::{Recording, recorded};

    /// A fresh opt-out flag that outlives the test, as [`saved_with`] needs one.
    fn flag(value: bool) -> &'static AtomicBool {
        Box::leak(Box::new(AtomicBool::new(value)))
    }

    // ── At launch ──

    #[test]
    fn a_launch_with_the_choice_off_never_starts_telemetry() {
        let opted_out = AtomicBool::new(false);

        let (seen, ()) = recorded(|| begin_with(&opted_out, false, || panic!("telemetry was started")));

        assert!(opted_out.load(Ordering::SeqCst));
        let [reason] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(reason.level, Level::DEBUG);
    }

    #[test]
    fn a_launch_with_the_choice_on_starts_telemetry_once() {
        let opted_out = AtomicBool::new(false);
        let mut starts = 0;

        begin_with(&opted_out, true, || {
            starts += 1;
            Ok(Sending::Yes)
        });

        assert_eq!(starts, 1);
        assert!(!opted_out.load(Ordering::SeqCst));
    }

    #[test]
    fn a_build_without_a_collector_or_a_refused_one_runs_on_and_says_so() {
        let (seen, ()) = recorded(|| begin_with(&AtomicBool::new(false), true, || Ok(Sending::NoCollector)));
        let [reason] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(reason.level, Level::DEBUG);

        let (seen, ()) = recorded(|| begin_with(&AtomicBool::new(false), true, || Err(TelemetryError::AlreadyStarted)));
        let [reason] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(reason.level, Level::WARN);
    }

    // ── On a Save ──

    fn with(analytics: bool, edit: impl FnOnce(&mut Settings)) -> Settings {
        let mut settings = Settings { analytics, ..Settings::default() };
        edit(&mut settings);
        settings
    }

    #[gpui_kit::test]
    fn turning_it_off_stops_telemetry_before_anything_is_written_or_recorded(cx: &mut TestAppContext) {
        let recording = Recording::start();
        let opted_out = flag(false);
        let order = Rc::new(RefCell::new(Vec::new()));
        let seen_at_stop = std::sync::Arc::new(Mutex::new(None));

        let (before, after) = (with(true, |_| {}), with(false, |settings| settings.autopilot = false));
        cx.update(|cx| {
            let recorder = recording.recorder.clone();
            let seen = seen_at_stop.clone();
            let applied = order.clone();
            saved_with(
                opted_out,
                before,
                after,
                cx,
                move |_| applied.borrow_mut().push("apply"),
                move || {
                    let recorded = recorder.recorded();
                    *seen.lock().unwrap() = Some((recorded.events.len(), recorded.spans.len()));
                },
            );
        });
        assert!(order.borrow().is_empty(), "the settings were applied before telemetry stopped");
        cx.run_until_parked();

        assert_eq!(*seen_at_stop.lock().unwrap(), Some((0, 0)), "something was recorded while telemetry still ran");
        assert_eq!(*order.borrow(), ["apply"]);
        assert!(opted_out.load(Ordering::SeqCst));

        let seen = recording.recorded();
        let [record] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(record.level, Level::INFO);
        assert!(seen.under(events::TARGET).is_empty(), "the opt-out sent an event");
        assert!(seen.spans.is_empty(), "the opt-out opened a span: {:#?}", seen.spans);
    }

    #[gpui_kit::test]
    fn turning_it_on_never_stops_telemetry_and_says_when_it_takes_effect(cx: &mut TestAppContext) {
        let recording = Recording::start();
        let applied = Rc::new(Cell::new(false));

        cx.update(|cx| {
            let applied = applied.clone();
            saved_with(
                flag(true),
                with(false, |_| {}),
                with(true, |_| {}),
                cx,
                move |_| applied.set(true),
                || panic!("telemetry was stopped"),
            );
        });
        cx.run_until_parked();

        assert!(applied.get());
        let seen = recording.recorded();
        let [record] = seen.events.as_slice() else { panic!("{:#?}", seen.events) };
        assert_eq!(record.level, Level::INFO);
        assert!(record.field("message").is_some_and(|message| message.contains("next launch")));
        assert!(seen.spans.is_empty());
    }

    #[gpui_kit::test]
    fn a_save_that_leaves_the_choice_alone_records_nothing_about_it(cx: &mut TestAppContext) {
        let recording = Recording::start();

        // On while sending, and off after a launch that began off: nothing changes about telemetry either way.
        for (analytics, opted_out) in [(true, false), (false, true)] {
            cx.update(|cx| {
                saved_with(
                    flag(opted_out),
                    with(analytics, |_| {}),
                    with(analytics, |_| {}),
                    cx,
                    |_| {},
                    || panic!("telemetry was stopped"),
                );
            });
        }
        cx.run_until_parked();

        let seen = recording.recorded();
        assert!(seen.events.is_empty(), "{:#?}", seen.events);
        assert!(seen.spans.is_empty(), "{:#?}", seen.spans);
    }

    #[gpui_kit::test]
    fn an_opt_out_still_waiting_for_the_stop_is_applied_when_settled(cx: &mut TestAppContext) {
        let opted_out = flag(false);
        let applied = Rc::new(Cell::new(0));
        let (release, released) = std::sync::mpsc::channel::<()>();

        cx.update(|cx| {
            let applied = applied.clone();
            saved_with(
                opted_out,
                with(true, |_| {}),
                with(false, |_| {}),
                cx,
                move |_| applied.set(applied.get() + 1),
                move || {
                    let _ = released.recv();
                },
            );
            // Quit, or Settings opened again, before the stop returned.
            settle_pending(cx);
        });
        assert_eq!(applied.get(), 1, "the pending Save was not applied when settled");
        assert!(opted_out.load(Ordering::SeqCst));

        release.send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(applied.get(), 1, "the Save was applied twice");
    }

    // ── On quit ──

    #[test]
    fn the_sessions_end_is_recorded_before_telemetry_stops() {
        let recording = Recording::start();
        let mut seen_at_stop = None;

        closing(Duration::from_secs(90), || seen_at_stop = Some(recording.recorded().events));

        let events = seen_at_stop.expect("telemetry was stopped");
        let [record] = events.as_slice() else {
            panic!("expected the closing record before the stop: {events:#?}")
        };
        assert_eq!(record.level, Level::INFO);
        assert_eq!(record.target, "gui");
        assert_eq!(record.field("message"), Some("Open Photo AI is closing"));
        assert_eq!(record.field("uptime"), Some("90s"));
        assert_eq!(recording.recorded().events.len(), 1, "something was recorded after the stop");
    }

    #[gpui_kit::test]
    fn quitting_settles_the_cache_before_the_runtime_shuts_down_and_warns_when_it_abandons_it(cx: &mut TestAppContext) {
        let recording = Recording::start();
        let order = Rc::new(RefCell::new(Vec::new()));

        cx.update(|cx| {
            let (settled, stopped) = (order.clone(), order.clone());
            // As `lib.rs` registers them: this handler, then the runtime's.
            install_quit_with(
                Instant::now(),
                cx,
                move |cx| {
                    let running = crate::runtime::handle(cx).is_ok();
                    settled.borrow_mut().push(if running { "settle, runtime up" } else { "settle, runtime down" });
                    false
                },
                move || stopped.borrow_mut().push("stop"),
            );
            crate::runtime::Runtime::build().install(cx);
        });
        cx.quit();

        assert_eq!(*order.borrow(), ["settle, runtime up", "stop"]);
        let seen = recording.recorded();
        let messages: Vec<_> = seen
            .under("gui")
            .iter()
            .map(|event| (event.level, event.field("message").map(str::to_owned)))
            .collect();
        assert_eq!(
            messages,
            [
                (Level::WARN, Some("the last results were still being cached and were abandoned".to_string())),
                (Level::INFO, Some("Open Photo AI is closing".to_string())),
            ]
        );
    }

    /// `run` registers this handler ahead of the runtime's, which is what the test above relies on.
    #[test]
    fn run_registers_the_quit_handler_before_the_runtimes() {
        let lib = include_str!("lib.rs");
        let quit = lib.find("analytics::install_quit(").expect("run installs the quit handler");
        let runtime = lib.find("runtime.install(cx)").expect("run installs the runtime");
        assert!(quit < runtime, "the quit handler is registered after the runtime's");

        let begin = lib.find("analytics::begin(").expect("run starts telemetry");
        let settings = lib.find("settings::init(cx)").expect("run loads the settings");
        assert!(settings < begin, "telemetry is decided before the settings are loaded");
    }
}
