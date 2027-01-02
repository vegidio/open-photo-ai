## 1. Drawer state

- [x] 1.1 Add `DrawerState` per D1. It is an entity behind a global handle, starts folded, and has `set_open` and
  `toggle`. Each change calls `opening::place_notices(open)`. Add the GPUI-free `follow_count(previous, now, open)`
  and have the entity observe `Files` with the previous count. Register it in `images::init` and `test_init`. Verify:
  unit tests for `follow_count` covering:
  - one to two unfolds;
  - one image into an empty window stays folded;
  - a further batch after a fold unfolds again;
  - an all-duplicate batch leaves a fold alone;
  - zero folds.
- [x] 1.2 Have `Preview` observe `DrawerState` in place of its `drawer_open` field, for the labels and the drop
  region. Verify: a GPUI test checks that unfolding moves the labels to 138px above the bottom edge and moves the drop
  region's bottom to the drawer's top, and that a notice raised while folded moves above the body when the drawer
  unfolds.

## 2. Pixels for thumbnails

- [x] 2.1 Add `Decoded::load_passing_blocking` and a `Keep::{Decoded, Passing}` argument on `Backend::render`, used
  by `Native` and the scripted backend, per D7. The canvas and the miniature pass `Keep::Decoded`. Verify:
  - a pure test checks that a passing read is served from a held decode and keeps nothing it decoded itself;
  - the existing pipeline and view tests still pass.

- [x] 2.2 Bound passing decodes per D9: a two-slot gate in the pipeline, and a passing render whose task was dropped
  while it queued decodes nothing. Verify:
  - a pure test checks that no more than the limit hold a slot at once;
  - a pure test checks that a render no longer wanted returns nothing and gives its slot back;
  - the RAW memory run in 6.2 is repeated, with a lower peak than without the gate.

## 3. The drawer

- [x] 3.1 Make `Drawer` a view entity: the 176px root, with `bottom` animated between −128px and 0 by Kit's
  `motion::transition`. It uses 300ms and `cubic_bezier(0, 0, 0.2, 1)`, and jumps under reduced motion (D2). Add
  `on_mouse_down_out` while open, which folds the drawer (D3). Verify GPUI tests:
  - the canvas's bounds are unchanged by unfolding and folding;
  - after the transition the body is above the header when unfolded and below the window's edge when folded;
  - a press on the canvas or the sidebar folds the drawer;
  - a press on the header or the strip does not.
- [x] 3.2 Make the fold toggle and Select all live per D6. Set `Live { fold: true, select_all: true, .. }`, give the
  toggle its icon and name per state, and add the three-state `Selection` with the Unselect all label and the
  pick-all/unpick-all rule. Remove the slice-1 `dead_code` allowances on `Files` and `Checkbox`. Verify:
  - the updated `Availability` tests pass;
  - GPUI tests check that the toggle unfolds and folds, with its accessible name following;
  - GPUI tests check that Select all reports none, some and all, and that operating it from some picks every file
    and from all picks none.
- [x] 3.3 Build the strip per D4 with Kit's base `h_virtual_list` and `Scrollbar::horizontal`:
  - `bg-secondary`, `px-4 py-3`, `gap-4`;
  - square items sized from the measured height;
  - one item per record in order, keyed by path.

  Verify GPUI tests:
  - seven records draw seven items in opening order;
  - 500 scripted records lay out only the items in view, with a scroll extent covering all 500;
  - scrolling to the end lays out the last item.
- [x] 3.4 Request thumbnail pixels lazily per D4, at `THUMBNAIL_BOUND = 384` with `Keep::Passing`. Requests are
  issued only for laid-out identities. Pending tasks are dropped when an identity leaves the visible range, and the map
  is pruned when `Files` changes. Verify with the scripted backend:
  - with 500 records, only the visible identities are requested;
  - scrolling requests the newly visible ones;
  - a far-off identity is never requested;
  - a failed or identity-less record leaves the surface square drawn.

## 4. One thumbnail

- [x] 4.1 Add `ui::Checkbox::size` and `::overlay` (18px; `white/70` border on `background/55` while unpicked), per
  D5. Verify: the existing checkbox tests still pass, and a test checks the overlay box's bounds are 18px.
- [x] 4.2 Draw the thumbnail per D5:
  - a base-button square named with the file name, holding the photograph with `ObjectFit::Cover` on
    `surface-thumbnail`, uncropped;
  - the 3px primary outline outside the square when current;
  - the 22px name bar, inverted when current, which does not take pointer events apart from its control;
  - the disabled ellipsis trigger named `menu.file.options`;
  - the overlaid checkbox named `drawer.selectImage`.

  Verify GPUI tests:
  - exactly one item carries the outline, and it moves when the current image changes;
  - clicking a thumbnail, including on its name bar, makes it current and leaves the order and the picks unchanged;
  - the checkbox picks and unpicks only its own file;
  - the canvas, navbar and miniature follow the new current image.
- [x] 4.3 Make the strip reachable by keyboard: Tab reaches each thumbnail and then its checkbox, and Space or Enter
  on a thumbnail makes it current. Verify: GPUI tests using `test_tab` and `test_press`.

## 5. Strings

- [x] 5.1 Add `drawer.unselectAll` and `drawer.selectImage` (`%{name}`) to all fourteen `crates/gui/locales/*.yml`.
  Copy each from `gui_tauri`'s catalogue for that language, converting `{{name}}` to `%{name}`. Verify: the
  locale-completeness test passes.

## 6. Verification

- [x] 6.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p gui`.
  Verify: all three are clean.
- [x] 6.2 Manual macOS run of a release build:
  - Open seven files and check that the drawer unfolds and slides as `gui_tauri`'s does.
  - Fold it, open the same files again, and check that it stays folded.
  - Open a new file and check that it unfolds.
  - Click the canvas and check that it folds.
  - Turn on reduced motion and check that the drawer moves in one step.
  - Open a folder of 300+ images including RAWs, scroll the strip, and check that memory stays bounded and the
    canvas's photograph is not re-decoded.

  Verify: screenshots of the unfolded window match `gui_tauri` and screen 04 of the design, apart from the parity gaps
  named in the proposal.
