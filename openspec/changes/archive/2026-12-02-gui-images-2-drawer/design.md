## Context

Slice 1 (`gui-images-1-open`, archived) left the following in place:

- **`Files`** (`images/files.rs`) is a GPUI entity behind a global handle. It holds records, `current` and `picked`.
  Its writers `set_current`, `toggle_picked`, `pick_all` and `unpick_all` are implemented and unit-tested, but nothing
  calls them yet (`#[allow(dead_code)]`).
- **`Drawer`** (`drawer.rs`) is a `RenderOnce` that draws only its 48px header. `Availability` takes a `Live` table in
  which `fold` and `select_all` are `false`.
- **`Preview`** has a `drawer_open: bool` that is always `false`. The pane labels (`label_bottom`) and the drop
  region's bottom edge already read it.
- **`opening::place_notices(drawer_open)`** already computes the notice offset for both drawer states, but is only
  ever called with `false`.
- **Pixels go through `Backend::render(path, Rendition)`.** That runs the decoded cache (`Decoded::load_blocking`,
  which always keeps what it decodes), then the byte-bounded `Renditions` LRU, then `Arc<RenderImage>`.
  `Showing::follow` gives a view the one-step change.

The behavioural reference is `gui_tauri`'s `features/drawer/{Drawer,DrawerHeader,DrawerBody,DrawerItem}.tsx`,
`stores/drawer.ts` and the toaster's offset in `components/ui/sonner.tsx`. Its virtualizer spacers, `loading="lazy"`
and per-item zustand selectors are webview mechanisms and are not ported.

## Goals / Non-Goals

**Goals:**

- Screen 04, pixel for pixel against `gui_tauri`. This covers:
  - the slide;
  - the strip's padding, gap and square size;
  - the outline, the name bar and the overlaid checkbox;
  - the three-state Select all.
- One source of truth for "is the drawer unfolded". Four consumers read it: the drawer itself, the canvas's labels
  and drop region, and the notices.
- Several hundred open files cost what the visible thumbnails cost: in layout, in render requests and in decoded
  memory.

**Non-Goals:**

- The file options menu and anything that closes an image. This also means no portal or "menu counts as inside"
  handling yet (see D3).
- Scrolling the strip to bring the current image into view. `gui_tauri` does not do it.
- Persisting the fold state. `gui_tauri` does not persist it, and the window starts folded.

## Decisions

### D1. `DrawerState`: a small entity that owns `open`

The fold state is an entity behind a global handle, like `Files`, because it is read outside the drawer's subtree.
`Preview` reads it for the labels and drop region, and the notice placement must follow it. This is `gui_tauri`'s
reason for a store and not component state.

Its one writer is `set_open`, plus `toggle`. On every change it calls `opening::place_notices(open)`, so a notice
already on screen moves with the drawer. Kit's toaster re-reads `Theme.notification.margins` on each frame, as
sonner re-reads its offset. `Preview` observes it instead of holding its own `drawer_open`.

The automatic rules are one GPUI-free function, so they are unit-tested without a window:

```
fn follow_count(previous: usize, now: usize, open: bool) -> bool
// now != previous && now > 1  -> true
// now == 0                    -> false
// otherwise                   -> open
```

`DrawerState` observes `Files` and remembers the previous count. As in `gui_tauri`, the rule keys on the count and
not on the batch. A batch of files that are all already open leaves the count unchanged, so a folded drawer stays
folded. Any batch that adds a file reopens it. The zero rule is in place for the file options change, which brings
closing.

*Alternatives:*

- A field on `Files`. Refused: whether the strip is showing is not about what the window holds.
- Keeping `open` in the shell and threading it down. Refused: the toaster is not under the drawer, and this is the
  prop-threading slice 1 removed.

### D2. The slide uses Kit's `motion::transition` on the drawer's bottom offset

The drawer becomes a view entity, because it now holds a scroll handle and thumbnail state (D4). Its root is
absolutely positioned and `DRAWER_HEIGHT + DRAWER_BLEEDING` (176px) tall. Its `bottom` is animated between
`-DRAWER_HEIGHT` (folded) and `0` (unfolded). This is `gui_tauri`'s `translateY(128px)`, expressed as an offset,
because GPUI has no layout-free transform for a subtree.

The canvas is a sibling inset by 48px, so it is never resized. That is the requirement "the canvas is not resized",
and slice 1's shell test still asserts it. Clipping to the window hides the folded body.

The transition is Kit's base `motion::transition`:

- 300ms;
- `Easing::cubic_bezier(0.0, 0.0, 0.2, 1.0)`, which is Tailwind's `ease-out`;
- `ReducedMotion` set to jump, so under the system's reduce-motion preference the drawer moves in one step.

