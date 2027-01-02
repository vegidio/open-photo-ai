## Context

See proposal.md for the motivation; the behaviour is in `specs/gui-object-removal/spec.md`. The design reference is
screen **20a · Object Removal options** of the "Open Photo AI" Claude Design artifact (file `project/Screen-19a.dc.html`
on its canvas, since the canvas titles run one number ahead of the file names). It is the shared options popover with
`kind: 'mask'`: the AI Model tray, a separator, then a Mask block shaped like Face Recovery's Faces block (13px heading,
centred two-line 13px help in the muted colour, a 36px full-width button reading "Edit mask").

What exists today, in `crates/gui`:

- **Enhancement rows** (`enhancements/row.rs`, `EnhancementRow`) keep a `RowState` with a Kit base `PopoverState`, the
  row's laid-out bounds and the per-control fields, and draw `options::panel` beside themselves while it is open.
- **The removal row** (`RemovalRow`) keeps only hover and focus state; its trigger calls `crate::removal::open`, which
  asks the shell to open the dialog. It shares `row_frame` and `hover_updater` with the enhancement rows.
- **The panel** (`enhancements/options.rs`, `panel`) takes an `Enhancement` (a family plus model plus amount) and picks
  its body by family; Face Recovery's `faces_block` already closes the panel and opens a dialog from a button.
- **The model tray** (`enhancements/model_tray.rs`, `ModelTray`) takes an `Enhancement`, shows `model_options(family)`
  with `enhancement.model` chosen, and writes a choice with `enhancements::replace(path, enhancement.with_model(..))`.
- **The removal's model** lives in the mask store (`removal/store.rs`, `Kept.model`), not in the enhancement list. It is
  set from Settings' default in `Masks::set` the first time an image gets a mask and kept afterwards. The run observes
  the `Masks` entity, and face detection subscribes to its `Remasked` event, since both read the image's removal.

## Goals / Non-Goals

**Goals:**
- The removal row opens the same panel as every other row, built by the same code, so placement, dismissal, focus
  return and keyboard roving are inherited rather than re-implemented.
- One model tray for both subjects, so the removal's options look and behave exactly like the others' (descriptions,
  HD/SD pairing, the ⓘ markers).

**Non-Goals:**
- The add-enhancement menu, the dialog itself, Settings' Object Removal default and the analytics events are untouched.
- No mask-less Object Removal row: a row still exists only while the image carries a mask.

## Decisions

### 1. The panel and the tray take a subject, not an `Enhancement`

`options::panel` and `ModelTray` gain a small enum, for example:

```
enum Subject {
    Enhancement(Enhancement),   // the image's list entry, as today
    Removal(ModelChoice),       // the image's removal, at the model it runs
}
```

The subject answers the three things the tray and panel need: the family (for `model_options` and the title), the
chosen `ModelChoice`, and what choosing writes. For `Enhancement` choosing calls `enhancements::replace` as today; for
`Removal` it calls the new store function of decision 3. The panel's body match gains one arm,
`Subject::Removal(_) => vec![tray, separator(), mask_block(path, popover, cx)]`, and the title comes from
`presented(family)`, which already returns `OBJECT_REMOVAL` for `Family::ObjectRemoval`.

*Alternatives considered:* a second tray and panel for removal only, which would duplicate the grid, roving focus and
tooltips, and would drift from the others. Passing a boxed `Fn(ModelChoice)` callback into the tray instead of an enum
also works, but the panel needs to branch on the subject for its body anyway, and an enum keeps the "only place this
crate chooses options by family" comment true.

### 2. The removal row keeps a popover like the enhancement rows

`RemovalRowState` gains the `PopoverState`, the laid-out bounds and the popover subscription (redraw while it opens and
closes) that `RowState` has. Its trigger uses the same `toggle(popover, was_open, ..)` as `trigger_button` does, with
the same mouse-down and click handling, so a press on the row of an open panel closes it rather than reopening it.
Where the two rows' state would otherwise be copied, the shared part is lifted into a helper both use. The removal row
needs no scale, intensity or framing subscription.

