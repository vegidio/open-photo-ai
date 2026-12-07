## Context

`gui` draws screen 01 and the first-run dialogs. Its frame is in place. `Preview`, `Drawer`, `Navbar` and `Sidebar`
take a `has_image: bool` that is always `false`. Browse images and Add images are drawn with no handler. The drawer
header's controls are wired to an `Availability` rule. The sidebar's rule already gates Export on how many images are
picked.

The design's screens 04 and 04b (`project/Main.dc.html` in the Open Photo AI Design artifact) are the same window with
seven files open:
- the second file is current;
- the first is picked, so Select all shows its indeterminate mark;
- the comparison is side by side;
- the sidebar shows "Analysing image...".

04 has the drawer unfolded onto the strip. 04b has it folded, with the pane labels dropped from 138px to 10px above
the canvas's bottom edge. This slice delivers 04b, except for what the proposal lists as later work.

`gui_tauri` is the behavioural reference: `stores/files.ts`, `hooks/useOpenImages.ts`, `hooks/useDroppedImages.ts`,
`features/preview/*`, `features/navbar/*` and `src/images/{files,decoded,renditions,serve}.rs`. Its mechanism is not
ported. The `opai://` scheme, the identity registry that guarded it, the re-encoded rendition cache and the IPC
commands all exist because a webview sat between the pixels and the screen. Here, GPUI shares memory with `opai`.

## Goals / Non-Goals

**Goals:**

- One path for files to arrive, whether by picker or drop: describe, then admit, then make current. Records for the
  same file are identical by both routes.
- Pixels drawn at the size they are shown, decoded once and reduced off the main thread, with memory bounded however
  many files are open.
- The frame for screen 04b, pixel for pixel against `gui_tauri` and the design: navbar, canvas, labels, miniature and
  drawer header.

**Non-Goals:**

- The drawer's body, fold and select-all (slice 2), the Full and Split comparisons (slice 3), and Autopilot, file
  options, crop and zoom (their own changes).
- Restoring open images across a restart. `gui_tauri` does not do it, and `gui-images` does not ask for it.
- A thumbnail size or strip windowing. The cache in D4 is built to hold them, and slice 2 asks for them.

## Decisions

### D1. The picker is `rfd`, called from GPUI's foreground executor

GPUI's `cx.prompt_for_paths(PathPromptOptions)` has no file-type filter. `gui-images` requires the picker to offer
"every format the application can decode, camera RAW included, and no format it cannot". `rfd` 0.16 is the crate
`gui_tauri`'s dialog plugin wraps, and it is already in `Cargo.lock`. Its `AsyncFileDialog` with `add_filter`,
`set_title` and `pick_files` opens the platform's own panel:
- `NSOpenPanel` on macOS;
- `IFileOpenDialog` on Windows;
- the XDG portal or GTK on Linux.

The extension list comes from `opai::image::input_extensions()`. On Linux each extension is spelled with bracket
classes (`[dD][nN][gG]`), because GTK matches globs case-sensitively. This is `gui_tauri`'s `picker_extensions`,
re-derived here with its tests. The title and filter name are translated in `gui` (`dialogs.native.selectImage`,
`dialogs.native.imagesFilter`).

A dismissed picker and a picker that failed to open both yield no paths. The log records that the selection may be
empty for either reason, as the spec requires.

*Alternatives:*
- GPUI's prompt with no filter, letting unsupported files reach the notice afterwards. Refused: it changes a
  `gui-images` requirement for a toolkit gap.
- A Kit component. Kit has none: a file dialog is a platform service, not a control.

*To prove first (task 1.1):* `rfd` must run its macOS panel from inside GPUI's already-running `NSApplication`, as a
sheet-less modal, awaited on GPUI's foreground executor. If that does not hold, the fallback is `rfd`'s synchronous
dialog on the main thread, which blocks rendering while the panel is up, as `NSOpenPanel.runModal` does anyway. The
result is recorded here before anything depends on it.

*Outcome (task 1.1, macOS, Apple Silicon):* the asynchronous form holds, so the fallback is not needed. From the Browse
images click handler, `AsyncFileDialog::pick_files` opened `NSOpenPanel` as a free-standing modal titled in the window's
language. Formats the decoder does not open were greyed out (`.txt`, `.mov`), several files could be selected, and the
result came back on GPUI's foreground executor. A dismissal answered no paths and logged it. The window kept rendering
after the panel closed: the picked images were drawn straight away.

