## 1. opai: tile counts

- [x] 1.1 Add the public `TileCount { run, kept }`, change `ImagePipeline::run` to return `Ran { image, tiles }`, and
  update all five implementations, with the four unguarded ones returning `tiles: None`. Verify that `cargo build -p opai`
  succeeds and the existing pipeline tests pass unchanged.
- [x] 1.2 Count run and kept tiles in `filter.rs`'s tile closure, where a rescued tile is not kept, and return them
  from the filter. Verify with filter tests that use the fake session: some tiles diverging, every tile diverging, no
  tile diverging, and a rescued tile, which give 40/3, N/N, N/0 and not-kept respectively. Also verify that an
  unguarded variant reports `None`.
- [x] 1.3 Gather each step's counts into `Enhanced::tiles` in apply order, including an empty vector for an empty
  chain. Verify with process tests against the fake backend that cover a mixed chain (light adjustment `None`, denoise
  `N/N`) and an empty chain.

## 2. opai: run cache

- [x] 2.1 Write and read the entry envelope (magic, version, optional counts, then PNG) in `cache.rs`. Bytes without
  the envelope read as a miss. Verify with cache unit tests: an envelope round-trip with and without counts, an old
  bare-PNG entry reads as a miss, and a measurement entry still can't be read as a picture.
- [x] 2.2 Read each hit's counts during the forward walk without decoding its picture, so that a served step reports
  the counts its run stored. Verify with process tests: a skipped denoise extended by an upscale is served with the
  same counts and only the upscale runs, and an old-format entry re-runs its step and replaces the entry.

## 3. gui: sidebar warning (screen 06b)

- [x] 3.1 Carry the operation list and `tiles` in `Held`, and add the skipped-row rule: the prefix and the framing
  match, and `kept == run && run > 0`. Verify with GPUI tests: a later edit keeps the mark, an edit to the row or to an
  earlier row clears it, and a partial keep never marks.
- [x] 3.2 Add the i18n keys (`enhancements.skipped.line`, `.tip`, `export.queue.warning`, and the export
  title's warned variants) to all 14 locales in `crates/gui/locales`. Verify with the locale completeness test, or a
  script that diffs the keys across files.
- [x] 3.3 Draw the warning state in `row.rs`: the yellow tint, glyph and "{model} skipped" line, and the
  `triangle-alert` icon at the right edge. Verify with a GPUI test that the state draws only for a skipped row.
- [x] 3.4 Add the icon's hover tooltip, using the inverted tone, below the icon and end-aligned at 264px, reading
  "{model} can't process this image, so it was skipped. Another {family} model may work." On row hover the icon moves
  left of the remove control. Verify with GPUI tests for the message and for both controls being present on hover, with the remove control behaving as
  it does on any other row.

## 4. gui: export warning (screen 16f)

- [x] 4.1 Add the Warning stage to the export queue: a file whose run has a skipped step ends on Warning, counts as
  written, and its title uses the "with a warning" variants. Verify with export tests for the "4 of 4 written, 1 with a
  warning" and "3 of 4 written, 1 failed, 1 with a warning" titles.
- [x] 4.2 Draw the yellow Warning pill and its yellow left-side tooltip (`Tone::Warning`, 300px), showing the first
  skipped step's message in the sidebar's wording, with no copy on click. Verify with GPUI tests that the tooltip text
  matches the sidebar message and that only the first message shows when two steps are skipped.

## 5. Verification

- [x] 5.1 Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
  Verify that all three finish clean.
- [x] 5.2 Check visually on macOS: run `crates/gui` with a forced skip and screenshot the sidebar row (normal, hovered,
  tooltip) and the export queue (Warning pill and tooltip). Compare them against screens 06b and 16f of the design
  artifact. Separately, never running both at once, compare the unchanged parts of a row and of a queue row with
  `gui_tauri`. Verify that the screenshots match the design. The screenshots of the warning states are kept in
  `screenshots/`.
