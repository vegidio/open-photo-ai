## Context

See proposal.md - Why. The current state of `crates/gui`, after slices 1–3:

- **`enhancements/entry.rs`**: `Enhancement { family, model, amount }`, where `Amount` is `None`, `Scale`, `Strength` or
  `Bias`. It already has:
  - `published_range(variant, name)`, the selected model's own bounds;
  - `Amount::within(variant)`, which re-clamps on a model change;
  - `with_model`, which keeps the amount;
  - `with_scale` and `scale_range`, for the upscale;
  - `percent(value)`, which the info line uses to print `25%` and `-40%`.
- **`enhancements/mod.rs`**: `Enhancements::replace(path, enhancement)` validates through `operation()`, answers `false`
  for an identical value, and edits in place. Slice 2's run observer re-runs only when the wanted chain changed.
- **`enhancements/row.rs`**: `RowState` is keyed by path and family. It holds the trigger's and the ✕'s focus, the
  options `PopoverState`, the row's bounds, and `scale: Option<Entity<ScaleField>>` for an upscale's row.
- **`enhancements/options.rs`**: `panel(..)` picks the body in one `match (family, scale)`. Upscale gets tray, separator
  and Scale; every other family gets the tray alone.
- **`enhancements/scale.rs`** is the closest precedent: a `ScaleField` entity holding an `InputState`, subscribed to
  `InputEvent` and observing `Enhancements` to reseed when the entry changes elsewhere.
- **`ui::Slider`**: Kit's base `Slider` styled as the reference's shadcn slider. It takes a track colour, a focus handle,
  a label and an opt-in value bubble. It **always** draws the `primary` range fill from the start to the thumb. Its
  callers are the drawer's zoom and the Settings Export page.
- **Kit 0.11's base `SliderState`**:
  - `min`, `max` and `step` are builder methods, set when the state is made.
  - `set_value` moves the thumb without emitting anything and does not snap to the step.
  - `SliderEvent::Change` is emitted during a drag. `SliderEvent::Release` is emitted once when a drag ends, and after
    every keyboard or accessibility step. That is Radix's `onValueChange` / `onValueCommit` pair.
- **What `opai` publishes:** every light-adjustment and colour-balance variant publishes `bias` as a range of −1…1.
  Every denoise and sharpen variant publishes `strength` as 0…3. `Bias::clamped` and `Strength::clamped` quantize to
  three decimals.
- **The reference:** `gui_tauri/frontend/features/enhancements/`:
  - `IntensityControl.tsx` (the control);
  - `IntensityOptions.tsx` (tray, separator, control, and the unit ↔ percent conversion);
  - the four wrappers `DenoiseOptions`, `SharpenOptions`, `LightAdjustmentOptions` and `ColorBalanceOptions`, which
    pick the parameter, label and mark.
- **The design artifact** (screen 11b, `popoverHasIntensity` in `Main.dc.html`) draws a 14px thumb, a 12px gap and
  marks *Intensity* for colour balance and sharpen. The running reference draws a 16px thumb and a 20px gap, and labels
  each family by its parameter (*Bias*, *Strength*). As in slice 3, `gui` follows the running reference.

## Goals / Non-Goals

**Goals:**
- Make screens 11b and 12 identical to `gui_tauri`: the label row, the field, the slider, the mark, and the layout under
  the tray.
- One control that knows nothing about families, fed a label, a range and a mark, as `IntensityControl` is.
- Edits only through `Enhancements::replace`, so the run observer stays the only thing that decides to re-run.

**Non-Goals:**
- Face recovery's *Select faces* (slice 5) and colorization's Recolor.
- Any new `opai` API.
- A value bubble on the thumb. The reference passes no `formatValue` here, because the field already prints the value.

## Slices