The labels and the notices change position at once, not with the slide. That matches `gui_tauri`, where the chips'
`bottom` and sonner's offset carry no transition.

*Alternatives:*

- GPUI's `with_animation` keyed on the state. Refused: it restarts from scratch on every change, so a fold during an
  unfold would jump. Kit's `transition` interpolates from the current value, and it applies reduced motion for us.
- Changing the drawer's height instead. Refused: that would re-lay out the strip every frame.

### D3. Click-away uses `on_mouse_down_out` on the drawer root

GPUI's `on_mouse_down_out` fires for a mouse-down whose position is outside the element's hitbox. That is
`gui_tauri`'s `pointerdown` on the document, tested against containment. It is a press and not a click, for the
reference's reason: a drag that starts on a thumbnail and drifts off must not fold the drawer. The handler is only
attached while the drawer is open, so a folded drawer costs nothing.

A drop over the canvas produces no mouse-down and leaves the drawer open. `follow_count` then unfolds it anyway,
which is the reference's sequence.

*Deferred:* in the file options change, a menu opened from a thumbnail is drawn `deferred`/`anchored`, outside the
drawer's hitbox. A press inside that menu would count as outside and fold the drawer. That change must either
anchor the menu so the press lands inside the drawer's hitbox, or suppress the fold while a drawer-owned menu is
open. It is noted here so the click-away rule is not rewritten blind.

### D4. The strip is Kit's `h_virtual_list`, and a thumbnail asks for pixels only when it is laid out

The body is styled as `gui_tauri`'s `drawer-strip`:

- 128px tall, `bg-secondary`, `px-4 py-3`, `gap-4`;
- one square item per file, `128 − 2·12 = 104px` wide;
- built with `gpui_kit::base::h_virtual_list`.

The list counts the gap in its item sizes and lays out only the items that intersect the viewport, plus one item of
overdraw. That is the requirement "only the thumbnails at or near the visible part", without the reference's
spacer arithmetic. The list's content extent is the sum of every item's size, so the scroll range covers files that
are not drawn.

The item side is measured from the strip's height inside its padding, as the reference's `ResizeObserver` does, so a
scrollbar that took space would shrink the square. Kit's base `Scrollbar::horizontal`, over the list's
`VirtualListScrollHandle`, is drawn over the content on every platform, so it takes no space and the square is 104px
everywhere.

**Thumbnail pixels.** The drawer view keeps `thumbnails: HashMap<String, Thumb>`, keyed by identity, where `Thumb` is
`Pending(Task<()>)`, `Ready(Arc<RenderImage>)` or `Failed`. The list's render callback asks for a rendition only
for the identities it is laying out, at `THUMBNAIL_BOUND = 384`, which is `gui_tauri`'s constant. That bound covers
a 104px cover-crop at 2x for every common aspect ratio, so a file that is never scrolled near is never decoded.

When the list's visible range moves on, pending tasks outside it are dropped. A blocking decode that is already
running finishes and lands in the rendition cache for next time. Landed entries (`Ready` and `Failed`) are kept only
for the laid-out items and `KEPT_AROUND = 8` either side of them. Further out they are let go, so the strip holds the
pixels near the view, not everything ever scrolled past, and the byte-bounded rendition cache stays the one limit on
thumbnail memory. Scrolling back asks again and is usually a rendition-cache hit. The map is also pruned to the open
identities when `Files` changes. `Showing` is not reused. Its point is keeping the old photograph while a new one decodes, but a
thumbnail never changes photograph: its image is fixed by its identity.

A record with no identity, or a failed render, draws the empty `surface-thumbnail` square with its name bar and
checkbox intact, as the reference does.

### D5. One thumbnail

All sizes and colours below are the reference's:

- **The photograph.** `img(ImageSource::Render(..)).object_fit(ObjectFit::Cover)` fills the square, uncropped, with
  `rounded-lg` and `surface-thumbnail` behind it. The thumbnail is drawn whole. Crop is not consulted, as the spec
  requires.
- **The button.** The square is built on Kit's base button primitive. It is named with the file name, focusable,
  and operated by click, Space or Enter. It calls `Files::set_current(index)`. The checkbox and the name bar are its
  siblings, not its children, as in the reference.
- **The current image.** The current thumbnail has a 3px `primary` outline outside its square. GPUI has no CSS
  outline, so it is an absolutely positioned 3px border inset by −3px. Kit's list masks content to its outer bounds,
  including padding, and the outline fits within the 12px and 16px padding, so it is not clipped. The outline
  costs the square no space, which is why the reference chose an outline over a border.