The removal row draws `options::panel(path, Subject::Removal(kept.model), ..)` while the popover is open, so it reads
the model from `store::get(path)` on every frame, and the tray shows a switch at once.

### 3. Switching the model goes through the mask store

`Masks` gains `set_model(path, model) -> bool`: for a path with a mask it rebuilds the removal with `build(model,
&kept.mask)`, replaces `model`, `model_name` and `removal` (the mask and the coverage stay), and answers whether anything
changed. Choosing the current model, or a path with no mask, is no change. The free function `store::set_model(path,
model, cx)` emits `Remasked` and notifies on a change, exactly like `store::set`. So:

- the run re-evaluates (it observes `Masks`), and the run cache gives a new key because the removal operation differs;
- face detection re-detects on the new removed pixels (it subscribes to `Remasked`);
- the row's line updates (the sidebar observes `Masks`).

`Masks::set` is unchanged: it already keeps the model held for a path that has a mask, so Apply after a switch keeps
the switched model, and the first mask still takes Settings' default.

*Alternative considered:* moving the removal into the enhancement list as an entry. That would make the tray work with
no subject enum, but the removal is deliberately kept apart (it carries a mask, is first in the chain, has its own
menu behaviour and its own row), and moving it would touch the run, the export and face detection for no user-visible
gain.

### 4. The Mask block mirrors the Faces block

`mask_block(path, popover, cx)` reuses the Faces block's layout constants (heading, centred help at a 1.5 line height,
the full-width outline button). Its button is always enabled, since the row only exists while there is a mask. Pressing
it calls `popup::dismiss(popover, ..)` and then `crate::removal::open(path, cx)`, as `faces_block` does for Select
faces. The dialog's existing open path (the shell's `OpenRemoval` subscription) is unchanged. Its debug selectors
(`mask-block`, `edit-mask`) follow the Faces block's so the tests can find them.

### 5. Strings

The heading reuses the existing `removal.mask` ("Mask"), which the dialog already shows in all 14 locales. Two new keys
go under `removal:` in every locale in `crates/gui/locales` (14 files): `removal.maskHelp` ("You can create
silhouettes\nindicating objects to be removed.") and `removal.editMask` ("Edit mask"). The help text keeps the design's
line break, like the Faces help.

### Crates and dependencies

All the work is in `gui`: it is the GUI's own presentation and the per-image state it already owns. `opai` already
builds a removal for any published model (`VariantEntry::published`), so it needs nothing new, and `cli` has no Object
Removal surface. No `rust-sak` feature is involved (no infrastructure), and no new crate is introduced. The Kit layers
used are the ones the existing panel uses (base `PopoverState`, base `Toggle`/`ToggleGroup`, styled `Button`); nothing
drops to raw GPUI.

### Platforms

The panel is platform-independent GPUI code. It is verified with GPUI's test context on macOS, and by a screenshot of
the running app on macOS compared with screen 20a. Windows and Linux are not run by hand. No model session, memory
budget or execution provider is touched beyond the re-run a model switch starts, which follows the existing run path.

## Risks / Trade-offs

- [The removal row's click behaviour changes, so anyone used to one click opening the dialog now needs two.] → This is
  what screen 20a specifies. Edit mask is the first control under the tray, and the panel opens next to the row.
- [Lifting the shared row state could disturb the enhancement rows' popover behaviour.] → The existing row and panel
  tests (placement, close control, press outside, opening writes nothing) run unchanged against the enhancement rows,
  and the new removal-row tests repeat the open, close and no-write ones.
- [A switch to a model whose files are not installed starts a download as part of the run.] → The same is true of
  switching any other row's model; the run's existing install-and-progress path handles it.
- [`Subject` adds a branch to every tray render.] → It is one match on an enum of two arms; negligible.

## Migration Plan

None: there is no persisted state. Masks and their models live only while the image is open, and no settings key
changes.
