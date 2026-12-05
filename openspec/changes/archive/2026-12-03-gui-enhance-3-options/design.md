## Context

See proposal.md - Why. The current state of `crates/gui`, after slices 1 and 2:

- **`enhancements/entry.rs`** holds the list's entries. Each `Enhancement { family, model: ModelChoice, amount: Amount }`
  holds what the user controls and builds its `Operation` through `VariantEntry::published(..)?.build(..)`. `info()`
  composes the row's line from the catalogue's labels.
- **`enhancements/mod.rs`** holds the per-image lists in a global `Enhancements` entity. It offers `add`, `remove`,
  `prune` and `update(cx, write)`. `update` notifies observers only when `write` reports a change.
- **`enhancements/run.rs`** (slice 2) observes `Enhancements`:
  - It compares the wanted chain with the one in flight or settled, and starts a run only when they differ.
  - So writing an identical entry is already free, and a changed entry already replaces the run in flight.
- **`enhancements/row.rs`** draws each row. A row is not focusable, and only its ✕ is a focus stop. Each row's state is
  keyed by path and family, so it survives re-renders as other rows come and go.
- **`enhancements/menu.rs`** is the add menu. It is built on Kit's base `PopoverState` + `Positioner`, which
  `file_menu.rs` established after Kit's styled `PopupMenu`/`DropdownMenu` could not reproduce the reference's geometry.
- **`settings::enhancements::model_options(family)`** already returns every model at every precision, with its tier
  (`Quality::Tier` / `Quality::Precision`), its catalogue label and `first`. `ModelOption::label()` composes
  `models.label`. The Settings page's model select uses both.
- **The UI primitives** in `ui/`:
  - `Input`: Kit's styled input over an `InputState`, reporting `Change`, `PressEnter` and `Blur`.
  - `Button` with the `Secondary` variant.
  - `SegmentedControl`: Kit's base `ToggleGroup` of `Toggle`s, with icon segments only.
  - `tooltip::hover`, which places its bubble only above the trigger (`Placement::Top`).
- **What `opai` publishes:**
  - Every upscale variant publishes `scale` as `ParameterKind::Range { min: Scale::MIN (1), max: Scale::MAX (8), .. }`.
  - `Scale::clamped` quantizes to three decimals and bounds the value.
- **The reference**, in `gui_tauri/frontend/features/enhancements/`: `EnhancementRow.tsx`, `OptionsPanel.tsx`,
  `ModelTray.tsx`, `ScaleControl.tsx`, `UpscaleOptions.tsx` and `ColorizationOptions.tsx`, with `withModel` and
  `publishedRange` in `lib/enhancements.ts`.

## Goals / Non-Goals

**Goals:**
- Make screens 11 and 13 (Recolor aside) identical to `gui_tauri`: the panel's geometry, the tray, the description
  marker and tooltip, and the Scale block.
- Edit entries in place, so slice 2's run observer is the only thing that decides whether to re-run.
- Leave a body slot that slices 4 and 5 fill with one call each, without touching the frame or the tray.

**Non-Goals:**
- The amount control, faces and Recolor (proposal.md - Not in this slice).
- Any new `opai` API. The catalogue already publishes everything the panel needs.
- Keyboard navigation inside the tray beyond what Kit's base `ToggleGroup` provides: Tab to the group, the arrows
  between items, and Space or Enter to choose. That is Radix ToggleGroup's behaviour in the reference too.

## Slices