- **The name bar.** It is 22px at the bottom with `rounded-b-lg` and `px-1.5`. The name is 11px and truncated.
  - Current: `foreground/85` with `background` text.
  - Otherwise: `background/75` with `foreground` text.

  The bar does not take pointer events, except for its control, so presses along the bottom edge still choose the
  image. The control is the 24px ellipsis file-options trigger, drawn disabled with `menu.file.options` as its
  accessible name.
- **The checkbox.** It is 18px at `top-1 right-1`, named `drawer.selectImage`. While unpicked it is `white/70` border
  on `background/55`, and while picked it is `primary`. It calls `Files::toggle_picked(path)`. It is `ui::Checkbox`
  with two new builder options: `.size(px(18.0))` and `.overlay(true)` for the unpicked colours. That is step 2 of
  the config, the base primitive with the application's sizes and colours, rather than a second checkbox.

Every thumbnail observes nothing on its own. The drawer re-renders when `Files` changes, and only the items laid out
are rebuilt. That replaces the reference's per-item selectors and `memo`.

### D6. The header: live fold and three-state Select all

`Live` sets `fold` and `select_all` to `true`. `Availability` is unchanged, which is the point of slice 1's table.

- **Fold.** Shows `CHEVRONS_DOWN` with `drawer.hideImages` while open, and `CHEVRONS_UP` with `drawer.showImages`
  while folded. Calls `DrawerState::toggle`.
- **Select all.** Reads a `Selection` derived from `Files`: `None` (nothing open, or nothing picked), `Some` or `All`.
  It maps to `CheckboxState::{Unchecked, Indeterminate, Checked}`. The label is `drawer.unselectAll` when `All` and
  `drawer.selectAll` otherwise. On change it calls `unpick_all` when `All` and `pick_all` otherwise. It reads the
  state, not the value the checkbox reports, because Radix and Kit both report "check" from either of the first two
  states.

The `#[allow(dead_code)]` markers on `Files` and `Checkbox` that slice 1 left for this slice are removed.

### D7. Passing decodes for thumbnails

`Decoded` gains `load_passing_blocking`, which is `gui_tauri`'s re-derived:

- it serves a held `Picture` if there is one;
- otherwise it decodes without keeping the result.

`Backend::render` gains a `keep: Keep` argument (`Keep::Decoded | Keep::Passing`). The canvas and the miniature pass
`Decoded`, which is slice 1's behaviour, unchanged. Thumbnails pass `Passing`. Otherwise, scrolling past thirty RAWs
would evict the canvas's photograph from a decoded cache sized for a few entries.

Passing decodes skip the in-flight claim, so two passing reads of one file can decode twice. A thumbnail identity is
requested again only after it has been let go far from view (D4), and the rendition cache's own coalescing still
applies to `(identity, 384)`.

*Alternative:* inferring "passing" from a small bound. Refused: the miniature's bound (144 × scale) is small too,
and it must share the canvas's decode.

### D8. Where the work divides

Everything is in `gui`:

- the drawer state;
- the strip;
- the thumbnail requests;
- `Keep`.

`opai` already supplies decoding (`opai::image::load_blocking`), and the CLI draws nothing, so nothing here is shared
logic. **`rust-sak`:** not involved beyond what `opai` already uses. `memo` was ruled out for pixel caches in slice 1
(D4 there), and that ruling covers thumbnails too. **New crates:** none.

### D9. Passing decodes take turns

*Added after the manual RAW check.* With D7 alone, every laid-out thumbnail starts a full decode at once: a page of
about ten RAWs is ten whole photographs in memory side by side. Forty 8-megapixel DNGs peaked near 3 GB, and the
process kept about 2.4 GB afterwards. That level then held flat, so it was not a leak.

- The pipeline holds a counting gate of `PASSING_DECODES = 2` slots. A passing render takes a slot for its decode and
  reduction, and gives it back once the photograph is dropped. A rendition-cache hit takes no slot.
- `Native::render` hands the blocking work a weak token that the returned task keeps alive. A passing render whose
  token goes while it waits for a slot leaves the queue and decodes nothing, so a fling past hundreds of files does
  not queue hundreds of decodes behind the ones now in view. Nothing wakes a waiter when its token is dropped, so it
  checks again every 50ms (`RECHECK`). It gives its blocking-pool thread back within that time, not only once a slot
  comes free, and those threads are the ones the canvas's renders also use.
- `Keep::Decoded` renders (the canvas and the miniature) never wait on the gate.

*Manual run with the gate, `RECHECK` and `KEPT_AROUND` in place* (release build, macOS, Apple Silicon, 2026-12-02).
316 files were opened at once: 260 8-megapixel (3456 × 2304) DNGs and 56 JPEGs. Every DNG is a copy of one file with
a few unique bytes appended, so each has its own identity and is decoded on its own. The strip was flung to the
end, back to the start and to the end again.

