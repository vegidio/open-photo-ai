## 1. State and rules (`gui`)

- [x] 1.1 Add `export/batch.rs` (design D1): `Phase { Idle, Running, Ended }`; `Stage` with Queued, Analysing,
      Enhancing(f64), Writing, Done { path, bytes } and Failed(Failure); `Failure` with Unreadable, NotReady,
      Analysis(Option<String>), Enhance(String) and Write { destination, message }; and `Current`, whose drop cancels
      its token. Add the summary counts, the overall fraction and `reset`. Verify with unit tests:
      - the second of four Enhancing after one Done gives 1 written and 2 remaining;
      - four Done gives a full bar and 4 written;
      - three Done and one Failed gives 3 written and 1 failed;
      - Enhancing at 0.5 on the second of four gives an overall fraction of 0.375;
      - `reset` gives every row Queued and Idle.
- [x] 1.2 Add the request built at a file's turn (design D3 step 5). It takes the live record, stack, framing, face
      choice and provider, and the naming, folder, overwriting and committed qualities snapshotted at Save. The
      destination and format come from `destination_for`, and the quality from `quality_for` for a lossy format and
      `None` for a lossless one. Verify with unit tests:
      - WebP at a committed 70 gives `Some(70.0)`;
      - PNG gives `None`;
      - a browsed folder gives a destination inside it;
      - Preserve on a NEF gives TIFF.

## 2. Seams (`gui`)

- [x] 2.1 Make `enhancements::progress::Mailbox` and `Inbox` generic with `T = InferenceProgress` as the default
      (design D2), leaving the canvas run's callers unchanged. Verify that the existing progress and run tests pass
      unchanged, and add a unit test that posting `Enhancing(0.4)` then `Writing` leaves `Writing` as the latest.
- [x] 2.2 Add `Backend::export(ExportRequest, Mailbox<ExportProgress>, CancellationToken) -> Task<ExportOutcome>` on
      `Native`, following D2's seven steps in order: `OutputDepth::Source`, `FaceSelection::Detect(choice.keeps)`, the
      stop check after the chain, `Writing`, then `opai::export::write` with `create_parent: false`. Verify with tests
      on a real `Opai` and no operations:
      - a PNG of the framed source is written at its own dimensions;
      - a second export without overwriting writes `_1`;
      - a 16-bit PNG source writes a 16-bit PNG;
      - a token cancelled before the call answers `Stopped` and the folder stays empty;
      - a missing folder answers `Failed(Write)` naming the destination;
      - the only report with an empty chain is `Writing`.
- [x] 2.3 Add `Backend::export` to `Scripted`. It records an `AskedExport` with its request, its mailbox and its
      token, and lets a test post reports and answer it. Verify with a scripted test that a posted `Enhancing` report
      and an answer reach the caller, and that a cancel is visible on the recorded token.
- [x] 2.4 Add `Autopilot::analyse_for_export(path) -> Task<Analysed>` and `Autopilot::stop(path)` (design D4). The
      first joins an analysis in flight or starts a quiet one, which emits no notice and declines nothing on failure.
      Verify with GPUI tests:
      - joining the canvas trigger's analysis asks `suggest` once and answers `Added`;
      - a quiet failure answers `Failed` and emits no `AutopilotEvent`;
      - `stop` answers `Stopped`.

## 3. The batch (`gui` views)

- [x] 3.1 Wire Save, the loop and the drain into `ExportDialog` (design D3, D5), and remove the slice-1 TODO marker.
      Save commits the shown format's draft to Settings and snapshots the choices, then runs the files in order:
      record, provider, Autopilot, faces, request, export. Each report moves the current row, matched by generation.
      Verify with GPUI tests on the scripted backend:
      - Save at a WebP draft of 70 leaves Settings' WebP quality at 70 and the request's quality at 70;
      - four files run one at a time in queue order;
      - a failed second file reads Failed and the third still runs;
      - an unknown-faces face recovery reads Analysing until the detection answers, then Enhancing, and its faces are
        recorded;
      - Autopilot on with no list reads Analysing, then runs the stack it wrote;
      - a canvas run in flight is not stopped by an export.
- [x] 3.2 Draw the running and ended states (design D8): the pills in their stage colours with the Failed pill's icon,
      the current row on `surface-thumbnail` with its 2px bar, the overall bar's fraction, and the title's running and
      ended summaries. Follow the current row with `scroll_to_item` until a wheel or scrollbar press. Verify with GPUI
      tests:
      - the title reads "1 of 4 written · 2 remaining" mid-batch;
      - it reads "3 of 4 written, 1 failed" when ended;
      - only the current row draws a bar;
      - the queue scrolls to a current row below the fold, and stops following after a wheel event.
- [x] 3.3 Lock the dialog and draw the footer per phase (design D6, D7). While running: no close box,
      `Dismiss::None`, `dismiss` refused, every settings control disabled, and Abort and a disabled Save. Once ended:
      Close, and Export again as secondary. Abort cancels the current token or stops the analysis. Verify with GPUI
      tests:
      - Escape while running leaves the dialog up and the batch going;
      - the boxes, selects, switch and slider are disabled while running;
      - Abort while the third of five is Enhancing gives two Done and three Queued with no third write asked;
      - Abort while the second of three is Writing gives that row Done and the third Queued;
      - Export again gives every row Queued, the idle summary, and Cancel and Save;
      - dropping the dialog while running cancels the current token.

## 4. Strings (`gui`)

- [x] 4.1 Add the i18n keys from design D10 to all fourteen `gui` locales, copied from `gui_tauri`'s locales and
      converted to `%{x}`. Verify with the existing locale-completeness test.

## 5. Verification

- [x] 5.1 Run `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test` for the workspace, and verify all
      three pass.
- [x] 5.2 Export for real on macOS, then compare with `gui_tauri` side by side. Run a four-file batch (JPG, PNG, TIFF,
      and a 16-bit PNG) in WebP and Preserve, with one file whose folder refuses the write. Check the files on disk:
      names, `_1` numbering, formats, depths and the WebP quality. Take screenshots of 17c (mid-batch) and 17d (ended
      with one failure) in both applications, running one at a time and quitting each before starting the other.
      Verify that the pills, bars, current row, title and footer match, and record any gap that is left, including
      the instant versus smooth follow.
      Recorded (2026-12-05, macOS, Auto): files on disk correct (WebP at the upscaled sizes; Preserve wrote
      `a-photo_1.jpg`, `b-photo_1.png` and a 16-bit `d-deep16_1.png`; the read-only folder's TIFF failed and wrote
      nothing; Save committed `webp: 35` to the settings). 17c and 17d match `gui_tauri` in pills, colours, current
      row, row and overall bars, title and footer. Gaps left: the written size and reveal control (slice 3, as
      planned); the follow was not visible with four rows, so instant versus smooth is untested side by side (the
      GPUI test covers following); slice 1's format list is clipped at the card's bottom edge and has no checkmark
      on the chosen item, where the reference's extends past the card with one.
