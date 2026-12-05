## Context

See proposal.md - Why. This is the state of `crates/gui` after slices 1–4.

**Running a face recovery:**
- `images/backend.rs`'s `run_chain` passes `FaceSelection::restorable()`. `opai::process` detects inside the run, maps
  the detection into the chain's first slot of the progress bar, and answers `Enhanced { faces: ChainFaces }`.
- `backend::outcome` keeps only "did detection fail" (`faces_failed`). It discards `ChainFaces::Found`.
- The chip already reads a `Family::Detection` report as Face Recovery (`progress::Indicator::of`).

**The entry and its panel:**
- A face recovery's entry is `Amount::None`. It builds Athens at the catalogue's default fidelity, `Fidelity::MAXIMUM`,
  and its row reads `Athens, HD`.
- Its options panel (`enhancements/options.rs`) draws the model tray alone. The `match` there is where the body is
  chosen by family.

**Patterns this slice follows:**
- **Per-image state:** `Enhancements` (a global entity keyed by path, pruned by an observer of `Files`) and
  `images/views.rs`.
- **Dialogs:** `ui::modal` (Kit's base `Dialog`, controlled by the caller), drawn by `Shell` from its `Modal` enum.
  Backdrop presses are turned off for every dialog today.
- **Plurals:** `i18n::t_plural_with` resolves i18next's `_one`/`_other` suffixes, so `faces_partial_one` resolves from
  the key `enhancements.faces_partial`.

**What `opai` publishes:**
- `Face` (`Copy + Eq + Hash`), with `bounding_box()` and `restorable()`;
- `Faces`;
- `FaceSelection::Detect(SelectFaces)`, where `SelectFaces` is `Arc<dyn Fn(usize, &Face) -> bool + Send + Sync>`;
- `Opai::execute(&Picture, &Analysis, Option<ExecuteOptions>) -> Executed<Faces>`;
- `Detection::for_face_recovery()`.

**The reference:**
- `gui_tauri`'s `stores/faces.ts`, `lib/faces.ts`, `features/faces/{SelectFacesDialog, FaceBoxes, useFaceSelection}`
  and `features/enhancements/{FaceRecoveryOptions, EnhancementRow}.tsx`;
- `crates/gui_tauri/src/faces.rs` (`FaceChoice`, `face_key`, `detect_with`).

**Crop is not ported.** Every image is "framed" as its whole photograph, so the framing that faces are found at is
always the identity framing.

## Goals / Non-Goals

**Goals:**
- Make the run restore exactly the faces the user chose, counted in the row and chosen in a dialog that matches
  screens 14 and 14b.
- Hold the choice as exceptions to `opai`'s default, keyed by face, so a detection never writes a choice and a choice
  never needs a framing rule.

**Non-Goals:**
- **Framing.** Keying faces by framing waits for crop. The store is shaped so that crop adds a framing beside the
  faces, not a new store.
- **Autopilot's detection**, and silencing the chip for it. Autopilot is not ported.
- **Stopping the picker's detection.** As in the reference, it cannot be stopped.

## Slices

The `gui-enhance` series ports manual enhancements (design screens 10, 11, 11b, 12, 13, 14, 14b and 15) end to end.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-enhance-1-stack` | Each image's own enhancement list; the add menu with already-added entries unavailable; sidebar rows in apply order with their info line; remove on hover or focus | 10, 15 | — | done |
| 2 | `gui-enhance-2-run` | The list drives `opai::process`: the enhanced pane draws the result and is labelled Enhanced; progress chip on the canvas; a new run replaces the one in flight; failures reported; the result released when its image closes | (06) | 1 | done |
| 3 | `gui-enhance-3-options` | A row opens its options popover, anchored to the row. The popover has: the model tray (HD/SD per model, description tip); the upscale scale control (typed value, Max, 1x/2x/4x/Custom); and, for colorization, the model only | 11, 13 | 2 | done |
| 4 | `gui-enhance-4-intensity` | The amount control (typed % field and slider): Strength for denoise and sharpen (0–300%, 100 marked); Bias for light adjustment and colour balance (−100…100%, 0 marked) | 11b, 12 | 3 | done |
| 5 | `gui-enhance-5-faces` | Face detection for a face recovery, the face-recovery options with *Select faces (N)*, the Select faces dialog (one box per face, apply or dismiss), and the face count in the row | 14, 14b | 3 | **current** |

Out of the series:
- **Autopilot analysis** (screens 04/05) is a series of its own, and brings Autopilot's detection.
- **Colorization's Recolor toggle** (screen 13) is a change of its own.
- **Crop** brings framing to faces: it keys the found faces by framing and finds them again on a change of framing.

## Decisions

### D1. A global `Faces` entity, keyed by path, pruned from `Files`

```
Faces { images: HashMap<PathBuf, ImageFaces>, detecting: HashSet<(PathBuf, String)> }
ImageFaces {
    identity: String,           // the bytes the faces were found in
    found:    Option<Vec<Face>>, // None = not known yet; Some(empty) = nobody, or detection failed (gui-faces)
    choice:   FaceChoice,
}
```

The entity follows `Enhancements` (D1 of slice 1), with an observer of `Files` that drops every path no longer open.
That one rule releases faces and choice together on *Close*, *Close all* and every other route.

**`record(path, identity, faces)`:**
- **Refusals:** it writes nothing when the path is not open, or when the open record's identity differs (the file was
  rewritten).
- **Unchanged:** it writes nothing when the same faces are already recorded, so a second answer does not redraw
  anything.
- **Identity changed:** a record whose identity differs from the stored one replaces the whole entry, choice included.
- **Choice:** recording never touches the choice.

**`set_choice(path, choice)`** is called only by Apply.

**`detecting`** stops the picker's detection (D5) from being asked twice for the same bytes.

*Keyed by path, not identity as in the reference:* every other piece of per-image state in `gui` is keyed by path and
pruned from `Files`. Keying by identity would need a second pruning rule. Two copies of one file in two folders each
detect once, and the run store serves the second, so the cost is one store lookup.

*Not on `Enhancements`:* the choice belongs to the pixels, not to the operation (`gui-faces`: removing and re-adding a
face recovery keeps it). An entry also stays comparable to the one the add menu made.

### D2. The run detects. The window records its faces and sends the choice (the reference's design, kept from slice 2)

`gui-enhance`'s "carries the faces it will restore" is worded as detect-then-send. The reference detects inside the
run, and so did slice 2. This table shows how each requirement is met:

| Requirement | How it is met |
|---|---|
| The run restores only the chosen faces, and a skipped face is not in the cache tag | `FaceSelection::Detect(keeps)`: `opai` hands the recovery only the kept faces, and `Faces` folds only those into the tag |
| Not run until the faces are known | The detection runs first, inside the same run. No run ever restores over "unknown" |
| No further detection when faces are known | The run's detection of the same pixels is served by `opai`'s run store. With the cache mode *None*, it detects again, as in the reference |
| One movement of the indicator | `opai::process` already maps the detection into the chain's first slot. One run gives one stream |
| A detection that fails is reported, and the chain still runs | Unchanged from slice 2 (`RunEvent::FacesFailed`). The image's faces are recorded as empty, so the button is unavailable |
| Finding nobody is an answer | `Found(empty)` is recorded as `Some(vec![])`, with no notice |
| Kept after the face recovery is removed mid-detection | Met for the picker's detection, which is not displaced. A run's detection stops with its run, as in the reference |

### D3. `FaceChoice`: exceptions to `Face::restorable`, keyed by bounding box

```
FaceChoice { skipped: HashSet<Rect>, restored: HashSet<Rect> }
keeps(face)  = !skipped∋box && (restored∋box || face.restorable())
after(shown, off, self) -> Option<FaceChoice>   // None where nothing changed (lib/faces.ts choiceAfter)
```

- **The key is `opai::Rect` itself** (already `Copy + Eq + Hash`). `Face::new` quantizes it to 1/100 px, so a
  re-detection gives equal keys. The reference's string `face_key` exists only to cross the webview, and nothing
  crosses here.
- **`after` keeps the faces not shown untouched.** They belong to a framing nobody is at, which is what crop will rely
  on. It answers `None` when the result equals `self`, so Apply without a change writes nothing.
- **The count of chosen faces is one function**, `chosen(found, choice)`. The row, the button, the dialog's Apply and
  the run all go through `keeps`.

### D4. The choice joins `Wanted`, but only when the list restores faces

`Wanted` gains `choice: Option<FaceChoice>`:
- it is `Some` only while the list has a face recovery;
- it is `None` otherwise.

A choice applied on an image with no face recovery therefore does not re-run an upscale. `Run` also observes `Faces`.
When faces are recorded, the choice is unchanged, so `Wanted` is equal and nothing starts. When Apply writes a choice,
`Wanted` changes, and the chain re-runs once.

**The request and the outcome:**
- `RunRequest` gains `choice: FaceChoice`. `run_chain` builds
  `FaceSelection::Detect(Arc::new(move |_, face| choice.keeps(face)))`.
- `RunOutcome::Enhanced` gains `found: Option<Faces>`, taken from `ChainFaces::Found`, and `None` for `NotAsked`.
  `Failed` is recorded as `Some(empty)`, beside `faces_failed`.

When an outcome lands, `Run` records the faces for the run's path and identity before it applies the picture. Only the
current generation's outcome is applied, as today. A displaced run's faces are dropped with it.

*Alternative:* detect first with `Opai::execute`, then send `FaceSelection::AsGiven` with built faces. This was rejected
for the reasons slice 2 gave. It means two requests, two progress streams and two stops, and the reference abandoned
it.

### D5. The picker's detection: a new `Backend::detect` seam

```
fn detect(&self, path: PathBuf, identity: String, provider: ExecutionProvider, cx) -> Task<Result<Faces, String>>
```

**The native backend:**
- It reads the source through the shared decoded cache (as `run_chain` does) and refuses a changed identity.
- It calls `opai.execute(&source, &Detection::for_face_recovery(), ExecuteOptions { provider, ..Default })`.
- It passes no progress callback and no cancellation, as `gui_tauri`'s `detect_with` does with the window's run name
  ignored. The detection is bounded: the detector sees one fixed square.

**The scripted double** records each request and answers on demand, as `enhance` does.

**When it is asked.** The row asks when:
- its options panel is open;
- its family is `FaceRecovery`;
- the image's `found` is `None`;
- `(path, identity)` is not in `detecting`.

**What it does with the answer.** `Ok` is recorded through D1's `record`. `Err` is logged at `warn` and leaves `found`
at `None`, so a later opening asks again. The run's own detection is the one that raises the notice. `detecting` is
cleared either way.

**Sessions and lifetime.** `gui` holds no session. `opai`'s registry leases the detector session for the length of
`execute` and keeps it under its own memory budget. The task runs on the tokio runtime, detached from GPUI by a
foreground task that only records. Closing the image while it runs is harmless: `record` refuses a path that is no
longer open.

### D6. The row's info line and the Faces block

**The info line.** `Enhancement::info_in` gains a `faces: Option<(usize, usize)>` argument (found, chosen). The row
passes it for a face recovery once `found` is `Some`.

| Faces | String | Example |
|---|---|---|
| unknown | `enhancements.infoModel` | Athens, HD |
| all chosen | `infoFaces` with `t_plural_with("enhancements.faces", found)` | Athens, 2 Faces, HD |
| some skipped | `infoFaces` with `t_plural_with("enhancements.faces_partial", found, enabled)` | Athens, 0/2 Faces, HD |

Both plurals are chosen by the *total*, as the reference does.

**The Faces block.** `options.rs`'s `match` gains a `Family::FaceRecovery` arm:
- the tray, then a separator;
- a column with `gap_2p5`, holding:
  - **heading:** *Faces*, 13px;
  - **help:** centred 13px `muted_foreground` at line-height 1.5, with the catalogue's `\n` as the line break;
  - **button:** `ui::Button` in the secondary variant, `h_9`, full width, a 1px `input` border, normal weight, 13px,
    reading `faceSelector.button` with the chosen count. It is disabled while `found` is `None` or empty.

Pressing the button dismisses the panel (the same `dismiss` that Escape uses), then opens the dialog through
`faces::open(path, cx)`. The reference closes the panel first so that only one surface is on screen.

### D7. The Select faces dialog is a `Shell` modal with its own working copy

`faces::open` creates a `SelectFaces` entity held by `Shell`, and `Modal` gains `Faces`. It has the lowest priority
after Settings, so setup and TensorRT always win. The entity holds:
- `path` only. An open path's bytes cannot change without closing it, and closing prunes its faces, so the dialog
  needs no identity of its own. The rendition's identity is read from the open record when the dialog opens;
- `shown`, the found faces copied at open, so a detection landing while the dialog is open changes nothing;
- `off: HashSet<Rect>`, seeded from the stored choice (`!keeps`);
- the rendition task and its image.

**Ways out:**
- **Apply** calls `FaceChoice::after(shown, off, stored)`. It writes through `set_choice` only on `Some`, then closes.
- **Escape, the ✕ and a backdrop press** drop the entity and write nothing.

**Geometry:** the reference's `pictureFit`, in pixels from `window.viewport_size()` on every render.
- **Chrome:**
  - vertical chrome `V = 64 + 2 + 49 + 53 + 4`;
  - frame `F = 6`;
  - horizontal chrome `H = 64 + F`.
- **Picture height:** `min(vh − V, (vw − H) · h / w)`.
- **Card:**
  - `top`/`bottom` 32px;
  - width `min(vw − H, (vh − V) · w / h) + F`, never less than the footer's own width;
  - centred horizontally.
- **The footer's floor** is measured with the text system (the hint's and the Apply label's shaped widths, the 16px
  gap and the paddings). The reference's `min-w-min` is a min-content width, which GPUI does not have.
- **The photograph's `(w, h)`** are the record's dimensions. Where those are unknown, it uses the rendition's decoded
  size, and the card sizes to its content until the rendition arrives, as in the reference.

**The picture:**
- A `Backend::render` of the file at `Rendition { identity, bound: 2048 }` (`FACES_DIALOG_BOUND`) with `Keep::Decoded`,
  so it shares the canvas's decode.
- It is drawn `object-contain` in a box of the photograph's aspect, on the `background` colour with a 2px pad.
- The dialog opens at once, and the pixels fill in.

**The boxes:**
- Absolute children of the picture box, at `relative(share)` left, top, width and height of the photograph's
  dimensions.
- `border_3`, `rounded(px(4))`, transparent fill. The border is `warning` when chosen and `foreground_dim` when skipped.
- Each is a Kit base `BaseButton` with a tab stop and the shared focus ring. Its accessible name is
  `faces.toggleFace` with `number = index + 1` (detector order).
- Its pressed state is exposed if Kit's base button offers one (Radix's `aria-pressed`). If it does not, the task
  records that.
- Operating a box toggles `off`.

**The footer:**
- 52px high, with a top border and `px_3`;
- the hint at 12px in `foreground_dim`;
- a primary `ui::Button` (`h_8`, `px(14)`, semibold 13px) reading `faces.apply` plural by `count = found`, with
  `enabled = chosen`.

**The title bar** is `modal::closable_title_bar(t!("faces.selectFaces"))`.

*Kit's styled `Dialog`* stays rejected for the reason `ui/modal.rs` gives. The dialog is `ui::modal` with D8's
backdrop dismissal.

### D8. `ui::modal` gains an opt-in backdrop dismissal

The Select faces dialog is the only dialog in this design that a stray click answers. In the reference, a press
outside the card discards the choice, unlike Crop/Rotate and Settings.

`overlay`/`stacked` gain a `Dismiss` value in place of `Option<OnDismiss>`:

```
Dismiss::None                 // must be answered (setup, TensorRT)
Dismiss::Escape(OnDismiss)    // today's dismissible dialogs (Settings)
Dismiss::Anywhere(OnDismiss)  // Escape, the ✕ and a backdrop press
```

`Anywhere` sets Kit's `close_on_backdrop_press(true)` and routes the reason Kit reports for a backdrop press to the
same callback. Existing callers switch to `None` or `Escape` with no change in behaviour, and their tests pass
unchanged.

### D9. Strings

| Key | en |
|---|---|
| `enhancements.infoFaces` | `%{name}, %{faces}, %{quality}` |
| `enhancements.faces_one` / `_other` | `%{count} Face` / `%{count} Faces` |
| `enhancements.faces_partial_one` / `_other` | `%{enabled}/%{count} Face` / `%{enabled}/%{count} Faces` |
| `enhancements.faceSelector.title` / `help` / `button` | `Faces` / `You can select individual\nfaces that you want to enhance.` / `Select faces (%{count})` |
| `faces.selectFaces` / `toggleFace` / `hint` | `Select faces` / `Toggle face %{number}` / `Click a box to include or skip a face.` |
| `faces.apply_one` / `_other` | `Apply to %{enabled} of %{count} face` / `…faces` |

All are copied from `gui_tauri`'s fourteen catalogues, with `{{x}}` converted to `%{x}` and `<br/>` to `\n`. A language
with more plural categories in the reference keeps them.

### Where the work sits

| Crate | What |
|---|---|
| `opai` | Nothing new. Its `Face::restorable` decides the default, `FaceSelection::Detect` applies the choice in the run, and `execute` detects for the picker |
| `gui` | The per-image faces and choice, the run's request and outcome, the picker's detection seam, the row, the panel, the dialog, the modal option and the strings |
| `cli` | Nothing. It restores the default faces through `FaceSelection::restorable()` |

**rust-sak:** no feature is used directly. The detector's download and the run store are `opai`'s, on rust-sak's
`fetch` and `memo`. No gap, and no new crate.

## Risks / Trade-offs

- **[A displaced run's detection is wasted]** Adding an upscale while a face recovery is still detecting stops that
  detection, and the new run detects again. The reference behaves the same way. → The detector is one fixed square, and
  a finished detection is served from the run store afterwards. Under cache mode *None*, every run detects. That is the
  cost the user chose.
- **[The picker and the run detect at once]** Opening the panel right after adding a face recovery can run two
  detections side by side, because the run store coalesces only finished results. → This matches the reference. The
  detector is small, and `opai`'s registry leases one session.
- **[The footer's min-content is measured]** A shaped-text measurement can drift from the laid-out row by a pixel. →
  The floor is only a minimum, rounded up. It binds only for a tall, narrow photograph in a short window. The
  side-by-side check (task 5.1) covers one such photograph.
- **[Kit's base button may have no pressed state]** → The box still carries its number as its accessible name, which
  is what `gui-faces` requires. A pressed state is Radix's extra, recorded if missing.
- **[No framing]** The `gui-faces` framing requirements stay unmet until crop. → `ImageFaces` gains a framing beside
  `found` then. The choice needs no change (D3).

## Validation

- **Planned:** macOS on Apple silicon, with the processor at Auto (CoreML) and at CPU, on `fixtures/test.dat` beside
  the running `gui_tauri`.
- **Untested:** Windows and Linux, and the CUDA and TensorRT providers. Nothing in this slice is
  provider-specific: detection and restore are `opai`'s, already validated per provider in `add-face-recovery-*` and
  `add-detection-newyork`.
