## Why

Screens 11b and 12 show the amount under the model tray: a typed percentage above a slider, labelled *Bias* for a light
adjustment or colour balance and *Strength* for a denoise or sharpen. After slice 3, `gui` opens these four families'
options with the model tray alone. Each one runs at the amount it was added with (bias 50%, strength 100%), and the user
cannot change it short of editing nothing at all.

This is slice 4 of the `gui-enhance` series (see design.md - Slices). Slices 1–3 built the list, ran it and opened each
row's options. This slice adds the amount control. Slice 5 adds faces.

## What Changes

- **One amount control for four families** (`gui_tauri`'s `IntensityControl.tsx` and `IntensityOptions.tsx`). It sits
  under the model tray, after a separator, in the options panel of:

  | Family | Label | Range | Mark |
  |--------|-------|-------|------|
  | Light adjustment, Colour balance | *Bias* | −100…100% | 0 |
  | Denoise, Sharpen | *Strength* | 0…300% | 100 |

  The range is the selected model's published range for `bias` or `strength`, times a hundred. `gui` keeps no numbers
  of its own. The control knows nothing about any family: the label, range and mark are handed to it.
- **The label row:** the label at 13px on the left. On the right, a typed field a third of the row wide, 32px high,
  with mono 13px text and a trailing `%` in `muted-foreground`.
- **Typing** (as `IntensityControl.onType`):
  - An empty field or a bare `-` is held and writes nothing. That is the only way to type a negative bias.
  - Text read as a whole number (the leading integer, as `parseInt` reads it) is brought inside the range, written to
    the entry and shown in the field. Typing 400 into a strength writes 300%; typing −20 writes 0%.
  - Text that is not a number is ignored.
  - A value that did not change writes nothing.
  - **Leaving the field** shows the amount the entry carries again, so an emptied field restores it.
- **The slider:** steps of 5%, on an `input` track with no range fill (the reference's `track={false}`), and a 16px
  thumb.
  - **Writes on release**, not at each step of a drag, so one drag asks for one run. While it is dragged, the field
    shows the position.
  - **Keyboard:** each arrow step is a complete gesture and writes, as Radix's `onValueCommit` does.
  - **The mark:** the neutral value is printed under the track at 10px in `foreground-faint`, 8px below it, centred
    where the thumb stands at that value.
- **Edits go through slice 3's `Enhancements::replace`**, so slice 2's run observer re-runs the chain only when the
  amount actually changed. The row's info line follows (`Paris, 25%, HD`). Choosing another model keeps the amount.
- **`ui::Slider` gains an option to draw without its range fill.** Today it always fills from the start to the thumb.
  Existing callers are unchanged.
- **Strings:** `enhancements.bias` and `enhancements.strength` are added to all fourteen `crates/gui/locales/*.yml`,
  copied from `gui_tauri`'s catalogues.
- **Not in this slice:**
  - **Face detection, *Select faces* and the face count** (slice 5). Face recovery still opens with the tray alone.
  - **Colorization's Recolor toggle**, deferred to a change of its own.
  - **Analytics events**, because `gui-analytics` is not ported.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-enhance` already requires what this slice delivers, and it remains the parity contract:

- "A light adjustment's bias can be changed from its options";
- "A colour balance's bias can be changed from its options";
- "A denoise's strength can be changed from its options";
- "A sharpen's strength can be changed from its options";
- the amount half of "An enhancement's model and amount can be changed";
- the "reports its bias / strength" requirements, whose info line now follows an edit.

The change sets `skip_specs: true`.

## Impact

**Task estimate:** 10 tasks, within the 15-task limit.

**Crates: `gui` only.** `opai` and `cli` are untouched. `opai` already publishes what the control needs:

- each variant's `ParameterKind::Range` for `bias` (−1…1) and `strength` (0…3);
- `Bias::clamped` and `Strength::clamped`;
- `VariantEntry::published`/`build`, which validate an edited entry.

What the control holds (the typed text, the position of a drag) is window state. Turning a keystroke into a percentage
is input handling for one widget. Both belong in the front end. The clamp is `opai`'s, against the catalogue's bounds.
The CLI takes its amounts from arguments and has no control.

**rust-sak:** nothing applies. The slice is views and in-memory edits, with no IO, hashing, fetching or caching.

**Code:**
- `enhancements/entry.rs`: setting a bias or strength within the published range, and reading that range.
- New `enhancements/intensity.rs`: the control and its field state.
- `enhancements/row.rs`: the row's keyed state holds the field for the four families, as it holds the Scale field.
- `enhancements/options.rs`: the four families' bodies.
- `ui/slider.rs`: drawing without the range fill.
- `crates/gui/locales/*.yml` and the `i18n.rs` tests.

**Dependencies:** none new. The slider is Kit's base `Slider` through `ui::Slider`, whose `SliderEvent::Release` is
Radix's `onValueCommit`.
