//! Where the window opens, and what is recorded of where it was.
//!
//! The record is written once per quit, by the settings' quit hook (see [`settings::note_window`]); what to open at is
//! [`opening_bounds`], a pure function.
//!
//! **Wayland** lets no client read or set its window's global position: GPUI reports an origin of (0, 0) there and
//! ignores the one given. Size and maximised state still come back; the position is the compositor's.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::settings;

/// How much of the window, in each direction, must still be on a display for a recorded position to be used: the
/// navbar's height, so the window can always be grabbed and moved.
const VISIBLE: Pixels = px(48.0);

/// The window's normal position and size, in logical pixels rounded to whole ones, and whether it was maximised. A
/// maximised or fullscreen window is recorded at the bounds it returns to, never as fullscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl WindowPlacement {
    /// What is recorded of a window in `bounds`: its normal bounds, and whether it is maximised. Fullscreen is recorded
    /// at the bounds it had before, not maximised.
    pub fn of(bounds: WindowBounds) -> Self {
        let (normal, maximized) = match bounds {
            WindowBounds::Windowed(normal) => (normal, false),
            WindowBounds::Maximized(restore) => (restore, true),
            WindowBounds::Fullscreen(restore) => (restore, false),
        };
        let whole = |pixels: Pixels| f32::from(pixels).round() as i32;
        Self {
            x: whole(normal.origin.x),
            y: whole(normal.origin.y),
            width: whole(normal.size.width),
            height: whole(normal.size.height),
            maximized,
        }
    }

    /// The normal bounds, at least `min` in each direction.
    fn bounds(self, min: Size<Pixels>) -> Bounds<Pixels> {
        let at_least = |recorded: i32, min: Pixels| px(recorded as f32).max(min);
        Bounds::new(
            point(px(self.x as f32), px(self.y as f32)),
            size(at_least(self.width, min.width), at_least(self.height, min.height)),
        )
    }
}

/// The bounds to open the window at, or `None` to open it centred at `min` on the main display, as it always did.
///
/// `None` when `remember` is off, when nothing was recorded, or when the recorded bounds overlap none of `displays` by
/// at least [`VISIBLE`] in each direction (the display it was on is gone, or moved). Otherwise the recorded bounds,
/// raised to `min`, windowed or maximised as the window quit.
pub fn opening_bounds(
    remember: bool,
    saved: Option<WindowPlacement>,
    displays: &[Bounds<Pixels>],
    min: Size<Pixels>,
) -> Option<WindowBounds> {
    let saved = saved.filter(|_| remember)?;
    let bounds = saved.bounds(min);
    let reachable = displays.iter().any(|display| {
        let visible = bounds.intersect(display).size;
        visible.width >= VISIBLE && visible.height >= VISIBLE
    });
    if !reachable {
        return None;
    }
    Some(if saved.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) })
}

/// What is recorded of a window in `bounds` that the platform says is (`maximized`) or is not maximised, given
/// `normal`, its last placement while it was neither maximised nor fullscreen.
///
/// macOS never reports [`WindowBounds::Maximized`]: a zoomed window reads as `Windowed` at the zoomed bounds, and only
/// `Window::is_maximized` (the window filling its screen's usable area) tells it apart. Such a window is recorded as
/// maximised at `normal`, the size un-zooming returns to, or at its current bounds when there is none. Windows reports
/// `Maximized` itself, which [`WindowPlacement::of`] reads.
pub fn noted(bounds: WindowBounds, maximized: bool, normal: Option<WindowPlacement>) -> WindowPlacement {
    let placement = WindowPlacement::of(bounds);
    match bounds {
        WindowBounds::Windowed(_) if maximized => WindowPlacement { maximized: true, ..normal.unwrap_or(placement) },
        _ => placement,
    }
}

/// How long the bounds must stay put before a non-maximised placement becomes the one un-maximising returns to.
///
/// macOS animates a zoom, reporting every frame of it as a non-maximised window growing towards the screen (about 35
/// frames over a quarter of a second), and only the last frame as maximised. Taking each frame as the normal placement
/// would record a zoomed window as maximised at its next-to-last frame. The animation never settles before it ends
/// maximised; a drag or a resize settles as soon as the user lets go.
const SETTLE: Duration = Duration::from_millis(500);

