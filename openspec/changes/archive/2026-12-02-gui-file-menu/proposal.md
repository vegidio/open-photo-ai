## Why

Screens 09 and 09b show a file options menu on each thumbnail in the drawer's strip and beside the current image's
name in the navbar. `gui` already draws both ellipsis triggers, but they are disabled, and nothing in `gui` can close
an image or show one in the file manager. Until that exists, the window can only grow. The divider's reset and the
drawer's fold on reaching zero images are both wired to the image count, but nothing can bring the count down.

This is slice 1 of a two-change series. Slice 2, `gui-zoom`, forgets a closed image's zoom, so it builds on the
close actions added here.

## What Changes

- **Both ellipsis triggers become live** whenever an image is open: the one beside the navbar's file name and the
  one on each thumbnail's name bar. Pressing a thumbnail's trigger still does not make that image current.
- **One menu, offered twice.** It has three items: *Close image* and *Close all images*, then a separator, then
  *Show in Finder* (macOS), *Show in Explorer* (Windows) or *Show in File Manager* (elsewhere).
- **Which image each menu acts on.** The thumbnail's menu acts on the image whose thumbnail carries it. The navbar's
  menu acts on the current image.
- **Where each menu opens:**
  - The navbar's menu drops below its trigger, centred on it, with the design's gap clear of the navbar.
  - The thumbnail's menu rises above its trigger. Its lower leading corner sits a gap up and to the right of the
    trigger's upper trailing corner, so it never covers the thumbnail it was opened from.
- **Close image** removes that image from the window. It leaves the selection if it was picked. If it was current,
  the next image becomes current, or the previous one when it was last in the order.
- **Close all images** empties the window. Nothing is open, picked or current afterwards.
- **Reaching zero images** by either route folds the drawer and resets the divider, which are already wired.
- **Show in file manager** opens the platform's file manager with the file selected. A file that is no longer on
  disk shows a notice instead, *Couldn't open the file manager.*, and the reason goes to the log.
- **The menu closes before its action runs.** The two close actions remove the trigger the menu is anchored to.
- **Opening one menu while another is open** dismisses the first and opens the second in one press, as
  `gui_tauri`'s non-modal menus do.
- **Strings:** `menu.file.close`, `menu.file.closeAll`, `menu.file.showIn` (with its darwin and windows variants)
  and `errors.revealFileFailed` are added to all fourteen locales, copied from `gui_tauri`'s catalogue.
- **Not in this slice:** forgetting a closed image's zoom and position. Zoom does not exist yet, so it comes with
  `gui-zoom`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. The existing specs already require everything this slice delivers, and they describe behaviour rather than
the toolkit, so they stay the parity contract:

- `gui-shell`: "Each open image offers a file options menu", and the drawer's rule that a click inside a menu the
  drawer opened does not fold it;
- `gui-images`: "The user closes an open image", "The user closes every open image at once", "An opened image can
  be shown to the user in the platform's file manager", and "Only files the user has opened can be revealed".

One scenario stays partly met: "A closed image's view is forgotten". It is met trivially until zoom exists, and
`gui-zoom` completes it. The change sets `skip_specs: true`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. The open-image set, the current image and the selection are
window state in `gui`'s `Files` entity. The CLI has no window to close images from and nothing to reveal. Revealing
uses GPUI's `App::reveal_path`, as Settings' "Show logs" already does.

**rust-sak:** nothing applies. No infrastructure is involved: no IO beyond an existence check, and no hashing,
fetching or caching.

**Code:**
- `images/files.rs` gains `close` and `close_all`.
- `navbar.rs` and `drawer/strip.rs` turn their disabled `file_options_button` into the live trigger.
- A new `file_menu.rs`, beside `navbar.rs`, draws the menu.
- A new `images/reveal.rs` holds the guarded reveal.
- The fourteen `crates/gui/locales/*.yml` files gain the new strings.

**Estimated tasks:** about 9, within the 15-task limit.
