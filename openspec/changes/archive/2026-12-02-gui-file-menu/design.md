## Context

See proposal.md for why. What exists in `gui` today:

- **`images/files.rs`** holds the window's `Files` entity: the records in order, the current index and the picked
  paths. It has `admit`, `set_current`, `toggle_picked`, `pick_all` and `unpick_all`, and nothing that removes an
  image.
- **Two things already follow the image count:**
  - `drawer/state.rs` folds the drawer when the count reaches zero;
  - `preview.rs` resets the divider when `Files` has no images (`divider_after`).

  Both observe `Files`, so they work for free once something can lower the count.
- **`navbar::file_options_button`** is the trigger both places draw: a Ghost `IconSm` button the size of the 15px
  glyph, labelled `menu.file.options`, currently `.disabled(true)`.
  - The thumbnail's copy sits in a `block_mouse_except_scroll` wrapper, so pressing it does not choose the image.
- **The drawer folds on `on_mouse_down_out`**: any press outside its own bounds.
- **`settings::general::show_logs_at`** is the guarded reveal pattern. It checks the path exists, calls
  `cx.reveal_path`, and otherwise logs and shows a notice through `rows::notify_failure`. GPUI's `reveal_path`
  reports no failure of its own.
- **`ui/select.rs`** is the precedent for menus. Kit's styled `Select` could not match the reference's colours and
  sizes, so the menu is drawn by the application over Kit's base primitive.
- **The reference** is `gui_tauri`'s `features/files/FileOptionsMenu.tsx`:
  - one component used at both call sites, parameterised only by its anchor;
  - `FILE_MENU_GLYPH` is 15 and `FILE_MENU_GAP` is 16;
  - shadcn's `DropdownMenuContent` with `min-w-[8rem]`, 13px items and a `-mx-1 my-1 h-px bg-border` separator;
  - `modal={false}`, and the menu closes before the action runs.

## Goals / Non-Goals

**Goals:**
- One menu drawn by one function and offered at two anchors, matching `gui_tauri` and screens 09 and 09b.
- `Files::close` and `Files::close_all` with the spec's rules for the current image and the selection, tested as
  pure state.
- A reveal guarded by both the entitlement (only open images) and existence.

**Non-Goals:**
- Keyboard shortcuts for closing images. Neither the reference nor the design has any.
- A confirmation before *Close all images*. The reference asks none.
- Forgetting zoom and position on close. That is slice 2.

## Decisions

### D1. Build the menu on Kit's base popover and positioner, with items drawn by the application

**Kit's styled `DropdownMenu` and `PopupMenu` are tried first.** They are shadcn-modelled and give items,
separators, focus and dismissal. But `DropdownMenu` places its popover only by a corner `Anchor` of the trigger.
That cannot express either placement:
- the navbar's menu is centred below its trigger;
- the thumbnail's menu has its lower leading corner set a gap past the trigger's upper trailing corner.

**If the styled component cannot place or size the menu, as is expected, use step 2:**
- Kit's base `PopoverState` with its `Positioner`. `PopoverState` owns the open state, focus capture and
  restoration, and Escape. The base `Popover` element was tried too, but it has the same corner-plus-one-offset
  placement: reaching the thumbnail's corner needs a margin "nudge" inside its box, and that box occludes, so it
  would cover the thumbnail's checkbox while the menu is open. The surface is therefore drawn here, inside a
  `deferred` `Positioner`:
  - the navbar's menu uses `Positioner::side(trigger)` with `Placement` below, `Align::Center` and offset
    `FILE_MENU_GAP * 2`. The doubling is the reference's: half the gap is spent inside the 48px bar;
  - the thumbnail's menu uses `Positioner::corner(Anchor::BottomLeft, point)`. The point is the trigger's top-right
    corner moved `FILE_MENU_GAP` right and `FILE_MENU_GAP` up, computed from the trigger's laid-out bounds;
- items drawn here: `popover` background, 1px `border`, `rounded-md`, `p-1`, `min-w-32`;
- each item 13px text with `px-2 py-1.5`, `rounded-sm`, and the `accent` background on hover and keyboard highlight;
- the separator is `-mx-1 my-1 h-px border`.

The positioner keeps the menu inside the window, which is the reference's collision boundary. The change records
which of the two layers it ended on and why, as the project's GUI rules require.

*Alternative considered:* raw GPUI with `deferred(anchored())`. It is rejected because step 2 exists and brings
focus, Escape and outside-press dismissal.

### D2. One `FileMenu` element and one `MenuAnchor` enum

`file_menu.rs`, beside `navbar.rs`, exposes:
- a `file_menu(id, record, anchor)` that draws the trigger;
- a `MenuAnchor::{Navbar, Thumbnail}` that picks the placement in D1.

The items, their order, the separator and the platform label are written once, so the two copies cannot drift
apart. This is the reference's reason for one component.

The menu captures the record's **path** when it opens, not an index:
- a thumbnail's menu acts on its own image even if the current image changes while it is open;
- an index would shift when another image closes.

### D3. Close first, then act

Each item's handler:
1. sets the menu's open state to false;
2. then updates `Files`.

