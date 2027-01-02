## 1. Stored preference

- [x] 1.1 Add the `quality` field, per D1, in a new `settings/export.rs`.
  - `ExportQualities([Option<u8>; ExportFormat::ALL.len()])`, indexed by `ALL` position. It is `Copy`, with `set`,
    `is_empty` and `Default`.
  - `quality_for(record, format) -> Option<u8>` answers the stored value, else the `QualityRange::default` from
    `opai::export::capabilities()`, else `None` for a lossless format.
  - Serialized as `{"<format name>": n}`, `Some` entries only, in `ALL` order. The field is skipped while empty.
  - `lenient_qualities` keeps an entry only when all of these hold:
    - the key parses as an `ExportFormat`;
    - that format has a range;
    - the value is a finite number inside `min..=max`.

    A kept value is rounded. Anything else is dropped with a warning. A non-object reads as empty.
  - Add the field to `Settings` with `deserialize_with` and `skip_serializing_if`, and update the module doc's list.

  Verify with pure tests:
  - a round trip;
  - each drop case keeps the other entries and the file's other preferences and `tensorrt_asked`: an unknown format,
    `png`, `"90"`, `0`, `101`, `-5`, `null`;
  - a non-object reads as empty;
  - `41.6` reads as 42;
  - `quality_for` gives 60 / 60 / 90 / 75 for AVIF / HEIC / JPEG / WEBP on an empty record, and `None` for the four
    lossless formats;
  - a stored value wins over the default;
  - setting one format leaves the others unchanged.
- [x] 1.2 Add `parse_quality(text, range) -> Option<u8>`, per D3.
  - Trimmed-empty or non-finite text is `None`.
  - Anything else is rounded and clamped into the range.

  Verify with pure tests: "42" gives 42, "250" gives 100, "0" gives 1, "" and "  " give `None`, "abc" gives `None`,
  "41.6" gives 42, and " 7 " gives 7.

## 2. The page table

- [x] 2.1 Extend `pages.rs`, per D2.
  - Add `PageId::Export` and `Field::Quality` with its `copy` arm.
  - Add the fourth `PAGES` row, with `icon::UPLOAD`, `settings.pages.export.*` and `fields: &[Field::Quality]`.
  - Grow `Field::ALL` to seven.
  - Add `quality` to the `settings_saved { changed }` list in the Save comment.

  Verify with pure tests:
  - every field is on exactly one page;
  - the table lists General, Performance, Enhancements, Export;
  - resetting Export empties only `quality`;
  - `merge` copies exactly the seven surface fields;
  - the existing reset tests set `quality` in `changed()` and still pass.

## 3. Controls

- [x] 3.1 Extend `ui::Slider`, per D5.
  - `.track(color)` overrides the `muted` track.
  - `.focus(&FocusHandle)` is passed to the base `track_focus`, and draws the thumb's `ring-4 ring/50` while focused.
  - Update the module doc, which says the slider is not a tab stop.

  Verify with GPUI tests:
  - with a focus handle, the right arrow key raises the value by one step;
  - without one, the slider draws exactly as before;
  - the existing zoom-slider tests pass unchanged.
- [x] 3.2 Add `ui::Input`, per D4: a single-line box over an input state the caller owns.
  - Try Kit's styled `component::input::Input` first. Fall back to base `InputBase` / `InputState` only if the styled
    one cannot draw the reference's box. Record which was used, and why, in the module doc.
  - Styling: `h-8 px-1`, `rounded-md`, an `input` border, a `background` fill, centred 13px mono text, and the
    `ring/50` 3px focus ring.
  - An accessible label.

  Verify with GPUI tests:
  - typing changes the state's text;
  - Enter and moving focus away each emit the event D3 subscribes to;
  - Escape with focus in the box reaches an enclosing `ui::modal` dismissible overlay (D6). If it does not, add the
    rebinding D6 describes, and keep the test.

  Note: Kit's styled `component::input::Input` was used. It applies `Styled` refinements after its defaults and honours
  a refined text alignment, so the well, border, radius, padding, mono font and centring are set in `ui::Input`; its
  own focus ring is shadcn's `ring-[3px] ring/50` with a `ring` border. Escape needed no rebinding: with
  `clean_on_escape` off, Kit's input propagates it, and the enclosing `ui::modal` overlay receives it.

## 4. Export page (screen 17d)

