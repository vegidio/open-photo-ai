## 1. Picker spike

- [x] 1.1 Prove D1: from a GPUI click handler in `gui`, open `rfd` 0.16's `AsyncFileDialog` on macOS with a title, a
  multi-select and the `input_extensions()` filter, awaited on the foreground executor. Pick several files, dismiss
  once, and confirm the frame keeps rendering afterwards. If the async form fails, switch to the synchronous fallback.
  Record the outcome in design.md D1. Verify: a debug run logs the picked paths and an empty dismissal.

## 2. Files and pixels

- [x] 2.1 Add `ImageRecord` and `describe(path)`: RAW files through `identify_raw_blocking`, everything else
  through `identity_blocking` plus `probe_blocking`, size from metadata, lowercase extension, each read failing
  independently. Add a batch describe on the tokio runtime, sorted by path. Verify: unit tests for a sound JPEG, an
  unreadable header (dimensions `None`, the rest present), identity equal to `opai::image::load`'s, and stable order.
- [x] 2.2 Add the `Files` entity and its global handle, with `admit`, `set_current`, `toggle_picked`, `pick_all`
  and `unpick_all` per D2. Verify: unit tests for each `gui-images` scenario under "open images have a current one",
  "chooses which open image is the current one", "keeps a selection" and "opening into an empty window picks the
  first", including deduping within a batch and a batch of duplicates leaving `current` alone.
- [x] 2.3 Add the rendition pipeline from D3 and D4: the decoded cache, reduction to a bound (aspect kept, never
  enlarged, deep and float narrowed to 8-bit, alpha kept, BGRA), `Arc<RenderImage>`, the byte-bounded LRU keyed by
  `(identity, bound)` with coalesced in-flight requests, and atlas release on eviction. Add `image` 0.25.10 with no
  default features. Verify: unit tests for 3000x2000 at bound 100, 640x480 at bound 2000, an RGBA16 input keeping
  alpha, budget eviction, an over-budget entry not kept, and two concurrent requests decoding once.

## 3. Opening

- [x] 3.1 Wire Browse images and Add images to the picker: translated title and filter name, Linux bracket-class
  extensions (port `picker_extensions` with its tests), describe, then `Files::admit`. A dismissal changes nothing
  and logs that the selection may be empty. Verify: GPUI tests through a picker seam check that a chosen batch
  becomes open and current, and that a dismissal leaves `Files` untouched. A manual run opens files from both
  buttons.
- [x] 3.2 Accept drops per D6: an `ExternalPaths` drop region over the canvas above the drawer. Split the batch by
  extension against `input_extensions()`, admit the accepted files, and raise the plural unsupported-files toast
  for the rest, anchored clear of the folded drawer header (D7). Verify: GPUI tests for a mixed drop, an all-refused
  drop (no change plus a notice), an all-accepted drop (no notice), and a drop over the drawer header and the
  sidebar (nothing).
- [x] 3.3 Draw the decorative drop mark, `gui_tauri`'s animated shine (raw GPUI `ui::ShineBorder`, D6), on the same
  region while a drag of files is over it, in both canvas states, with no text and no focus. Verify: a GPUI test checks that the mark's bounds equal the drop region while a drag
  is over it, and that it is gone after leaving or dropping. A manual drag compares it against `gui_tauri`'s.

## 4. Views

- [x] 4.1 Draw the canvas side by side per D5: two panes with a 2px gap, plates fit to each pane at the photograph's
  ratio, Original and Enhanced labels 10px above the bottom edge (read from the drawer's open state), and the
  one-step change (keep the old photograph until the new one is ready, drop stale results, clear at once for an
  unreadable image). Verify: GPUI tests for plate sizes on a wide and a tall image, label offsets, keeping the old
  photograph while a request is pending, and choosing twice while waiting drawing the second.
- [x] 4.2 Navbar per screen 04b: separator, the file name only (no folders), the 24px `...` control disabled with
  its accessible name, and the Dimensions block (title plus mono `W x H`) with a Kit hover card showing the
  original and output sizes. None of it is drawn with no image. Verify: GPUI tests for present and absent states and
  a deep path showing only the name. Screenshot against `gui_tauri`.
- [x] 4.3 Sidebar miniature: the current image whole and in proportion in the 144px area, replacing "No preview
  available", from a rendition bounded to the box times the scale factor. Add enhancement is enabled, and Export
  follows the picked count (D8). Verify: GPUI tests check that the miniature replaces the words when an image opens
  and follows the current image, and that Export is enabled after the first open picks a file.
- [x] 4.4 Pass the per-control inputs into `drawer::Availability` (D8): Add images live, fold and Select all
  disabled, the comparison control showing Side and disabled, zoom disabled. Replace every `has_image: bool` with
  reads of `Files`. Verify: the updated `Availability` tests, and a GPUI test that opening an image enables nothing
  in the header but Add images.

## 5. Strings

- [x] 5.1 Add `dialogs.native.selectImage`, `dialogs.native.imagesFilter`, `toasts.unsupportedFiles_one` and
  `_other`, `preview.pane.original` and `.enhanced`, `navbar.dimensions.title`, `.original` and `.output`, and the
  file-options accessible name to all fourteen `crates/gui/locales/*.yml`. Copy each from `gui_tauri`'s catalogue
  for that language, converting `{{x}}` to `%{x}`. Verify: the locale-completeness test passes.

## 6. Verification

- [x] 6.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test -p gui`. Verify: all three are clean.
- [x] 6.2 Manual macOS run of a release build: open JPEG, PNG with alpha, 16-bit TIFF, HEIF, AVIF, WebP and DNG
  by picker and by drop, including a mixed drop with a `.txt` and a `.mov`. Screenshot seven files against
  `gui_tauri` and against screen 04b of the design. Verify: the screenshots match apart from the parity gaps named in
  the proposal, and the notice names the two refused files.