/// What [`track`] knows of the window between bounds changes.
#[derive(Debug, Default)]
pub struct Tracker {
    /// The last placement that settled while the window was neither maximised nor fullscreen.
    normal: Option<WindowPlacement>,
    /// The latest such placement, waiting to settle, and its turn.
    pending: Option<(u64, WindowPlacement)>,
    turn: u64,
}

impl Tracker {
    /// A tracker that takes `normal` as the placement un-maximising returns to until one settles.
    pub fn new(normal: Option<WindowPlacement>) -> Self {
        Self { normal: normal.map(|normal| WindowPlacement { maximized: false, ..normal }), ..Self::default() }
    }

    /// The window is now in `bounds`, and the platform says it is (`maximized`) or is not maximised. Returns what to
    /// note, and the turn to pass to [`Self::settled`] once [`SETTLE`] has passed, when this placement may become the
    /// normal one.
    pub fn changed(&mut self, bounds: WindowBounds, maximized: bool) -> (WindowPlacement, Option<u64>) {
        let placement = noted(bounds, maximized, self.normal);
        self.turn += 1;
        if matches!(bounds, WindowBounds::Windowed(_)) && !placement.maximized {
            self.pending = Some((self.turn, placement));
            (placement, Some(self.turn))
        } else {
            // Maximised or fullscreen before the last move settled: that move was the way there, not a placement.
            self.pending = None;
            (placement, None)
        }
    }

    /// [`SETTLE`] has passed since the change of `turn`: its placement is the normal one, unless the window has
    /// changed since.
    pub fn settled(&mut self, turn: u64) {
        if let Some((pending, placement)) = self.pending
            && pending == turn
        {
            self.normal = Some(placement);
            self.pending = None;
        }
    }
}

/// Notes the window's placement now and whenever its bounds change, for the settings to record on quit. Held by the
/// view drawn in it, so it ends with the window.
pub fn track<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Subscription {
    // A window reopened maximised was zoomed from the recorded bounds, so those are what un-maximising returns to.
    let tracker = Rc::new(RefCell::new(Tracker::new(settings::window(cx))));

    // Now too: a window never moved is still recorded where it opened. Nothing animates it there, so it is settled.
    let (placement, turn) = tracker.borrow_mut().changed(window.window_bounds(), window.is_maximized());
    if let Some(turn) = turn {
        tracker.borrow_mut().settled(turn);
    }
    settings::note_window(cx, placement);

    // One wait at a time: each change replaces the last, and dropping a task cancels it.
    let settling: Cell<Option<Task<()>>> = Cell::new(None);
    cx.observe_window_bounds(window, move |_, window, cx| {
        let (placement, turn) = tracker.borrow_mut().changed(window.window_bounds(), window.is_maximized());
        settings::note_window(cx, placement);
        settling.set(turn.map(|turn| {
            let tracker = Rc::downgrade(&tracker);
            let timer = cx.background_executor().timer(SETTLE);
            cx.spawn(async move |_, _| {
                timer.await;
                if let Some(tracker) = tracker.upgrade() {
                    tracker.borrow_mut().settled(turn);
                }
            })
        }));
    })
}

/// The longest a window opened hidden waits to be shown: if it never reports itself maximised, it is shown anyway.
const SHOW_AFTER: Duration = Duration::from_secs(1);