### D2. `Files`: one entity that owns what the window holds

`Files` is a GPUI entity, registered as a global handle so every region reads it. It contains:
- `records: Vec<ImageRecord>` in the order opened;
- `current: usize`;
- `picked: HashSet<PathBuf>`.

Its writers, each a GPUI-free method so it can be unit-tested, are:
- `admit(batch)`, which dedupes by path against what is open and within the batch. A batch that adds nothing leaves
  the state alone. Otherwise the first new file becomes current, and the first file is picked when the window was
  empty;
- `set_current`, `toggle_picked`, `pick_all` and `unpick_all`, which exist for slice 2 and are tested here.

The rules are `gui_tauri`'s `stores/files.ts` re-derived; the spec scenarios are the tests. `Files` emits nothing
custom. Regions call `cx.observe` and re-render.

`ImageRecord` holds:
- `path: PathBuf`;
- `identity: Option<String>`;
- `dimensions: Option<(u32, u32)>`;
- `extension: String`;
- `size: Option<u64>`.

`ImageRecord::describe(path)` follows `gui_tauri`'s `describe`:
- a RAW file is hashed and identified in one read, with `identify_raw_blocking`;
- any other file gets `identity_blocking` plus `probe_blocking`;
- the size comes from `fs::metadata`;
- each read fails on its own.

A batch is described on the tokio runtime `gui` already owns (`runtime.rs`) through `spawn_blocking`, then sorted by
path and handed back to the foreground. Describing hashes every file, so a folder of RAWs takes visible time, and it
must not stall the window.

*Alternatives:*
- Keeping `has_image: bool` and threading records as props. Refused: four regions ask "what is current", and slice 2
  adds a fifth.
- Putting `ImageRecord` in `opai`. Refused: the CLI has no notion of an admitted set.

### D3. Pixels: decode through `opai`, reduce off the main thread, hand GPUI a `RenderImage`

One request shape, `Rendition { identity, bound: u32 }`, serves the canvas pane, the miniature and, in slice 2, the
thumbnail. A request is resolved on the tokio pool:

1. `opai::image::load_blocking(path)` returns a `Picture` (`Arc<DynamicImage>`). A small decoded cache keeps the
   last few `Picture`s within a byte budget, so the canvas and the miniature asking for the same file decode it
   once. This is `gui_tauri`'s `Decoded`, re-derived, with one difference: concurrent misses on one identity share
   one decode through an in-flight claim. `gui_tauri` let each miss decode, but here the canvas and the miniature
   both observe `Files` and ask in the same instant whenever an image opens, so without the claim every opened file
   would be decoded twice at once. A waiter whose decode kept nothing (it failed, or was over budget) decodes for
   itself, so a failure is never inherited.
2. The photograph is reduced to fit `bound` on its longest edge, aspect preserved, never enlarged. Deep and
   floating-point images are narrowed to 8-bit RGBA, keeping alpha, and swizzled to the BGRA GPUI expects.
3. The result is wrapped as `Arc<RenderImage>` (one `image::Frame`) and drawn with `img(ImageSource::Render(..))`.

The canvas's bound is the pane's longest edge in device pixels, rounded up to a power-of-two step, so a window resize
does not force a new reduction for every pixel of drag. The miniature's bound is its 144px box times the scale factor.

This adds `image` (0.25.10, `default-features = false`) as a direct dependency. It is the one version in the graph,
shared by `opai` and GPUI, which is what makes GPUI's `Frame` and `opai`'s `DynamicImage` the same crate's types.

"Only files the user has opened can be served" holds by construction. A request is built from an `ImageRecord` in
`Files`, there is no route by which a path from elsewhere reaches the pipeline, and there is no scheme handler to
guard.

### D4. The rendition cache is local, bounded by bytes, and coalesces requests

`Renditions` maps `(identity, bound)` to `Arc<RenderImage>`. It is least-recently-used within a byte budget,
following `gui_tauri`'s `renditions.rs` reasoning: entries vary by two orders of magnitude, so the cap is in bytes,
not entries. One entry over budget is not kept. Concurrent requests for the same key share one in-flight task
through a pending map, so the canvas and a re-render asking at once decode once.

