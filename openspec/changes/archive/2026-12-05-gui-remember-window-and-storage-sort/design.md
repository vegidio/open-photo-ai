## Context

See proposal.md for why. The current state:

- **The window.** `crates/gui/src/lib.rs` opens the one window with
  `WindowBounds::Windowed(Bounds::centered(None, WINDOW_SIZE, cx))`, and `window_min_size` is the same 1280x720.
  Closing the last window calls `cx.quit()`.
- **The settings file.** `settings::Stored` is what `gui-settings.json` holds:
  - `Settings` (the draftable preferences, `Copy + Eq`) flattened into it;
  - beside them, two records that are not preferences: `tensorrt_asked` and `export`.
- **Writes.** `update_stored` writes in the background, newest value wins. An `on_app_quit` hook registered in
  `settings::init_in` flushes whatever is queued before the process exits.
- **The Storage page.** It takes `opai.installed_models()` in catalogue order and maps each to a `ModelEntry`
  (`last_used: Option<SystemTime>`) in `settings/storage/mod.rs`. Every measure, including the one after a delete,
  goes through that one place.
- **The pinned GPUI (gpui-fast 0.1.19, through gpui-kit 0.11.0).** It offers:
  - `Window::window_bounds()`, which returns `Windowed(b)`, `Maximized(restore)` or `Fullscreen(restore)`;
  - `Context::observe_window_bounds`;
  - `App::displays()`, each display with its `bounds()`;
  - `App::on_app_quit`;
  - `WindowOptions { window_bounds, .. }`, which accepts `Windowed` and `Maximized`.
- **The reference.** `gui_tauri` neither remembers the window nor has the row, so design screen 17 is the only
  reference for the row.

## Goals / Non-Goals

**Goals:**
- Placement is recorded with one write per quit, never per move.
- What placement to open at is a pure function, unit-tested without a window.
- A file written before this change, or by an older build, still loads.

**Non-Goals:**
- Choosing which display to open on by its id. Display ids are not stable across launches or machines, and an
  absolute position already identifies the display.
- Restoring fullscreen.
- Remembering a second window. There is only one.
- Changing `opai::installed_models()`'s order.

## Decisions

### D1. The preference is in `Settings`; the placement record is beside it in `Stored`

- **The preference.** `Settings` gains `remember_window: bool` (serde `remember_window`), default `true`. It is read
  leniently like `analytics`: anything but a boolean reads as on, with a warning.
- **The record.** `Stored` gains `window: Option<WindowPlacement>`, written only while `Some`.
  `WindowPlacement { x, y, width, height: i32, maximized: bool }` is in logical pixels, rounded.
- **Why the record is outside `Settings`.** For the same reason as `tensorrt_asked` and `export`: the dialog drafts and
  saves the whole of `Settings`. A placement inside it would be rolled back by a dialog opened before the move and
  saved after it, and the General page's Reset would erase it.
- **Why integers.** They keep `Stored`'s `Eq` derive, and sub-pixel precision means nothing for a window origin.
- **Reading it.** A malformed record reads as `None`, with a warning, so the rest of the file survives.
- **Alternative: a separate `window.json`.** Rejected. It would be a second file with its own atomic writer and its own
  quit flush, for the same lifetime.

### D2. Record on every quit, regardless of the preference