The `gui-enhance` series ports manual enhancements (design screens 10, 11, 11b, 12, 13, 14, 14b and 15) end to end.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-enhance-1-stack` | Each image's own enhancement list; the add menu with already-added entries unavailable; sidebar rows in apply order with their info line; remove on hover or focus | 10, 15 | — | done |
| 2 | `gui-enhance-2-run` | The list drives `opai::process`: the enhanced pane draws the result and is labelled Enhanced; progress chip on the canvas; a new run replaces the one in flight; failures reported; the result released when its image closes | (06) | 1 | done |
| 3 | `gui-enhance-3-options` | Every row opens its options panel, anchored to the row. The panel has: the model tray (HD/SD per model, a description tip on each model's first option); the upscale scale control (typed value, Max, 1x/2x/4x/Custom); colorization's model alone. The other families show the tray alone until slices 4 and 5 | 11, 13 | 2 | **current** |
| 4 | `gui-enhance-4-intensity` | The amount control (typed % field and slider): Strength for denoise and sharpen (0–300%, 100 marked); Bias for light adjustment and colour balance (−100…100%, 0 marked) | 11b, 12 | 3 | pending |
| 5 | `gui-enhance-5-faces` | Face detection for a face recovery, the face-recovery options with *Select faces (N)*, the Select faces dialog (one box per face, apply or dismiss), and the face count in the row | 14, 14b | 3 | pending |

Out of the series:
- **Autopilot analysis** (screens 04/05) is a series of its own.
- **Colorization's Recolor toggle** (screen 13) is a change of its own. It is not in `gui_tauri` or `opai` and is not
  specified anywhere yet.

## Decisions

### D1. The row is the trigger; its popover state lives in the row's keyed state

`RowState` gains a `PopoverState` entity. The row's own `div` becomes the focusable trigger:
- **Opening:** a click, or Enter or Space while focused.
- **While open:** the row draws the `secondary` background, like the reference's `data-[state=open]:bg-secondary`.
- **Focus order:** the row comes first and the ✕ second.
- **Revealing the ✕:** "focus inside the row" now covers either of the two.

Keyed by path and family, the state survives the re-render that an edit causes. So the panel stays open while the user
changes the model or the scale, as the reference's does. A row that disappears takes its state and its panel with it:
the image closes, the user moves to another image, or the entry is removed. Kit's `PopoverState` restores focus on
dismiss to whatever held focus when it opened. Enter and Space open it from the focused row. A click opens it on the
press, before the row would take focus, so the press focuses the row first; otherwise closing a panel opened by the
mouse would return focus nowhere.

*Alternative:* one panel-owner entity for the whole sidebar, holding which family is open. This was rejected. It would
duplicate the row's anchor bounds and need its own pruning, where per-row state is pruned for free.

### D2. The frame is `enhancements/options.rs`, built like `menu.rs`

It follows `menu.rs` for the reasons recorded there: Kit's styled popover places only by a trigger corner plus one
offset. The frame is Kit's base `PopoverState` + `Positioner` with `Placement::Left` and `Align::Start`.

**Geometry**, from `OptionsPanel.tsx` and screen 11:

| What | Value |
|------|-------|
| Gap from the row | 16px (`ADD_MENU_GAP`). The row spans the sidebar, so the gap is measured from the row's box |
| Vertical offset | half the row's minimum height (26px) down from the row's top |
| Size | 296px wide, 10px radius, `popover` background, `border` 1px |
| Shadow | the stacked shadow the add menu uses |
| Window | `Positioner` keeps the panel inside it |
| Header | 40px high, with padding `0 6px 0 12px`. The title is 12px medium in `muted-foreground`. The close ✕ is a 28px box with a 16px glyph at stroke 1.75, accessibly named `common.close`, and fills `accent` on hover. A bottom rule closes the header |
| Body | a column with padding `14px 12px` and a 16px gap |

**The body** is chosen in one `match family` in `options.rs`:

| Family | Body |
|--------|------|
| Upscale | tray, separator, Scale |
| Colorization | tray |
| Every other family | tray. Slices 4 and 5 add their control under it |

This is the reference's switch in `EnhancementRow.tsx`. It is the only place in `gui` that matches on family for
options, and it chooses which views to draw, not how to build a model.

### D3. Edits go through `Enhancements::replace`, and the entry validates them

`mod.rs` gains `replace(path, enhancement) -> Result<bool, BuildError>`:
- It finds the entry of the same family and checks `enhancement.operation()?`.
- An identical value answers `false`, and `update` then notifies nobody.
- A different value is written in place. The family is unchanged, so the apply order is too.

`entry.rs` gains two pure methods:
- **`with_model(choice)`** keeps `amount`, as `withModel` keeps the parameters. If the new variant publishes a range for
  the amount, the amount is re-clamped to it. Today every variant of a family publishes the same range, so this changes
  nothing. It is what keeps the entry buildable if a variant ever narrows its range.
- **`with_scale(f64)`** clamps with `Scale::clamped` against the selected variant's published `scale` range.

Both are unit-testable without a window.

**A refused edit** writes nothing and is logged. The tray only offers what `model_options` publishes, so this is
reachable only through catalogue drift.

*Alternative:* store the `Operation` and edit it. This was rejected for slice 1's reason (D2 there): operations expose no
getters.

### D4. The model tray: Kit's base `ToggleGroup` in a two-column grid, labels from `model_options`

`enhancements/model_tray.rs` lays one base `Toggle` per `ModelOption` into a two-column grid:
- **The tray:** 4px padding, a 4px gap, a `background` well with an 8px radius. It is titled `enhancements.modelSelector`
  at 13px.
- **An item:**
  - min-height 34px, 6px radius, padding `4px 6px`, 13px text;
  - the label is `ModelOption::label()`;
  - chosen, it draws on `input` in `foreground`;
  - otherwise it draws in `muted-foreground`, and on hover it fills `input` at 40% in `foreground`.

`SegmentedControl` is not reused. It draws fixed-width icon segments in a flex row, and stretching it into a text grid
would change it for its existing caller.

**Settled by task 3.3:** Kit 0.11's base `ToggleGroup` is an unstyled container that takes any children and any layout,
so the tray lays its toggles out as a CSS grid directly, with no per-row wrappers. It brings no roving focus, though:
each base `Toggle` would be its own tab stop. So the tray adds Radix's roving behaviour itself:
- only the chosen option is a tab stop (the first, while none is);
- the arrows move focus between the options, wrapping at either end, without choosing;
- Space or Enter chooses the focused option, which the base `Toggle` already does.

The Scale shortcuts (D6) are a Radix `ToggleGroup` in the reference too, and take the same roving focus.

A click on the item already chosen writes nothing. That is the reference's ignored empty-string deselection.

**The description marker** sits on each `first` option whose `enhancements.<family>.models.<codename>` key resolves in
the current locale. A missing key draws no marker, which is the reference's `defaultValue: ""`.
- The marker is a 13px Lucide `info` glyph in `warning` (#facc15) at top 5px, left 5px. Items with a marker get an 18px
  left padding.
- The tooltip opens on the marker's own box, not the whole item, as in the reference.

The family segment of the key comes from `ENHANCEMENTS`' existing name key, as `descriptionKey` does in the reference.

### D5. `tooltip::hover` gains a placement and a maximum width

The reference shows the description with `side="left" sideOffset={16} className="max-w-72"`. The current helper
hard-codes `Placement::Top` and a single-line bubble with the arrow below it.

The change: `hover` takes an options value with `placement` (Top by default), `offset` and `max_width`. `arrow` takes the
side to point from. Existing callers pass nothing new and are unchanged. Left placement draws the arrow on the bubble's
right edge, pointing at the marker, and the text wraps inside `max_width`.

*Alternative:* a second tooltip module for the tray. This was rejected because the bubble's look must stay the single
definition that `tooltip.rs` exists to be.

### D6. The Scale control holds its own text, and the entry holds the value

`enhancements/scale.rs` keeps an `InputState`, held in the row's keyed state beside the popover. That way it survives
re-renders and is dropped with the row.

**The look:**
- **The field:** `ui::Input` at 34px with a `background` well, an `input` border, mono text at 13px, and a trailing `x`
  in `muted-foreground`. The `x` is `enhancements.scale.shortcut` with an empty scale, so it is spelled like the
  shortcuts.
- **Max:** a `Button` with the `Secondary` variant, the same width as the field.
- **The shortcuts:** a flex row of 30px base `Toggle`s, with 1x, 2x, 4x and Custom at a 1:1:1:2 ratio. They are one tab
  stop, the chosen one (Custom when no shortcut matches), and the arrows move between them, as the tray's do (D4).

**What a keystroke does** (on `InputEvent::Change`), as in `ScaleControl.onType`:

| Text in the field | Result |
|-------------------|--------|
| Empty, ending in `.`, or below the minimum | held, and nothing is written |
| Not a number | ignored |
| Otherwise | `with_scale(value)` is written, and the field is reseeded with the clamped value only when clamping changed it |

**Leaving the field** (`Blur` or `PressEnter`):
- The held text settles to the clamped value, or to the entry's current value when the text is not a number.
- If the result equals the entry's value, only the text is reseeded.

**Max** writes the published maximum. **A shortcut** writes `with_scale(n)`. **Custom** and **the shortcut already
chosen** write nothing. The chosen shortcut is the one equal to the entry's scale; otherwise Custom is chosen.

**When the entry changes from elsewhere** (a shortcut, or Max), the text is reseeded from it unless the field has focus.
`ScaleField` observes `Enhancements` for this, which is the reference's `useEffect([value])`, so drawing the panel
writes nothing.

**Where `gui` differs from the reference, on purpose:**
- The reference's `write` rewrites the field on every accepted keystroke, so `2.0` becomes `2` as it is typed and `2.05`
  cannot be typed. `gui` rewrites the field only when clamping changed the value, so `2.05` can be typed.
- A value typed with more than three decimals is written quantized by `Scale::clamped` (`1.23456` → `1.235`), while the
  field keeps the typed text until it is left, which reseeds it. The reference stores the value unquantized.

Number formatting reuses `entry.rs`'s `scale_text`, so the field and the info line read the same: `1.5`, `2`.

*Alternative:* filter the input to digits and `.` with a Kit input mask. This was rejected because the reference does not
filter, and a mask cannot express "hold below the minimum".

### D7. Strings: copied from the reference's catalogues

These are added to all fourteen locales:
- `enhancements.modelSelector`;
- `enhancements.scale.{title,max,custom,shortcut}` (`%{scale}x`);
- `enhancements.<family>.models.<codename>` for the 19 published models.

They are copied from `gui_tauri`'s JSON, with `{{x}}` converted to `%{x}`. `common.close` already exists. A test in
`i18n.rs` asserts the following:
- every key is present in every locale file, not reached through the `en` fallback;
- no `{{` remains;
- every model `opai::catalogue()` publishes has a description key in `en`.

## Work division

- **`opai`:** unchanged. The catalogue's per-variant ranges, `Scale::clamped` and the build seam already answer every
  question the panel asks.
- **`gui`:** the trigger, the frame, the tray, the scale field, in-place edits and the strings. This is all presentation
  and window state.
- **`cli`:** unchanged.
- **`rust-sak`:** no feature applies, since no IO, caching or fetching is involved, and there is no gap to fill.
- **New crates:** none.

## Risks / Trade-offs

- **[Kit's base `ToggleGroup` in a grid]** Settled (D4): it takes the grid, but has no roving focus, so the tray and the
  Scale shortcuts add it themselves.
- **[An edit while the panel is open re-renders the row under it]** → The panel's state is keyed by path and family
  (D1), so it survives. A GPUI test changes the model twice with the panel open and asserts that it stays open and
  anchored.
- **[The panel off-screen on a short window]** → `Positioner` keeps it inside the window. This is verified against
  `gui_tauri` at 1280×720 with an upscale on the last of several rows.
- **[A model tray without an amount ships for four families]** The user chose this (proposal.md). The state is coherent:
  the amount still runs at its added value and the row reports it.
- **[Description length]** Some translations are long. → The tooltip has no maximum height, as in the reference, so drift
  stays visible instead of being clipped.

## Validation

- **Platform:** validated on macOS (Apple Silicon), where the side-by-side screenshots with `gui_tauri` are taken.
- **Untested:** Windows and Linux are not tested for this slice. It adds no platform-specific code.
- **Execution providers:** run on CPU and CoreML only to confirm that an edit re-runs the chain. The slice adds no model
  or session code.