*Close image* unmounts the thumbnail the menu hangs from, and *Close all images* unmounts the whole strip. Closing
the menu first means no focus is handed back into a subtree that has gone, which is the reference's reason in
`act()`.

### D4. `Files::close(path)` and `Files::close_all()`

`close(path)`:
1. Find the index. An unknown path does nothing.
2. Remove the record and remove the path from `picked`.
3. Set the current index with a pure `current_after_closing(removed, current, remaining)`, the reference's rule:

| Case | Current afterwards |
|---|---|
| no images remain | 0 |
| `removed < current` | `current - 1` |
| `removed == current` | the same index, which now holds the image that followed, or `remaining - 1` if it was last |
| otherwise | unchanged |

`close_all()` clears the records and `picked`, and sets current to 0.

Both call `cx.notify()` through the caller's `update`, so the drawer's fold and the divider's reset follow without
new wiring.

Reopening a closed file goes through `admit` as a new record, so it comes back unpicked. `unopened` no longer finds
it.

### D5. Reveal is guarded by membership and by existence

A pure `reveal_target(files, path) -> Result<PathBuf, Refusal>` does two checks:
- it refuses a path not among the open records. A record is built from `Files`, so this is defence in depth for
  the spec's "Only files the user has opened can be revealed";
- it refuses a path that is no longer a file.

A record without dimensions or identity is still revealable, as the spec requires.

When the check passes, call `cx.reveal_path`. On refusal:
- log the reason with `tracing::warn!`;
- show `errors.revealFileFailed` through `rows::notify_failure`, as `show_logs_at` does.

**Parity gap:** GPUI's `reveal_path` reports nothing, so a file manager that fails to open, as opposed to a missing
file, cannot be reported. This is the same gap Settings' "Show logs" already has.

### D6. The platform label is chosen at compile time

`menu.file.showIn_darwin` is used on `target_os = "macos"`, `menu.file.showIn_windows` on `target_os = "windows"`,
and the base `menu.file.showIn` everywhere else. These are the reference's keys and contexts.

A `cfg!` picks the key, so there is no runtime platform read. The project's rules list "plugin-based platform reads"
among the webview workarounds that are not ported.

### D7. A press inside the thumbnail's menu does not fold the drawer

The menu rises above the drawer, so a press on one of its items would count as outside the drawer and fold it. The
spec says a click inside a menu the drawer opened is part of the drawer.

- The drawer records the open menu's painted bounds.
- Its `on_mouse_down_out` handler ignores a press inside them.
- A press outside both dismisses the menu, through the popover's own outside-press handling, and folds the drawer,
  which is the spec's "Dismissing that menu" scenario.

### D8. Opening a second menu replaces the first in one press

Only one file menu is open at a time. The trigger's press closes any other open file menu and opens its own. This
matches the reference's `modal={false}`, and the user never has to dismiss before choosing another thumbnail's menu.

## Risks / Trade-offs

- **The base popover's outside-press dismissal might swallow the press**, so a second trigger needs two presses.
  → A GPUI test presses a second thumbnail's trigger with a menu open and asserts its menu is open. If the
  primitive swallows the press, the trigger handles it explicitly (D8).
- **The thumbnail's corner point is computed from the trigger's bounds as last laid out.** A strip scrolled while
  the menu is open would leave the menu behind. → Close the menu when the strip scrolls, as Radix does on scroll of
  an ancestor.
- **`reveal_path` failing silently** is a known parity gap (D5), the same as Settings' "Show logs".

## Slices

The file options and zoom series ports screens 09 and 09b and the preview's zoom, pan and viewport outline.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-file-menu` | The file options menu at both anchors; `Files::close` and `close_all`; the guarded reveal with its notice; live triggers; strings in all locales | the `gui-images` series (done) | **current** |
| 2 | `gui-zoom` | Per-image zoom and position (a `Views` entity keyed per open image, forgotten on close); the drawer's live zoom slider, step buttons and value bubble; wheel and pinch zoom about the pointer; drag to pan with edge clamping; both panes sharing one view; the miniature's viewport outline; renditions re-requested at each whole zoom level (1x to 8x) within the 128 MiB share | 1 | pending |

## Validation

This slice is verified on macOS (Apple Silicon) only. Windows and Linux are untested here. The only
platform-dependent part is the reveal label (D6), which is covered by a test per `cfg` branch that can run on the
host.

- **Pure tests:**
  - `current_after_closing` for each row of D4's table;
  - `close` of a picked and an unpicked image;
  - `close` of an unknown path;
  - `close_all`;
  - `reveal_target` for an open file, an unopened path, a deleted file, and an open record without dimensions.
- **GPUI tests:**
  - both triggers are enabled with an image open, and the navbar's is absent with none;
  - each menu opens with three items and a separator;
  - the navbar's menu is centred below its trigger;
  - the thumbnail's menu sits a gap past the trigger's upper trailing corner;
  - closing a non-current thumbnail's image leaves the current image alone;
  - *Close all images* folds the drawer and resets the divider;
  - a press inside the thumbnail's menu does not fold the drawer, and a press on the canvas closes both;
  - a second trigger opens its menu in one press.
- **Manual:** a release build compared against `gui_tauri` and screens 09 and 09b.