| Point | `phys_footprint` |
|---|---|
| After opening all 316 | 725 MB |
| Peak during the first fling, while two RAW decodes ran | 1212 MB |
| Settled at the end | 1006 MB |
| After each later round trip | ~1000 MB |
| Peak for the whole run | 1212 MB |

The round trips did not raise the peak, so memory stays bounded. Without the gate, forty of the same kind of DNG had
peaked near 3 GB.

Making a RAW current and then resizing the window after the flings cost about 10 ms of CPU. A fresh decode of the same
kind of RAW cost about 780 ms. So the canvas's photograph was served from its held decode and was not decoded again.

*Alternative:* bounding the requests in the drawer. Refused: a dropped task does not stop a blocking decode that has
already started, so the drawer would start new decodes while the old ones still run.

## Slices

The `gui-images` series ports screens 04b and 04: opening images and the drawer.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-images-1-open` | rfd picker from Browse and Add images; drop on the canvas with the drop mark; unsupported-files notice; `Files` entity (records, current, selection rules); describe off the main thread; decode, reduce and `RenderImage` pipeline with a byte-bounded rendition cache; canvas side by side with pane labels and one-step change; navbar name, disabled file options, Dimensions and its hover; sidebar miniature; i18n | `gui-shell` series, `gui-setup` series (done) | done (archived 2026-12-02) |
| 2 | `gui-images-2-drawer` | Screen 04: `DrawerState` and its count rules; fold toggle live with the 300ms slide; fold on click-away and on reaching zero; windowed strip (`h_virtual_list`) of lazily rendered square thumbnails with passing decodes; current outline and inverted name bar; per-file checkbox; disabled per-file options; click to make current; three-state Select all and Unselect all; labels, drop region and notices tracking the unfolded drawer | 1 | **current** |
| 3 | `gui-images-3-compare` | Full and Split comparisons, the comparison control live, and the choice persisted in the GUI settings file | 1 | pending |

Outside this series, each in its own later change:

- the Autopilot run;
- the file options menus with close, close all and reveal, which also make the fold-at-zero rule reachable and must
  handle D3's menu-inside-drawer case;
- zoom and pan;
- Crop/Rotate;
- the particle background.

## Validation

This slice is verified on macOS (Apple Silicon) only.

- **GPUI tests** cover:
  - the fold toggle in both directions, with its name and icon;
  - the canvas keeping its bounds;
  - `follow_count` in each case: second image, single image, re-unfold after a fold, an all-duplicate batch, zero;
  - click-away from the canvas and the sidebar;
  - a click inside the strip not folding;
  - one thumbnail per file in order, named by file name;
  - the current outline moving;
  - a click making a thumbnail current while leaving the selection and order unchanged;
  - the checkbox toggling one file;
  - Select all in its three states;
  - the labels at 138px;
  - a notice moving when the drawer unfolds.
- **A windowing test** opens 500 scripted records and asserts two things: only a handful of thumbnails are laid out
  and requested from the scripted backend, and scrolling to the end requests the last one.
- **A pure test** covers the passing read: it is served from a held decode, and it keeps nothing it decoded itself.
- **By hand:** the slide and reduced motion. The window with seven files, unfolded, is screenshotted against
  `gui_tauri` and against screen 04.

Windows and Linux are built in CI only. Their inset scrollbar shrinking the square and their pointer behaviour are
untested. No execution provider is involved: decoding is CPU only.

## Risks / Trade-offs

- [Kit's list overdraws only one item, where the reference overscans four, so a fast fling can show empty
  `surface-thumbnail` squares until their pixels land.] → Layout in GPUI is synchronous, so there is no mounting gap,
  only pending pixels, which is also what `loading="lazy"` shows. If it looks worse, request pixels for a few
  identities past each end of the visible range, without laying them out.
- [Many distinct 384px renditions compete with the canvas's renditions in the byte-bounded cache.] → Each is about
  0.6 MB, and the views hold their own `Arc`s, so an eviction never blanks what is on screen. The strip lets go of
  its `Arc`s beyond `KEPT_AROUND` (D4), so evicted renditions still leave the atlas (slice 1, D4). Scrolling back
  past an evicted one decodes it again, through the passing gate.
- [`on_mouse_down_out` treats any deferred overlay as outside.] → No overlay inside the drawer exists in this slice.
  D3 records what the file options change must do.
- [Animating `bottom` re-lays out the drawer subtree for 300ms.] → The canvas is a sibling and does not re-lay out,
  and the strip's virtual list lays out only visible items. If profiling shows jank, the fallback is to paint the
  drawer at a translated origin with a custom element.
- [Three requirements are only partly met until later changes (proposal, Capabilities).] → Each one names the change
  that completes it, and `gui_tauri` meets them in full until `gui` reaches parity.