/// Shows a window opened hidden once it is maximised. On macOS GPUI opens a maximised window at its restore bounds and
/// zooms it a tick later, animated, so the window is shown when the zoom has finished rather than when it starts, or
/// after [`SHOW_AFTER`] if it never reports itself maximised.
pub fn show_once_maximized<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    let shown = Rc::new(Cell::new(false));
    let show = {
        let shown = shown.clone();
        move |window: &mut Window| {
            if !shown.replace(true) {
                window.activate_window();
            }
        }
    };

    let subscription = Rc::new(RefCell::new(None));
    *subscription.borrow_mut() = Some(cx.observe_window_bounds(window, {
        let subscription = subscription.clone();
        let show = show.clone();
        move |_, window, _| {
            if window.is_maximized() {
                show(window);
                subscription.borrow_mut().take();
            }
        }
    }));

    let timer = cx.background_executor().timer(SHOW_AFTER);
    cx.spawn_in(window, async move |_, cx| {
        timer.await;
        let _ = cx.update(|window, _| show(window));
        subscription.borrow_mut().take();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    // Not `super::*`: Kit's glob brings its `test` attribute, which `#[test]` would then name.
    use gpui_kit::{Bounds, Pixels, Size, WindowBounds, point, px, size};

    use super::{Tracker, WindowPlacement, noted, opening_bounds};

    const MIN: Size<Pixels> = size(px(1280.0), px(720.0));

    fn display(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    /// A 2560x1440 main display, and a 1920x1080 one to its right.
    fn displays() -> [Bounds<Pixels>; 2] {
        [display(0.0, 0.0, 2560.0, 1440.0), display(2560.0, 0.0, 1920.0, 1080.0)]
    }

    fn placed(x: i32, y: i32, width: i32, height: i32, maximized: bool) -> Option<WindowPlacement> {
        Some(WindowPlacement { x, y, width, height, maximized })
    }

    #[test]
    fn off_opens_centred_whatever_was_recorded() {
        assert_eq!(opening_bounds(false, placed(100, 100, 1600, 900, false), &displays(), MIN), None);
    }

    #[test]
    fn no_record_opens_centred() {
        assert_eq!(opening_bounds(true, None, &displays(), MIN), None);
    }

    #[test]
    fn a_record_on_a_display_opens_windowed_there() {
        assert_eq!(
            opening_bounds(true, placed(100, 80, 1600, 900, false), &displays(), MIN),
            Some(WindowBounds::Windowed(display(100.0, 80.0, 1600.0, 900.0)))
        );
    }

    #[test]
    fn a_maximised_record_opens_maximised_returning_to_its_bounds() {
        assert_eq!(
            opening_bounds(true, placed(100, 80, 1600, 900, true), &displays(), MIN),
            Some(WindowBounds::Maximized(display(100.0, 80.0, 1600.0, 900.0)))
        );
    }

    #[test]
    fn a_size_below_the_minimum_opens_at_the_minimum() {
        assert_eq!(
            opening_bounds(true, placed(100, 80, 800, 1000, false), &displays(), MIN),
            Some(WindowBounds::Windowed(display(100.0, 80.0, 1280.0, 1000.0)))
        );
    }

    #[test]
    fn a_record_overlapping_no_display_by_48_px_opens_centred() {
        // Off every display.
        assert_eq!(opening_bounds(true, placed(-5000, 0, 1600, 900, false), &displays(), MIN), None);
        // Only 47px of it left on the main display's right, past the second display's bottom.
        assert_eq!(opening_bounds(true, placed(-1233, 1393, 1280, 720, false), &displays(), MIN), None);
        // 48px each way is enough.
        assert!(opening_bounds(true, placed(-1232, 1392, 1280, 720, false), &displays(), MIN).is_some());
        // And no display at all.
        assert_eq!(opening_bounds(true, placed(0, 0, 1600, 900, false), &[], MIN), None);
    }

    #[test]
    fn a_record_on_a_secondary_display_is_kept() {
        assert_eq!(
            opening_bounds(true, placed(2700, 100, 1400, 800, false), &displays(), MIN),
            Some(WindowBounds::Windowed(display(2700.0, 100.0, 1400.0, 800.0)))
        );
    }

    #[test]
    fn the_record_is_the_normal_bounds_and_fullscreen_is_not_maximised() {
        let normal = display(100.4, 79.6, 1600.2, 899.5);
        assert_eq!(WindowPlacement::of(WindowBounds::Windowed(normal)), placed(100, 80, 1600, 900, false).unwrap());
        assert_eq!(WindowPlacement::of(WindowBounds::Maximized(normal)), placed(100, 80, 1600, 900, true).unwrap());
        assert_eq!(
            WindowPlacement::of(WindowBounds::Fullscreen(normal)),
            placed(100, 80, 1600, 900, false).unwrap()
        );
    }

    #[test]
    fn a_zoomed_window_reported_as_windowed_is_recorded_maximised_at_its_normal_bounds() {
        let zoomed = WindowBounds::Windowed(display(0.0, 33.0, 1728.0, 1032.0));
        let normal = placed(100, 120, 1450, 820, false);

        assert_eq!(Some(noted(zoomed, true, normal)), placed(100, 120, 1450, 820, true));
        // With no normal placement seen, the zoomed bounds are all there is.
        assert_eq!(Some(noted(zoomed, true, None)), placed(0, 33, 1728, 1032, true));
        // Not maximised: as it is.
        assert_eq!(Some(noted(zoomed, false, normal)), placed(0, 33, 1728, 1032, false));
        // Fullscreen stays at its restore bounds, unmaximised, whatever `is_maximized` says.
        let fullscreen = WindowBounds::Fullscreen(display(100.0, 120.0, 1450.0, 820.0));
        assert_eq!(Some(noted(fullscreen, true, None)), placed(100, 120, 1450, 820, false));
    }

    /// The frames macOS reported zooming a 1450x820 window at (100, 120) on a 1728x1117 display, abridged: each one
    /// windowed and not maximised but the last.
    fn zoom_frames() -> Vec<(WindowBounds, bool)> {
        [
            (100.0, 120.0, 1451.0, 821.0),
            (94.0, 114.0, 1467.0, 834.0),
            (51.0, 77.0, 1586.0, 924.0),
            (9.0, 41.0, 1703.0, 1013.0),
            (1.0, 34.0, 1725.0, 1030.0),
            (0.0, 33.0, 1728.0, 1032.0),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (x, y, width, height))| (WindowBounds::Windowed(display(x, y, width, height)), index == 5))
        .collect()
    }

    #[test]
    fn a_zoom_is_recorded_maximised_at_the_bounds_that_settled_before_it() {
        let mut tracker = Tracker::new(None);
        let (_, turn) = tracker.changed(WindowBounds::Windowed(display(100.0, 120.0, 1450.0, 820.0)), false);
        tracker.settled(turn.unwrap());

        // The animation's frames come faster than they settle; a timer may still fire for one of them in between.
        let mut last = None;
        let mut turns = Vec::new();
        for (bounds, maximized) in zoom_frames() {
            let (placement, turn) = tracker.changed(bounds, maximized);
            turns.extend(turn);
            last = Some(placement);
        }
        for turn in turns {
            tracker.settled(turn);
        }

        assert_eq!(last, placed(100, 120, 1450, 820, true));
    }

    #[test]
    fn a_drag_that_settles_becomes_the_bounds_a_later_zoom_returns_to() {
        let mut tracker = Tracker::new(placed(100, 120, 1450, 820, false));
        let mut turn = None;
        for x in [110.0, 150.0, 200.0] {
            turn = tracker.changed(WindowBounds::Windowed(display(x, 120.0, 1450.0, 820.0)), false).1;
        }
        tracker.settled(turn.unwrap());

        let zoomed = WindowBounds::Windowed(display(0.0, 33.0, 1728.0, 1032.0));
        assert_eq!(Some(tracker.changed(zoomed, true).0), placed(200, 120, 1450, 820, true));
    }

    #[test]
    fn a_window_reopened_maximised_returns_to_its_record_and_an_older_turn_settles_nothing() {
        let mut tracker = Tracker::new(placed(100, 120, 1450, 820, true));
        let zoomed = WindowBounds::Windowed(display(0.0, 33.0, 1728.0, 1032.0));
        assert_eq!(Some(tracker.changed(zoomed, true).0), placed(100, 120, 1450, 820, true));

        let (_, early) = tracker.changed(WindowBounds::Windowed(display(50.0, 60.0, 1500.0, 900.0)), false);
        let (_, late) = tracker.changed(WindowBounds::Windowed(display(60.0, 70.0, 1500.0, 900.0)), false);
        tracker.settled(early.unwrap());
        assert_eq!(Some(tracker.changed(zoomed, true).0), placed(100, 120, 1450, 820, true), "a stale turn settled");
        tracker.settled(late.unwrap());
        assert_eq!(
            Some(tracker.changed(zoomed, true).0),
            placed(100, 120, 1450, 820, true),
            "a zoom did not drop the move still settling"
        );
    }
}
