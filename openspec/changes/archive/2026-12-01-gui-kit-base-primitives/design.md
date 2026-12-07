## Context

See proposal.md, "Why", for the motivation. Current state:

- `crates/gui/src/ui/` holds the app-styled controls. `Button` wraps `component::Button`, and the separator is
  `component::Separator`. `Switch`, `Checkbox`, `Slider`, `Progress` and `SegmentedControl` are `div`s with hand-set
  roles. They handle clicks only: there is no focus, no keyboard input and no dragging.
- Their call sites are `sidebar.rs` (the Autopilot switch), `drawer.rs` (the select-all checkbox, the comparison
  segmented control and the zoom slider) and `setup/dialog.rs` (the row and overall progress bars).
- The setup and failure dialogs are an overlay that `Shell` draws (`setup/dialog.rs::overlay`). `Shell`'s
  `dialog_focus` handle keeps keys away from what is behind it. Kit's `component::Dialog` was rejected because it is
  opened and closed imperatively and brings a surface of its own.
- `gpui_kit::base` re-exports `gpui-base` 0.11.0. Its crate doc says: "Primitives deliberately avoid presentation
  styles. Layout, positioning, colors, sizing, and motion belong to applications." Kit's own styled `Switch`,
  `Checkbox` and others are built from these primitives, and their fixed sizes are added at that styled layer.

## Goals / Non-Goals

**Goals:**

- Every control in `ui/` sits on a Kit component: styled where that can match, base where the styled one cannot. It
  is raw GPUI only where neither can match, and the reason is recorded.
- No visible difference from today's controls, which already match `gui_tauri`. Each switch-over is judged by
  screenshot.
- The call sites keep their builder API, except for the slider (D4) and the progress bar's constructor, which gains
  an id (D2).
- The order of preference is recorded in `openspec/config.yaml`.

**Non-Goals:**

- Wiring the zoom slider to the zoom. It stays disabled, as `gui-shell` says while no image is open.
- New controls, new screens, or any change to the dialogs' content.
- Restyling `ui::Button`. It already follows the first step of the order.
- The navbar's drag strip as opposed to Kit's `TitleBar`. It is a layout region, not a control, and is left for a
  later look.

## Decisions

### D1. The order of preference, written into the config

1. A Kit styled component (`gpui_kit::component`), customised through its variants and `Styled` refinements.
2. Otherwise, a Kit base primitive (`gpui_kit::base`), with every size and colour set by the application.
3. Otherwise, raw GPUI. The change that does this states which component and which primitive it tried, and what
   they could not reproduce.

The "GUI rewrite" section of `openspec/config.yaml` gets this list in place of the single sentence "Use raw GPUI
only where GPUI-Kit does not cover a need", which is now in its context header. Earlier designs read that sentence
as referring to the styled layer only.

*Alternative:* write the order in this design only. Rejected: the next change that adds a control would not see it.

### D2. Each `ui::` wrapper keeps its API and changes what it builds

The modules stay where they are and keep their names. Inside, each one builds the base primitive instead of a `div`
and passes it the same constants (`TRACK_WIDTH`, `THUMB`, `THUMB_TRAVEL`, and so on) through `Styled` and the
primitives' state styles (`.styles(|s| s.checked(..).disabled(..))`):

| Wrapper | Built from | Notes |
|---|---|---|
| `Switch` | `base::Switch` > `SwitchTrack` > `SwitchThumb` | We place the thumb ourselves: `checked(\|s\| s.ml(THUMB_TRAVEL))`. `on_color`/`off_color` become the track's checked/unchecked styles. |
| `Checkbox` | `base::Checkbox` > `CheckboxIndicator` | `CheckState` maps onto `CheckboxState`, including `Indeterminate` (dash on the bare box). |
| `Slider` | `base::Slider` + `SliderState` | See D4. |
| `Progress` | `base::Progress` | Keeps `.height()` and `.track()`. Gains the `ProgressIndicator` role and its 0-100 value from the primitive. `Progress::new` now takes an `ElementId` first, which `base::Progress::new` requires; both call sites in `setup/dialog.rs` pass one. |
| `SegmentedControl` | `base::ToggleGroup` of `base::Toggle` | The selected item uses `pressed(\|s\| ..)` to get `input` on the `secondary` tray. The others use `muted-foreground`. Disabled fades the items, not the tray. |

Roles, toggled states and disabled handling now come from the primitive, not from our hand-set `.role(..)` calls,
which are removed.

