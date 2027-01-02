## Context

See proposal.md for why. The six fixes are independent: none relies on another, and each touches one area of
`crates/gui`. All six stay in `gui`; nothing moves to `opai` or `cli`, because none of it is logic another front end
would share. No `rust-sak` feature is involved and no crate is added. The GPUI-Kit pin (`gpui-kit =0.11.0`, and the
`gpui-pre 0.3.14` it pins) is unchanged.

Two GPUI behaviours, confirmed by reading the pinned sources, cause two of the visual problems:

- `Styled::grid_cols(n)` is `repeat(n, minmax(0, 1fr))` (`gpui-pre` `taffy.rs`, `to_grid_repeat`): equal columns.
  Inside a card that shrinks to fit, each column grows to the widest cell in either column.
- `ContentMask` is a rectangle only (`gpui-pre` `window.rs`). `overflow_hidden()` on a `rounded_full()` element clips
  its children to the element's bounds, not to its rounded corners.

## Goals / Non-Goals

**Goals:**

- Make each fix with the control the code already uses, without new Kit components or raw-GPUI rewrites.
- Make the select-all label part of the checkbox for accessibility, as `<label htmlFor>` makes it in `gui_tauri`, not
  only clickable.

**Non-Goals:**

- Any other ✕/close control. The remove control's inverted emphasis applies to the enhancement rows only. Kit's
  `ButtonVariant::Secondary` and the app theme stay as they are.
- Animating anything else the drawer moves. The notices already follow it through the theme's notification margin.
- Labelling the drawer's per-thumbnail checkboxes. They use the same wrapper without a label and keep drawing as they
  do now.

## Decisions

### 1. Page order: reorder the `PAGES` table

`settings/pages.rs` holds the one table the nav, the header and Reset to defaults all read, so swapping its last two
rows is the whole fix. The settings tests that open a page by its index (`show(3, …)` for Export, and Storage as
the last page) change with it. They read the index from `PAGES` by `PageId` and do not hard-code it again, so the next
reorder does not repeat this. `PageId` and its variant order are untouched: nothing reads them as positions.

### 2. Dimensions comparison: content-sized columns

In `navbar.rs`, replace `.grid_cols(2)` with `.grid_cols_max_content(2)` (`minmax(0, max-content)`), and give each
label cell `.min_w(px(56.0))`. Together they reproduce the reference's `grid-cols-[minmax(56px,auto)_auto]`: the label
column is as wide as its widest label but never under 56px, and the value column is as wide as its widest value. The
card's width then follows from the content, as Tailwind's `w-auto` does.

*Alternative considered:* a flex row per entry with a fixed label width. Rejected: a fixed width either truncates a
longer translated label or leaves the gap the bug is about. The grid sizes both columns from every row at once, as the
reference does.

### 3. Remove control: swap the two backgrounds on this button only

`remove_button` in `enhancements/row.rs` builds a `Button` with `ButtonVariant::Secondary` and `.bg(theme.input)`, so it
rests at `input` and Kit's secondary hover darkens it to about the `secondary` the hovered row is drawn in. Instead, the
button rests at the row's own `secondary` and takes `input` while the pointer is over it. This goes through
`Button`'s `Styled` refinements, a `.hover_bg(input)` over a `.bg(secondary)`, and not through a new variant or
a theme token. The change then cannot reach any other secondary button. The glyph colour stays `foreground` in both
states.

The open-panel case does not change. An open row is drawn as a hovered one (`secondary`), so at rest the control
blends into it the same way.

*Alternative considered:* a transparent background at rest. Rejected by the user in favour of the explicit swap. The
swap also keeps the control's footprint drawn in the row's colour, so it does not depend on the row's hover colour
staying `secondary`.

To verify: Kit's hover refinement must win over the variant's own hovered background. If `Button` applies its variant
hover after the caller's refinement, the fallback is the `BaseButton` primitive with the app's own sizes, colours and
hover, which `trigger_button` in the same file already uses.

### 4. Slider: round the range fill's start

In `ui/slider.rs`, give the primary range `.rounded_l_full()`. The track keeps `rounded_full()`, and `overflow_hidden()`
stays to keep the fill inside the track's bounds. The fill's right end is not rounded. It is covered by the thumb,
which the slider keeps inside the track at every value, as Radix's range is drawn under its thumb. Every slider in the
app is this one component (the drawer's Zoom, the Export page's quality, the options panels' Intensity, the Crop dialog's), so one edit
fixes them all.

*Alternative considered:* `rounded_full()` on the fill. Equivalent at most values. Rejected because at small values
the fill is narrower than it is tall and would draw as a pill in the middle of the track's rounded end, not filling
it.

### 5. Select all: the label as the checkbox's own content

Kit's base `Checkbox` is a `ParentElement`, and its root takes the press, focus and Space for everything inside it,
with text children as its accessible name. That makes it the counterpart of `<label htmlFor>`, and it is step 2 of
the Kit preference order (the base primitive), not a click handler bolted onto a `div`.