`rust-sak`'s `memo` was considered. It serialises values to bytes and keys by TTL, so every hit would copy
megabytes of pixels back out, and it has no byte budget. Extending `memo` to hold `Arc` values by reference is a
different cache from the one it is. The need is specific to a front end drawing decoded images, so the code stays
in `gui`.

On eviction the `RenderImage` is dropped from the window's sprite atlas through `window.drop_image`, so GPU memory
follows the cache rather than growing with every image ever drawn. A rendition over its share of the budget (a
quarter, 128 MiB) is not cached and not released: releasing happens as soon as the render returns, before the image
is painted, so it would free nothing. Only a pane over 4096 device pixels on an 8K-class display asks for one that
large, so this is accepted.

### D5. The canvas changes photograph in one step

`Preview` keeps a `shown: Option<(identity, Arc<RenderImage>, (u32, u32))>`. When the current record changes, it
requests the new rendition and keeps drawing `shown` until the result arrives. Then it swaps all three together. A
result for a record that is no longer current is dropped, which covers choosing again while waiting. A record with
no identity or no dimensions, or a failed request, clears `shown` at once. The pane is then empty: no stale
photograph and no spinner, as `gui_tauri` does.

Each plate is sized from `shown`'s own dimensions, never from the new record's, which is the stretch the spec
forbids. In side by side, each pane is half the canvas minus the 2px gap and padding. Each plate is the largest size
that fits the pane at the photograph's ratio. The labels sit 10px above the canvas's bottom edge with the drawer
folded. They read the drawer's open state, so slice 2 moves them to 138px without touching this code.

### D6. Drop and the drop mark use GPUI's `ExternalPaths`

The canvas's drop region is a `div` covering the canvas above the drawer, with:
- `.on_drop::<ExternalPaths>` to take the drop;
- `.on_drag_move::<ExternalPaths>` to know whether a drag of files is over it, which draws the mark as a child of the
  region. Once no drag is in the air (dropped, or carried out of the window) the mark goes.

The mark is `gui_tauri`'s `ShineBorder`: two colours (`success-bright`, `activity`) sweeping around the region's 12px
rounded edge, 2px thick, once there and back every 5 seconds. It carries no text and no focus, and holds its first frame
when the system asks for reduced motion, as the reference's `motion-safe:` does. The mark is drawn inside the region,
so mark and drop share one rectangle and "what is offered is what is taken" holds structurally. The drawer is drawn
over the canvas and is a sibling, not a child, so a drop on it never reaches the canvas's handler. The navbar and
sidebar have no handler.

*The shine is raw GPUI* (`ui::ShineBorder`), per the config's step 3. Kit's styled components and base primitives were
checked first: both draw a border in a single colour, and neither has a gradient along a border or an animated one.
GPUI's `drag_over`, the first implementation here, can only swap that colour, which drew a static ring. The control
paints the ring itself, segment by segment, each in the colour the reference's CSS gives that point: a radial gradient
300% of the box, its `background-position` walked 0% to 100% and back. A frame of each was compared side by side with
`gui_tauri`'s on macOS and matched in placement, weight, rounding and colour.

*Known GPUI limitation:* GPUI sets its input modality before it turns an OS file drag into pointer events, so a file
drag never sets it back to "mouse". If the window's last input was a key press and the pointer has not crossed the
window since, no hitbox counts as hovered: the drop is ignored. Real pointers crossing the window reset it, so it is
rare; the fix belongs in GPUI, which Kit pins.

A dropped batch is split by lowercase extension against `opai::image::input_extensions()`. The accepted files go
through D2's path. The refused ones raise the notice.

### D7. The notice is Kit's toast, anchored above the drawer

The unsupported-files notice uses `t_plural("toasts.unsupportedFiles", n)`, with names joined as `gui_tauri` joins
them. It is a Kit toast: `gpui_kit::component::notification` over the base `toast` primitive, which own the timer,
stacking and dismissal. Its bottom offset is the drawer's height in its current state plus a margin, so it clears
the folded header now, and slice 2 makes it track the unfolded body. If Kit's toaster cannot be offset from the
bottom, the base primitive is placed by the app, per the config's step 2, and the change records it.

### D8. What becomes available with an image open, in this slice

