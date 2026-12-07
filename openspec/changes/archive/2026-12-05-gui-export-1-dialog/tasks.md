## 1. State and rules (`gui`)

- [x] 1.1 Add `ExportChoices { prefix, suffix, folder, overwrite, format }` to `Stored`, beside `Settings` (design D1).
      Add a reader, and setters that write as the value changes. Default to no affixes, the original directory,
      overwriting off and PNG. Read each field leniently. Verify with unit tests:
      - a missing `export` gives the defaults;
      - `{"format":"webp","suffix":"-opai"}` round-trips;
      - each malformed field reads as its default and keeps the others;
      - a Settings dialog Save leaves `export` untouched.
- [x] 1.2 Add the queue snapshot (design D3): the picked records in drawer order, grouped by family signature, with
      groups in the order of their first member. Verify with unit tests:
      - A[up], B[dn,up], C[up], D[dn,up] gives A, C, B, D;
      - images with no enhancements form one group;
      - unpicked records are excluded.
- [x] 1.3 Add the row description and the queue-quality rule (design D2, D4). The name and written type come from
      `opai::export::name_for`, the dimensions from `framed_dimensions` times `upscale_factor`, and the size from
      `format_bytes` or an em dash. The common lossy format comes from `settings::export::range`. Promote
      `format_dimensions` out of `navbar.rs`. Verify with unit tests covering the spec scenarios:
      - `new-` / `-opai` / WebP on `beach.jpg` 1000x800 with 2x gives `new-beach-opai.webp`, 2000 x 1600, JPG→WEBP;
      - Preserve on `shot.nef` gives `shot.tiff`, NEF→TIFF;
      - Preserve over a JPEG and a PNG gives no slider;
      - all WebP gives the WebP range.

## 2. Seam and control extensions (`gui`)

- [x] 2.1 Add `Backend::pick_folder(title) -> Task<Option<PathBuf>>` (design D5). `Native` answers through `rfd`'s
      `pick_folder` and `Scripted` with a queued answer. Verify with a scripted test that a queued path is answered
      and a dismissal answers `None`.
- [x] 2.2 Add the opt-in `shown` value to `ui::Select` (design D5): the trigger draws it, the menu is unchanged, and no
      item is checked. Verify with a GPUI test, and verify that the existing select tests pass unchanged.

## 3. The dialog (`gui` views)

- [x] 3.1 Add `ExportDialog` and wire it in (design D7). The sidebar's Export button emits `OpenExport`, `Shell`
      opens `Modal::Export`, and the dialog takes its snapshot on open. Escape and the close box close it; a
      backdrop press does not. Verify with GPUI tests:
      - with three picked, the button opens the dialog with three rows;
      - picking behind it changes nothing;
      - Escape closes it;
      - a backdrop click leaves it open.
- [x] 3.2 Draw the title bar summary ("N files ready · nothing written yet", pluralised), the 3px empty overall bar,
      and the queue column: header, "in pipeline order", and a scrolled list (design D6). Verify with GPUI tests on the
      summary text for one and for four files.
- [x] 3.3 Draw each row (design D6): the framed 48px thumbnail through the renditions cache, the name, dims →
      dims · types, the Queued pill, the size, and the empty reveal slot. Verify with a GPUI test:
      - a row's name changes as the suffix is typed;
      - the thumbnail is requested framed at bound 96.
- [x] 3.4 Draw the Filename and Save to cards: the two boxes, the Save to select over Original directory and
      Browse..., with a browsed folder shown through `shown`, and the overwrite switch with its two footnotes in their
      colours. Verify with GPUI tests:
      - Browse with a scripted folder shows its path and writes it to `ExportChoices`;
      - a dismissal keeps the previous choice;
      - switching overwriting on swaps the footnote to the warning one.
- [x] 3.5 Draw the Format card and the footer (design D4, D7). The format select over the nine choices. The quality
      slider and its value, shown only per the queue-quality rule, on a draft seeded from Settings. Cancel closes, and
      Save is drawn but inert, with a slice-2 marker. Verify with GPUI tests:
      - WEBP shows the slider at the WebP quality from Settings;
      - Preserve over mixed formats hides it;
      - moving it then cancelling leaves `Settings::quality` unchanged.

## 4. Strings (`gui`)

- [x] 4.1 Add the i18n keys from design D8 to all fourteen `gui` locales, copied from `gui_tauri`'s locales and
      converted to `%{x}`. Verify with the existing locale-completeness test.

## 5. Verification

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` for the workspace, and verify all
      three pass.
- [x] 5.2 Compare with `gui_tauri` side by side on macOS. Take screenshots of 17a (four picked, mixed stacks,
      defaults) and 17b (overwrite on, a browsed folder) in both applications, running one at a time and quitting
      each before starting the other. Verify that layout, spacing, colours, typography and copy match, and record any
      gap that is left. *Result: four photographs (JPG, PNG, TIFF, JPG) with Autopilot's face recovery + 4x upscale on
      the first. Both group, name, size and type the rows identically, and the cards, title bar, pills and buttons line
      up to the pixel. Three gaps were found and fixed: the selects are 36px in the reference (shadcn's
      `data-[size=default]:h-9` outranks the panel's `h-8`), they open as a popper below the trigger on `popover`, and a
      long folder is clipped rather than ellipsised. Left: the footnote wraps balanced in the reference
      (`text-pretty`), which GPUI cannot do, and the queue header's note sits about 1.5px lower. `gui` was compared in
      its saved language (Portuguese) against `gui_tauri` in English.*