- **While running.** The shell observes the window's bounds and keeps the latest `WindowPlacement` in the `Store`
  global, in memory only. From `window_bounds()`:
  - `Windowed(b)` is recorded as `b`, not maximised;
  - `Maximized(restore)` is recorded as `restore`, maximised;
  - `Fullscreen(restore)` is recorded as `restore`, not maximised.
  - **macOS reports no `Maximized`.** The pinned GPUI's macOS backend returns only `Windowed` or `Fullscreen`: a zoomed
    window reads as `Windowed` at the zoomed bounds. So a `Windowed` window for which `Window::is_maximized()` is true
    (it fills its screen's usable area) is recorded as maximised, at the last placement noted while it was not, which
    is what un-zooming returns to; at its current bounds if none was noted. A window reopened maximised starts from the
    stored record as that placement. Found by the macOS validation run.
  - **A placement becomes the normal one only once it settles.** macOS animates the zoom, reporting about 35 frames
    as non-maximised windows growing towards the screen and only the last as maximised. So a non-maximised placement
    becomes the one un-maximising returns to only after the bounds have stayed put for 500 ms; a maximise or
    fullscreen before then drops it. A drag or resize settles as soon as the user lets go. The window's placement at
    open is taken as settled at once.
- **On quit.** The existing quit hook first commits the pending placement into `Stored` (when it differs), then
  flushes. Committing inside the same hook removes any ordering question between two quit hooks.
- **Every quit path.** Both ways to quit reach `cx.quit()`, so both are covered: closing the window (through
  `on_window_closed`) and Quit (Cmd+Q, the app menu).
- **Why not write on every bounds change?** A drag would produce hundreds of queued writes. The newest-wins writer
  would absorb them, but it would still re-serialise the whole file for each.
- **Why not only while the preference is on?** Switching it on mid-session would otherwise need its own start of
  tracking. Recording always is simpler, and it gives the user's decision to keep the record its meaning.

### D3. `opening_bounds(...)` decides the opening bounds

The decision is a pure function in `gui`:

```
fn opening_bounds(remember: bool, saved: Option<WindowPlacement>, displays: &[Bounds<Pixels>],
                  min: Size<Pixels>) -> Option<WindowBounds>
```

It returns `None` for "centred at the minimum", which `lib.rs` turns into today's `Bounds::centered(None, ..)`.

```
remember off, or no record ...................... None
record overlaps no display by >= 48x48 px ....... None   (48 = the navbar height, so the window can still be grabbed)
otherwise, size = max(recorded, min) ............ Windowed(b) or Maximized(b)
```

- **Why 48x48.** "Overlaps" is a minimum visible area rather than any intersection, so a window left with one pixel
  on screen is not "restored" somewhere the user cannot grab it.
- **Display list.** `lib.rs` passes `cx.displays()` bounds.
- **`Maximized(b)`.** The system zooms the window, and `b` is what un-maximising returns to.
- **Opening maximised on macOS.** GPUI creates the window at `b`, shows it, and zooms it a tick later with AppKit's
  animated `zoom:`, so the window would appear at its normal size and then grow. So on macOS a window opening maximised
  is created hidden and shown on its first bounds change that reports `is_maximized()`, when AppKit's frame is already
  the zoomed one (or after one second if that never comes). Opening it windowed at the zoomed frame instead was tried
  and rejected: AppKit then has no normal frame, and un-zooming goes to a near-full-screen size rather than `b`.

### D4. Sorting the Storage list where it is measured

- **Where.** `ModelEntry`s are sorted once, in `settings/storage/mod.rs`, right after mapping. Every measure (the
  first one and the one after a delete) passes through there, so the view never sorts.
- **How.** A stable `sort_by` on `last_used`: `Some` before `None`, and newer before older among `Some`. Stability
  keeps catalogue order for ties and among the `None`s.
- **The pure helper.** It lives beside `days_since` in `format.rs` and is unit-tested there.
- **The `Measure::Ready` doc comment.** It changes from "in catalogue order" to the new order.

### D5. The row

- **What it uses.** The row is built with the page's own `row` and `switch` helpers, exactly like `analytics_row`:
  - debug selector `settings-remember-window`;
  - keys `settings.app.window.title` and `settings.app.window.description`.
- **Where.** In the first card, between Language and Analytics.
- **Reset.** `pages.rs` General reset restores `remember_window` with the page's other defaults.
- **GPUI-Kit layer.** Kit's styled `Switch` through the existing helper, at step 1 of the preference order.

### D6. Crate split and dependencies

- **Crates.** All in `gui`. Neither piece is something the CLI could use: the CLI has no window, and the order is the
  Settings dialog's presentation of an `opai` list whose own order stays as it is.
- **rust-sak.** Nothing relevant. Placement needs only GPUI, and persistence reuses the existing settings writer.
- **New crates.** None.

## Risks / Trade-offs

- **[Wayland]** Wayland lets no client set or read its window's global position. GPUI there reports an origin of
  (0,0) and ignores the one given. → Size and maximised state still restore. Position is effectively always "where
  the compositor puts it". This is acceptable, and is noted here rather than designed around.
- **[A crash skips the quit hook]** After a crash, the previous quit's placement is used. → Acceptable: it is the last
  placement the user quit with.
- **[Scale changes between displays]** Positions are logical pixels in GPUI's global space. A display reconnected at a
  different scale can shift the result. → The 48x48 overlap check catches the case where the window would end up
  unreachable. Anything else is a slightly different but visible spot.
- **[Maximised on Windows/Linux]** `WindowBounds::Maximized` at open is honoured by GPUI's macOS and Windows backends.
  On X11 it depends on the window manager. → Untested off macOS; see Validation.

## Validation

- **macOS.** Validated by running `crates/gui`:
  - move, resize, quit and relaunch;
  - maximise (Option-click the zoom control), quit, relaunch;
  - fullscreen, quit, relaunch;
  - setting off, quit, relaunch.
- **Screenshot comparison.** The General page is compared with `gui_tauri` (every row but the new one) and with
  design screen 17 (the new row).
- **Windows and Linux.** Untested here. The decision logic is unit-tested and platform-free, and the platform
  behaviours listed under Risks are the untested part.
- **Execution providers.** Not involved.