| Control | This slice | Why |
|---------|------------|-----|
| Add images | live | it is this slice |
| Drawer fold, Select all | disabled | slice 2 builds what they act on |
| Comparison control | shows Side, disabled | slice 3 makes it live |
| Zoom | disabled | zoom change |
| Navbar file options | drawn, disabled | file options change |
| Add enhancement | enabled, inert | gated on `has_image` by spec, as Settings was inert in the shell slice |
| Export | enabled while something is picked, inert | its rule already reads the picked count; the export change wires it |

`drawer::Availability` grows from one boolean to per-control inputs, so each later slice switches its own control on
by changing one argument rather than the rule. No region takes `has_image` as a prop any more: `Navbar`, `Preview` and
`Sidebar` observe `Files`, and `Drawer` reads it when the shell, which observes it too, redraws.

## Slices

The `gui-images` series ports screens 04b and 04: opening images and the drawer.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-images-1-open` | rfd picker from Browse and Add images; drop on the canvas with the drop mark; unsupported-files notice; `Files` entity (records, current, selection rules); describe off the main thread; decode, reduce and `RenderImage` pipeline with a byte-bounded rendition cache; canvas side by side with pane labels and one-step change; navbar name, disabled file options, Dimensions and its hover; sidebar miniature; i18n | `gui-shell` series, `gui-setup` series (done) | **current** |
| 2 | `gui-images-2-drawer` | Screen 04: fold toggle live, 128px slide, unfold when more than one image is open, fold on click-away and on reaching zero; windowed strip (`virtual_list`/`uniform_list`) of lazily rendered square thumbnails; current outline and inverted name bar; per-file checkbox; disabled per-file options; click to make current; three-state Select all and Unselect all; labels and notices tracking the unfolded drawer | 1 | pending |
| 3 | `gui-images-3-compare` | Full and Split comparisons, the comparison control live, and the choice persisted in the GUI settings file | 1 | pending |

Outside this series, each in its own later change: the Autopilot run (the "Analysing image..." row), the file options
menus with reveal and close, zoom and pan (the miniature's viewport rectangle), Crop/Rotate (the miniature's crop
control), and the particle background.

## Validation

This slice is verified on macOS (Apple Silicon) only.
- `rfd`'s panel inside GPUI is checked by hand: opened, filtered, multi-selected and dismissed.
- Opening is exercised with JPEG, PNG with alpha, 16-bit TIFF, HEIF, AVIF, WebP and a DNG, through the picker and by
  dropping, including a mixed drop with a `.txt` and a `.mov`.
- The window is screenshot against `gui_tauri` with the same seven files and against screen 04b.
- GPUI tests cover the `Files` rules, the drop's split, the one-step change and the label offsets.
- Pure tests cover describe, the bound arithmetic, alpha and deep-image narrowing, and the cache's budget and
  coalescing.

Windows and Linux are built in CI only. Their pickers (`IFileOpenDialog`, the XDG portal or GTK) and their drag and
drop are untested, and so is the Linux case-insensitive filter beyond its unit test. No execution provider is
involved: decoding is CPU only.

## Risks / Trade-offs

- [`rfd` and GPUI both want the macOS main thread and run loop.] → Task 1.1 settles it before anything depends on
  the picker. The synchronous fallback in D1 is known to work at the cost of a frozen frame while the panel is open,
  which the modal panel already implies.
- [Describing hashes whole files, so a large batch of RAWs takes seconds before anything shows.] → It runs off the
  main thread, and the window stays responsive. `gui_tauri` has the same cost by the same rule ("an identity derived
  from its bytes"). Progressive admission is a possible later refinement and not needed for parity.
- [Full decodes of large RAWs are slow and memory-heavy for a 144px miniature.] → The decoded cache in D3 means the
  canvas and miniature share one decode. Slice 2's thumbnails are the case that needs a cheaper path. `gui_tauri`'s
  "passing" read, which uses a held decode without keeping a new one, is the model, and it belongs to that slice.
- [GPU atlas growth from many distinct `RenderImage`s.] → Evicted renditions are dropped from the window's atlas
  (D4).
- [The canvas's bound rounds up, so it reduces to slightly more pixels than shown.] → GPUI's sampler does the last
  step. The step is chosen so the excess stays under a factor of two.
- [Three spec requirements are met in part until later changes (proposal, Capabilities).] → Each is named with the
  change that completes it. `gui_tauri` keeps meeting them in full until `gui` reaches parity.