The app's `ui::Checkbox` wrapper today styles the base `Checkbox`'s root as the 16px box. With a label, it changes
shape:

- Without a label (the thumbnails' checkboxes, every other caller) it is unchanged: the root is the box.
- With a label, set through a new `.content(...)` or `.text(...)` builder (the name is decided in implementation), the
  root is the row. The drawer gives it `flex items-center gap-2 h-8 px-2 text-[13px] rounded-md`, the reference
  label's own classes, so the hit area is the whole label box as in `gui_tauri`. The 16px box is an inner element, its
  checked fill and border taken from the known `CheckboxState` and not from the root's `checked` style.
- The focus ring stays on the box, not the row, as the reference rings the Radix button and not the `<label>`.
- Disabled: the base primitive ignores presses, and the row fades as `has-[:disabled]:opacity-50` does. The drawer's
  extra opacity on the row is dropped, so the fade is not applied twice.

The drawer's `select_all` then passes its label to the checkbox and drops the sibling text `div`. The
`drawer-select-all` debug selector moves to the checkbox root, so the existing test still finds the box at
`left + 16px` and a new test presses the label's text.

*Alternative considered:* an `.id()` and `.on_click` on the row `div`, with the checkbox's own press stopped from
propagating. Rejected by the user: it gives the hit area but not the accessible association, and it needs a guard
against toggling twice that the primitive makes unnecessary.

### 6. Pane labels: the drawer's transition, keyed in the preview

In `drawer/mod.rs`, `slide()` (300ms, `cubic-bezier(0, 0, 0.2, 1)`, `ReducedMotion::Finish`) becomes `pub(crate)` and is
the one definition of the drawer's motion. In `preview/mod.rs`, the label's bottom offset goes through Kit's
`transition("preview-label-bottom", label_bottom(drawer_open), slide(), window, cx)`. The drawer's own offset goes
through the same call. Both start on the same frame, when `DrawerState` changes, run the same curve and reach the
target together. Kit's transition carries on from the value it is at, so a fold during an unfold turns the labels back
with the drawer.

`label_bottom(drawer_open)` stays the pure target and keeps its unit test. The new code only interpolates towards it.

*Alternative considered:* read the drawer's own animated value. Rejected: that value lives in the drawer's keyed
state in another view, and reading it across views would need a shared entity updated on every frame. Two
transitions with one definition and one trigger stay in step without the coupling.

### 7. Dialogs inside the overlay are not cached views (found during verification)

The Settings and Crop/Rotate dialogs were drawn as cached views inside the modal overlay, which GPUI draws as a
deferred draw. In `gpui-pre 0.3.14` a deferred draw is laid out after its re-rendering parent has stopped forcing the
cached views inside it to redraw. So, after frames in which the modal layer and its overlay were reused, a cached
dialog replays a range saved in an older frame. Mostly that draws stale output; when the range no longer fits the
previous frame, `Scene` panics (`range end index out of range`, or `unbalanced scene layers`). A diagnostic build of
`gpui-pre`, which checked every reused range against the frame it was recorded in, named the Settings dialog.

Both dialogs are drawn uncached. The modal layer around them stays cached, and it is what keeps the canvas's particle
frames from redrawing a dialog, the reason the inner cache was added. A test asserts the Settings dialog is rebuilt
every time the modal layer is. The bug is reported to GPUI-Kit (longbridge/gpui-kit#4350); caching can come back when a fixed GPUI is pinned,
through its own Kit-upgrade change.

## Risks / Trade-offs

- [`Preview` is drawn as a cached view, so a transition inside it might not redraw on every frame] → Kit's
  `transition` calls `window.request_animation_frame()` while it runs (`gpui-base` `motion/sequence.rs`), which redraws
  the view being drawn. Confirm in the running app that the labels animate. If they do not, notify `Preview` from the
  drawer's slide for its duration.
- [The two transitions might drift a frame apart] → Both are driven by the same `DrawerState` change, read in the same
  frame. A one-frame difference over 300ms is not visible. Check by eye side by side, not by a test.
- [Kit's `Button` hover might not take a caller's `.hover` refinement over its variant's own] → Checked first in
  implementation. The fallback is `BaseButton` (decision 3).
- [Reshaping `ui::Checkbox` might change the thumbnails' checkboxes] → The unlabelled path is left as it is, and the
  existing checkbox and strip tests guard it.
- Three of the six fixes (1, 3, 6) deliberately differ from `gui_tauri`. They are recorded in the `gui-settings`,
  `gui-enhance` and `gui-shell` delta specs, so the next parity comparison treats them as intended.

## Validation

macOS is the platform the side-by-side screenshots are taken on, as the project's GUI verification is. Every change is
platform-independent GPUI layout, styling and motion. Windows and Linux are untested in this change but share every
code path. No execution provider is involved.