- [x] 4.1 Add the per-format control state to the dialog, per D3.
  - `ExportControls` holds one `(Entity<SliderState>, input state, slider FocusHandle)` per format with a range, in
    `capabilities()` order. It is created in `SettingsDialog::new`.
  - Subscriptions:
    - slider `Change` writes the rounded value to the draft;
    - input `Blur` / `PressEnter` run `parse_quality`, and write the result on `Some`;
    - input `Change` is ignored.
  - Before the Export body is drawn, sync each slider, and each unfocused box, to `quality_for(draft, format)` where
    they differ.

  Verify with a GPUI test that a draft edit made through `SettingsDialog::edit` reaches the slider's value and the
  box's text on the next render.

  Note: the sync skips a box that **holds text typed since its last commit** (set on a `Change` that leaves text other
  than the shown value, cleared on commit),
  not an unfocused one as D3 first said (D3 now records this); a focused box with no new text follows the draft, so Reset reaches it. Moving focus out of the box draws a frame, which runs the sync, before
  GPUI reports `Blur`; going by focus alone, the sync put the draft's value back over the typed text and the commit
  then read the old value ("250" committed as 90). Each commit also writes the draft's value back into the box, so
  Enter on "250" reads "100" while the box keeps focus.
- [x] 4.2 Draw the Export page body in `settings/export.rs` and add the `PageId::Export` arm to the dialog's `match`.
  - One `rows::card` with one row per format, in the `72px | 1fr | 56px` grid, `h-14 px-4 gap-5`.
  - The name is `settings.export.<format>.title`, or the format's uppercase spelling when no catalogue entry exists.
  - The slider has the `input` track and the format's name as its label.
  - The box's label is `settings.export.valueLabel`.

  Verify with GPUI tests:
  - four rows in AVIF, HEIC, JPEG, WEBP order, each showing its default;
  - a drag on JPEG's slider changes JPEG's draft value and box, and no other format's;
  - typing 42 then Enter makes the draft and the slider 42;
  - typing 250 then moving focus away gives 100;
  - clearing the box then moving focus away keeps the previous value;
  - typing "4" without committing leaves the draft unchanged.

## 5. i18n, integration and checks

- [x] 5.1 Copy the strings from `gui_tauri`'s catalogue into all fourteen `crates/gui/locales/*.yml`, converting
  `{{format}}` to `%{format}`:
  - `settings.pages.export.{title,description}`;
  - `settings.export.{avif,heic,jpeg,webp}.title`;
  - `settings.export.valueLabel`.

  Verify that the locale-completeness test passes.
- [x] 5.2 Add GPUI tests that span the whole dialog.
  - The nav lists four pages, and choosing Export shows its title and description.
  - Reset on Export after changing JPEG and the language restores JPEG to 90 and keeps the language.
  - Save after changing JPEG writes `"quality": {"jpeg": n}` and nothing for the other formats.
  - Cancel after changing JPEG leaves `settings::get` and the file unchanged.
  - Escape with focus in JPEG's box closes the dialog and writes nothing.
- [x] 5.3 Run all of these with no warnings and no failures:
  - `cargo fmt --check`
  - `cargo clippy -p gui --all-targets -- -D warnings`
  - `cargo test -p gui`
- [x] 5.4 Check screen 17d by hand on macOS. Use the `gui-test-notify` agent to screenshot the Export page, with one box
  focused. Compare it against `gui_tauri` and the design artifact, and record any parity gap in these tasks' notes for
  the archive.

  Notes from the check (macOS, debug build, through `gui-test-notify` and the design artifact's screen 17d):
  - The page matches the design: four 56px rows (AVIF 60, HEIC 60, JPEG 90, WEBP 75), `72px | 1fr | 56px`, the
    `input` track, the 56×32 `background` well with an `input` border and centred 13px Geist Mono, and the focus ring.
    The design's thumb is 14px with a grey border; the reference's `ui::Slider` thumb (16px, `primary` border) is kept.
  - A single Return commits (250 → 100, 0 → 1) and a track press moves both the slider and the box. An earlier run
    that needed two Returns was the automation's doing: activating the app by name launched the installed copy and
    moved focus between apps.
  - Found and fixed: Save, Reset or a page change pressed while a box held uncommitted text dropped it (Save) or let a
    later `Blur` write it back (Reset), because GPUI reports `Blur` after the press runs, where the webview blurs on
    mouse-down. `ExportControls::flush` now commits pending text first; tests cover Save and Reset.
  - Fixed at verification: pressing something that can't take focus (a row's name, the card's background) did not take
    focus from the box, so the box did not commit as a click in the webview does. The dialog's root now tracks its own
    `FocusHandle`, which GPUI focuses on such a press (D3). A test covers it.
  - Changed at verification, deliberately away from the reference: a box commits only text typed since its last
    commit. Focusing a box and leaving it untouched no longer pins the format to today's default (D3). A test covers
    it.
  - Not compared side by side with a running `gui_tauri`; compared against its source and the design artifact.