*Alternative:* `component::Switch` and the rest with refinements. Rejected: each one fixes its track and thumb sizes
inside `render` (for example the switch's `match self.size`), and refinements reach only the outer wrapper.

### D3. Keyboard focus comes with the primitives, and the focus ring follows the reference

The primitives track focus and take part in the Tab order, so the switch, the checkbox and the segmented control
become reachable from the keyboard, as their Radix counterparts in `gui_tauri` are. shadcn draws
`focus-visible:ring-[3px] ring-ring/50` around a focused control. Each wrapper draws that ring on keyboard focus
only. It never appears after a click.

Disabled controls take no tab stop, which is the primitive's own rule.

### D4. The slider becomes stateful

`base::Slider::new(&Entity<SliderState>)` reads its value from an entity. `ui::Slider` follows: the drawer creates
an `Entity<SliderState>` once, with `min`/`max`/`step`/`default_value` set from `ZOOM`, and passes it in on each
render. The track (`h-1.5 muted`), the range (`primary`) and the thumb (`size-4`, white, `primary` border) are styled
on `SliderTrack`, `SliderIndicator` and `SliderThumb`. The slider stays disabled, so dragging has no visible effect
yet. It is there for the zoom change to wire up.

*Alternative:* keep a stateless value-and-range API by building the state inside `ui::Slider`. Rejected: the state
would be rebuilt on every render and dragging would not survive.

### D5. The setup dialog: `base::Dialog` if it matches, otherwise the current overlay

The trial uses `base::Dialog` with:

- `open(status.shows_dialog())`, so it opens and closes from the status and has no flag of its own (the objection
  `gui-setup-1-progress`'s D4 raised to Kit's styled dialog);
- `close_on_escape(false)` and `close_on_backdrop_press(false)`;
- our card as its content, with the backdrop styled `black/50`.

It is accepted only if all of these hold:

- the overlay colour and the card's position match `gui_tauri`, and there is no motion beyond the reference's 200ms
  `fade-in-0`, which the backdrop and the card keep;
- a click on the Autopilot switch behind it still does nothing;
- Escape does nothing;
- the window does not drag while the dialog is up, as in `gui_tauri`, where Radix's overlay covers the header's
  `data-tauri-drag-region`.

**Outcome: accepted.** Every check holds: the progress and failure dialogs are pixel-identical to the previous overlay
by screenshot, and the `app.rs` dialog tests pass. It also brings what the overlay lacked once the controls became tab
stops: a focus trap. With the overlay, Tab reached the Autopilot switch behind the dialog and Space toggled it.

`Shell::dialog_focus` stays. `base::Dialog::new` makes a new focus handle on every render unless one is passed in, and
the setter for that (`focus_handle`) is `#[doc(hidden)]`; the dialog also does not focus itself when it opens. So the
shell keeps the handle, passes it to the dialog, focuses it when the status shows the dialog, and releases it when the
dialog goes, as Radix gives focus back on close. Without that release, focus stayed on a handle that is no longer drawn
and no key, Tab included, reached the window.

### D6. One control at a time, behind its tests

Each control is switched over in its own task. Its existing GPUI tests (a click reports a value, a disabled control
reports nothing) stay unchanged and must pass. Each task adds a Tab-reachability test where D3 applies. The views'
`debug_bounds` assertions, such as the switch's position behind the dialog, catch geometry drift.

## Division across crates

`gui` only. These are presentation primitives, so nothing belongs in `opai`, and `cli` is not involved.

## rust-sak and dependencies

No `rust-sak` feature is used; this is not infrastructure. No crate is added: `gpui_kit::base` is already a
dependency through `gpui-kit = "=0.11.0"`.

## Platforms

Screenshots are compared on macOS. Windows and Linux are not checked by hand in this change. The primitives are
platform-neutral and the sizes are set explicitly, so the GPUI tests are the cover there. No execution provider is
involved.

## Risks / Trade-offs

- [A primitive's state styles may conflict with our constants, for example a disabled style the primitive applies
  first.] → Instance styles take priority in `gpui-base`'s `resolve_style`. If a control still cannot match, it stays
  raw under D1 step 3, with the reason written down.
- [The keyboard focus ring is a visible addition compared with today's `gui`.] → It matches `gui_tauri`, which
  already shows it, so this closes a parity gap rather than opening one. It is checked against the reference with Tab.
- [`base::Dialog` may have motion or a surface that cannot be removed.] → D5's fallback: the overlay stays.
- [Changing the slider's API touches `drawer.rs`.] → It is the only call site, and the change is confined to how the
  state is created.

## Verification (task 4.2)

On macOS, screenshots of the new build were diffed pixel by pixel against the build before this change, whose controls
earlier changes matched to `gui_tauri`: the empty frame, the Autopilot switch on and off, and the `progress` and
`failure` setup scripts are identical (the progress capture differs only in a download bar the script was still moving).
The focus ring was compared against the running `gui_tauri`: Tab to the Autopilot switch draws the same 3pt band in the
same colour around the same track, and a click draws none.

Gap left open: the checkbox's and the segmented control's rings cannot be seen in either application yet, since both
controls are disabled, and so take no tab stop, until an image is open. They use the switch's ring helper and are
covered by their Tab tests; the change that enables them checks them by screenshot.

## Hand-off to later changes

This change is archived before these controls are enabled, so what it leaves open is listed here, and in the code,
for the changes that enable them to pick up:

- **The change that opens images** (which enables the select-all checkbox and the preview comparison): add a task to
  compare the checkbox's and the segmented control's keyboard focus rings with `gui_tauri` by screenshot, with Tab and
  with a click.
- **The zoom change** (which enables the slider): `ui::Slider` does not pass a focus handle to `base::Slider::track_focus`,
  so even enabled it is not a tab stop and takes no arrow keys, while the reference's Radix slider is. Add a task to
  track a focus handle as the other controls do (`ui::focus_handle`), draw the reference's thumb ring
  (`focus-visible:ring-4 ring-ring/50`) on keyboard focus next to `hover:ring-4` and the value bubble, and add a
  Tab-reachability test.

## Slices

Single change, not part of a series.