The `gui-enhance` series ports manual enhancements (design screens 10, 11, 11b, 12, 13, 14, 14b and 15) end to end.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-enhance-1-stack` | Each image's own enhancement list; the add menu with already-added entries unavailable; sidebar rows in apply order with their info line; remove on hover or focus | 10, 15 | — | done |
| 2 | `gui-enhance-2-run` | The list drives `opai::process`: the enhanced pane draws the result and is labelled Enhanced; progress chip on the canvas; a new run replaces the one in flight; failures reported; the result released when its image closes | (06) | 1 | done |
| 3 | `gui-enhance-3-options` | Every row opens its options panel, anchored to the row. The panel has: the model tray (HD/SD per model, a description tip on each model's first option); the upscale scale control (typed value, Max, 1x/2x/4x/Custom); colorization's model alone. The other families show the tray alone until slices 4 and 5 | 11, 13 | 2 | done |
| 4 | `gui-enhance-4-intensity` | The amount control (typed % field and slider): Strength for denoise and sharpen (0–300%, 100 marked); Bias for light adjustment and colour balance (−100…100%, 0 marked) | 11b, 12 | 3 | **current** |
| 5 | `gui-enhance-5-faces` | Face detection for a face recovery, the face-recovery options with *Select faces (N)*, the Select faces dialog (one box per face, apply or dismiss), and the face count in the row | 14, 14b | 3 | pending |

Out of the series:
- **Autopilot analysis** (screens 04/05) is a series of its own.
- **Colorization's Recolor toggle** (screen 13) is a change of its own. It is not in `gui_tauri` or `opai` and is not
  specified anywhere yet.

## Decisions

### D1. The entry sets and bounds its amount; the control speaks whole percent

`entry.rs` gains two pure methods, beside `with_scale` and `scale_range`:

- **`amount_range() -> Option<(f64, f64)>`**: the selected variant's published range for the parameter the entry's
  `Amount` is carried under (`Bias::NAME` or `Strength::NAME`). It is `None` for `Amount::None` and `Amount::Scale`, and
  for a variant that publishes no range.
- **`with_amount(unit: f64) -> Self`**: for a `Bias` or `Strength` entry, the value is clamped to `amount_range()` and
  then passed through `Bias::clamped` or `Strength::clamped`. Any other entry is returned unchanged. A NaN is left to
  the type's own `clamped`, as `with_scale` does.

The conversion between the entry's unit value and the control's whole percent happens in one place, the family body in
`intensity.rs` (D3), as `IntensityOptions` does both ways:
- **Shown:** `percent(unit)`, the same rounding the info line uses, so the field and the row read the same number.
- **Written:** `with_amount(percent / 100)`.
- **Bounds:** the range times a hundred.

*Alternative:* a single `with_amount_percent`. This was rejected because the entry speaks `opai`'s unit values
everywhere else, and the percent is a presentation choice of this one control.

### D2. `ui::Slider` can draw without its range fill

The reference passes `track={false}` and paints the track `bg-input`: a bare track about a neutral value, where a fill
would read as "this much of a quantity". `ui::Slider` gains `fill(bool)`, which is on by default, so the zoom and Export
sliders are unchanged. With `fill(false)`, the `SliderIndicator` draws the track colour alone. The control sets
`.track(theme.input).fill(false)`.

*Alternative:* hide the fill by colouring it like the track. This was rejected because it leaves an element that only
looks absent, and the option names what the reference's prop names.

### D3. `enhancements/intensity.rs`: an `IntensityField` entity in the row's keyed state

`IntensityField` mirrors `ScaleField` (slice 3, D6). It holds:
- the image path and the family;
- an `InputState` for the typed text;
- a `SliderState` built with the range in percent and `step(5.0)`;
- `dragged: Option<f32>`, the position while a drag is in progress;
- a focus handle for the slider, created as a tab stop;
- its subscriptions.

`RowState` gains `intensity: Option<Entity<IntensityField>>`. It is created for every entry whose `Amount` is `Bias`
or `Strength`, whether or not its model publishes a range: without one, the control still draws, with D5's disabled,
unmarked slider. It is keyed and dropped with the row, like `scale`.

`options.rs`'s `match` gains one arm for the four families: tray, separator (the same 1px `border` line as the
upscale's) and `IntensityControl`. The label key and mark come from one small table in `intensity.rs`:

| Amount | Label key | Mark |
|--------|-----------|------|
| `Bias` | `enhancements.bias` | 0 |
| `Strength` | `enhancements.strength` | 100 |

Matching on the `Amount` kind rather than on the family is the reference's choice of label ("the label follows the
type"). The `match` in `options.rs` remains the only place that chooses a body by family.

**The look**, from `IntensityControl.tsx`:

| What | Value |
|------|-------|
| Control | a column with a 20px gap (`gap-5`) |
| Label row | `justify-between`, 8px gap; the label is 13px in `foreground` |
| Field | `flex-none`, a third of the row (`basis-1/3`), 32px high, 6px radius, `input` border, `background` fill, 8px horizontal padding; mono 13px text, and a `%` at 13px in `muted-foreground` at the end |
| Slider box | relative, 4px horizontal margin (`mx-1`), 23px bottom margin (`mb-[23px]`) |
| Slider | `ui::Slider` with `track(input)`, `fill(false)`, the label as its accessible name, and the focus handle |
| Mark | 10px in `foreground_faint`, absolutely placed 8px below the slider box, centred on `fraction × (width − 16px) + 8px`; `aria-hidden` |

The mark's position is `markLeft` restated for `ui::Slider`: its thumb travels the track less its own width, so its
centre stands at `fraction × (W − 16) + 8`. That is exactly where the reference's Radix offset puts it.

The field's accessible name is the label, as the reference's `aria-label`.

### D4. What the typed field does

On `InputEvent::Change`, as `IntensityControl.onType`:

| Text in the field (trimmed) | Result |
|-----------------------------|--------|
| empty, or `-` | held; nothing is written |
| starts with an optional sign and at least one digit | that leading integer, as `parseInt` reads it (`12abc` → 12, `1.5` → 1), is clamped to the range in percent and written; the field is set to the clamped number |
| anything else | ignored, as the reference's `NaN` is |

"Written" means `with_amount(percent / 100)` through `replace`. An unchanged value writes nothing, though the field is
still set to it, as the reference's `write` does. The slider's thumb moves to the written value (`set_value`, which
emits nothing).

**Rewriting the field on every accepted keystroke is kept from the reference**, unlike slice 3's Scale field. The amount
is a whole percent, so the rewrite only drops what `parseInt` already dropped: a `.` or trailing junk, or a leading zero
or `+`. Typing `1.` therefore leaves `1`, as in `gui_tauri`.

**Leaving the field** (`Blur`) sets the text to the entry's current percent and writes nothing. Enter is not handled,
as in the reference, where the input is not in a form.

**When the entry changes from elsewhere** (the slider, or a model change that re-clamped it), the field observes
`Enhancements`, as `ScaleField` does. It sets the text to the new percent, moves the thumb, and clears `dragged`. This is
the reference's `useEffect([value])`.

**Amended: a typed value waits for typing to pause (D7).** The table above says what a keystroke means. D7 says when
it is written.

### D5. What the slider does

- **`SliderEvent::Change(v)`:** `dragged = Some(v)`, and the field shows `v`. Nothing is written.
- **`SliderEvent::Release(v)`:** `dragged = None`, and `v` is written as D4's write. Kit emits `Release` after each
  arrow step, so the keyboard writes per step, as Radix's `onValueCommit` does. A press on the track that does not move
  the value releases at the same value and writes nothing.
- **No range:** with no published range (catalogue drift only, since every variant publishes one today), the slider is
  drawn disabled at the type's own bounds, the mark is not drawn, and typed values are not clamped beyond the type's own
  `clamped`. That is the reference's unbounded branch, without inventing a range.
- **A model change with a different range:** `SliderState`'s bounds are fixed when it is built. If the new model's
  range in percent differs from the state's, the field rebuilds its `SliderState`. Every variant publishes the same
  range today, so this path exists only for catalogue drift. It keeps the slider from showing bounds the model does not
  have.

### D6. Strings

`enhancements.bias` and `enhancements.strength` are added to all fourteen `crates/gui/locales/*.yml`, copied from
`gui_tauri`'s JSON. The `i18n.rs` test that slice 3 added gains both keys, so it asserts each is present in every
locale file directly, not reached through the `en` fallback.

### D7. A typed value is written once typing pauses (a deliberate difference from `gui_tauri`)

`gui_tauri` writes at every keystroke that reads as a number. Typing `25` therefore runs the chain at 2%, then at 25%,
and the first run is cancelled as soon as it starts, after it may already have begun loading a model. On the user's
decision, `gui` waits instead:

- **The field responds at once.** Each keystroke shows the value brought inside the range, as in D4. Only the write
  waits.
- **The write waits 300 ms** (`TYPING_PAUSE`) after the last keystroke, and each keystroke restarts the wait.
- **Leaving the field writes a waiting value at once**, then shows the carried value as before.
- **A waiting value is dropped** by a keystroke that leaves no number in the field (emptied, a bare `-`, a non-number),
  and by a slider drag. The latest gesture wins.
- **The slider is not delayed.** It already writes once per gesture (D5).

This is the one place where this slice departs from the reference's behaviour. Nothing visible changes.

## Work division

- **`opai`:** unchanged. The published ranges, `Bias::clamped`, `Strength::clamped` and the build seam answer every
  question the control asks.
- **`gui`:** the entry's amount setter, the control, the slider option, the panel bodies and the strings. All of it is
  presentation and window state.
- **`cli`:** unchanged.
- **`rust-sak`:** no feature applies, since no IO, caching or fetching is involved, and there is no gap to fill.
- **New crates:** none.

## Risks / Trade-offs

- **[A typed value off the 5% grid, then an arrow key]** For example, typing 23 and then pressing →. Radix snaps the
  result to the step grid (30); Kit's `step_thumb` may give 28. → Task 3.3 checks Kit's behaviour. If it differs, the
  field snaps the stepped value to the grid before writing, and records why.
- **[A drag re-renders the row under it]** Each `Change` notifies the field, not `Enhancements`, so the panel and the
  row are not rebuilt mid-drag. Only `Release` writes. → A GPUI test drags across several steps and asserts exactly one
  `replace` and exactly one new run.
- **[The bounded slider fixed at build time]** Covered by D5's rebuild on a range mismatch, with a unit test that
  forces a narrower range through `with_model`.
- **[Separator and spacing drift between bodies]** The upscale's separator is reused as the same element, so the two
  bodies cannot disagree.

## Validation

- **Platform:** validated on macOS (Apple Silicon), where the side-by-side screenshots with `gui_tauri` are taken.
- **Untested:** Windows and Linux are not tested for this slice. It adds no platform-specific code.
- **Execution providers:** run on CPU and CoreML only to confirm that a committed amount re-runs the chain once. The
  slice adds no model or session code.
