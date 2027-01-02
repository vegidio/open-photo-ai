## Context

See proposal.md (Why). Facts this design rests on, observed in the code:

- **The run** (`gui/src/enhancements/run.rs`):
  - `Run` observes files, framings, enhancement lists, faces and settings. On every notification it computes a
    `Wanted { path, identity, crop, operations: Vec<Enhancement>, provider, choice }`.
  - A different `Wanted` stops the run in flight and starts a new one.
  - It returns `None` for an empty list, so today an image with only a mask never runs.
- **The backend** (`gui/src/images/backend.rs`):
  - `run_chain`, `export_file`, `detect_faces` and `analyse` all read their input through `load_framed`. It decodes
    the file through the shared cache, then frames it with `cropped`, which derives the framed identity
    `identity_of(picture.identity(), crop)`.
  - A chain is then one `Opai::process` call. The run is at 8 bits; the export is at `OutputDepth::Source`.
- **The mask store** (`gui/src/removal/store.rs`):
  - `Masks` holds `Kept { mask: Arc<Mask>, covered }` per open path.
  - It is deliberately its own entity, so that the run and Autopilot never observe it ("changes no output by
    construction").
  - `REMOVAL_MODEL = "Dubai"` is a placeholder.
- **Enhancements are `Copy`** (`Enhancement { family, model, amount }`) and cannot carry a mask. Object Removal is
  therefore not an entry in the enhancement list, and the list (`ENHANCEMENTS`, `ENHANCEMENT_ORDER`) is the seven
  families a user adds from the menu.
  - The menu maps its index `n` to `ENHANCEMENTS[n-1]`, with Object Removal at index 0.
  - `ModelChoices` and `AutopilotExcluded` are indexed by `ENHANCEMENT_ORDER` position.
- **`opai` (slice 5) already offers everything the GUI needs:**
  - `ParameterValues::with_mask` and the catalogue's `VariantEntry::build`, which yield
    `Operation::ObjectRemoval` without matching on a codename;
  - the operation's identity (dimensions plus an XXH3 digest), so `==` on two operations is cheap;
  - the run store, keyed by input identity plus operation;
  - progress whose `subject` names the family.
- **Faces** are recorded under the identity of the framed pixels (`framings::framed_identity`). `Faces::record`
  refuses a record whose identity is no longer the current one, and a reframe discards them.
- **Analytics:** `events::enhancement_added(family, source)` is sent from the menu and Autopilot, and
  `events::enhancement_removed(family)` from a row's ✕.
- **The design artifact** has the Object Removal dialog (10a, 20a, 20b), but no sidebar row for it and no Settings row.

## Slices

| # | Slice | Delivers | Depends on | Status |
|---|---|---|---|---|
| 1 | `object-removal-1-model` | SlimSAM-77 re-exported at opset 18 (FP32 and FP16), published as Los Angeles | nothing | **done** |
| 2 | `object-removal-2-engine` | `opai`: Los Angeles, generic `Detection<O>`/`execute`, `prepare`, `Silhouette`, `Mask` | 1 | **done** |
| 3 | `object-removal-3-dialog` | `gui`: the Object Removal dialog, a per-image mask, brush, zoom, undo, and a row that changes no output | 2 | **done** |
| 4 | `object-removal-4-auto` | `gui`: the Auto tool, with hover outline and click to add or subtract | 2, 3 | **done** |
| 5 | `object-removal-5-dubai` | Big-LaMa as `or_dubai_{fp32,fp16}`. `opai`: the Object Removal family, `ObjectRemoval` carrying the `Mask`, the region/crop/grow/feather pipeline, first in the apply order. `imaging`: Gaussian and max filters. | 2 | **done** |
| 6 | `object-removal-6-apply` | `gui`: the mask runs Dubai, before framing, in the run, the export and face detection; the Settings row; the progress label; analytics; screenshots | 3, 5 | **current (this change)** |

## Goals / Non-Goals

**Goals:**

- One place in `gui` turns "an image and its mask" into the photograph every reader starts from: removal, then
  framing. The run, the export and face detection all reach it.
- A mask change is a change to the run wanted, observed like every other input.

**Non-Goals:**

- **Autopilot's analysis** still reads the framed photograph without removal. A mask does not make an image "have
  had a list", and Autopilot never suggests Object Removal. Analysing after removal would make every analysis wait for
  Dubai, to gain almost nothing.
- **A per-image model or quality control on the row** (a model tray like other rows have). There is no design for it.
  The image keeps the default it first got (proposal), and the user changes it by removing and re-applying the mask.
- **A CLI command.** `opai` already supports one, and no part of this slice is needed for it.
- **Persisting masks.** They remain in memory only (slice 3).
- **Changes to `opai`.**

## Decisions

### D1. Removal, then framing: one source loader for every reader

- **`load_framed` becomes `load_source(pipeline, path, identity, removal: Option<Operation>, crop, depth, reports)`:**
  1. Decode, through the shared cache, and check the identity (unchanged).
  2. **If there is a removal,** run `Opai::process(&unframed, &[removal], options)` at the reader's depth, under the
     reader's cancel token, with the reader's progress (D4). The result is the removed photograph. Its identity is
     the one `opai` composes from the file's identity and the removal operation, so `opai`'s run store caches it.
  3. Frame the result with `cropped` (unchanged). The framed identity therefore derives from the removed identity.
- **Who uses it:**
  - `run_chain`, then its own `Opai::process` over the rest of the chain;
  - `export_file`, at `OutputDepth::Source`;
  - `detect_faces`, so that the faces found are those that face recovery will see (gui-faces delta).
  - `analyse` (Autopilot) passes `None` (Non-Goals).
- **Why the split lives in `gui`.** Framing is `gui`'s own code (`images/crop.rs`), and the CLI has no framing and no
  mask. "Remove, then frame, then run" is therefore the GUI composing two `opai` calls around its own framing.
  `opai` gains nothing.
- **Reframing reuses the removal.** The removal's input is the unframed file, whose identity does not change with the
  crop, so step 2 is a hit in `opai`'s run store. The framed identity changes, so the rest of the chain runs again,
  as it does today.
- **Alternatives rejected:**
  - Framing the mask and running removal first in one chain over the framed photograph. The user chose
    remove-then-frame. It also gives Dubai no context beyond the crop, and recomputes the removal on every reframe.
  - Teaching `opai::process` a "framing" step. Framing is not `opai`'s, and the CLI has no use for it.

### D2. The store keeps the built operation, and the model it was first applied with

- **What `Kept` holds:** `{ mask, covered, model: ModelChoice, removal: Operation }`.
- **Building it.** `Masks::set` builds the operation once, through the catalogue seam: `VariantEntry::published`
  (Object Removal, codename), then `build(precision, ParameterValues::new().with_mask(&mask))`. That is the seam
  `Enhancement::operation` already uses, so `gui` never names Dubai.
- **The model:**
  - on a path with no mask, it is Settings' resolved Object Removal choice at that moment;
  - on a path that already has a mask, it is the `model` kept there;
  - it is therefore fixed at first Apply, as an enhancement keeps the model it was added with.
- **Why build at `set`:**
  - The digest is computed once per Apply, not on every `Run::evaluate`. `evaluate` runs on every notification from
    files, framings and settings.
  - `Wanted` can then compare operations by digest, which is cheap.
- **Reading it.** `store::removal(path, cx) -> Option<Operation>` is the accessor the run, the export batch and face
  detection use.
- **`set` answers whether anything changed.** An identical operation (the same digest and model) is not a change and
  does not notify. Applying an unchanged mask therefore starts no run (spec: "Applying the same mask again").
- **The row's model name** comes from `model_options(Family::ObjectRemoval)` for the kept choice, as
  `Enhancement::model_name` does it. `REMOVAL_MODEL` is deleted.

### D3. The run, the export and the faces observe the mask

- **`Wanted` gains `removal: Option<Operation>`,** and `Run` observes `removal::store::masks`.
  - `wanted()` returns `Some` when the list is non-empty **or** the image has a removal.
  - `RunRequest` gains `removal`.
  - The store's module note ("never observed by the run") is rewritten.
- **`Held` gains `removal`.** A held result still belongs to its image across a mask change: the previous result
  stays drawn until the new one lands, as it does for any other enhancement change.
  - `skipped::marked` additionally requires `held.removal == current removal`. Removal runs before every row, so a
    mask change clears every skip mark until the new result lands, by the existing rule "a change to the row or
    before it clears it".
  - Skip marks come from stage 2's tiles only, which line up with the `Enhancement` list. Removal reports no tile
    counts and is never marked skipped.
- **Export:**
  - `export::batch::request` reads `removal::store::removal(&record.path, cx)` at the file's turn, as it reads the
    stack and the framing then.
  - `ExportRequest` gains `removal`.
- **Faces:**
  - The identity faces are recorded under becomes `framings::identity_under(&removed_key, crop)`, where
    `removed_key` is the file's identity folded with the removal's cache tag (`xxh3_string(identity + tag)`), or the
    file's identity where there is no mask. It is used as a key only.
  - The `Faces` entity observes the mask store, and discards an image's faces when its removal changes, as a reframe
    does today.
  - `detect` gains `removal`.
  - The run's `RunOutcome` faces are recorded under the same key, computed from the `Wanted` the run was made for.
- **Alternatives rejected:**
  - Making Object Removal an `Enhancement` list entry. `Enhancement` is `Copy` and keyed by family and amount. The
    list, the menu, Autopilot's lists and the model trays are all built on that. A 12 MB mask does not fit there.
  - Diffing the 8-bit masks in `Wanted`. That compares megabytes per notification, and splits identities that differ
    only below half coverage.

### D4. Progress across two `process` calls

- **Shares.** The two calls report into one indicator, with the shares `opai` uses: N equal shares for N operations.
  For a removal plus k enhancements, N = k + 1.
  - Stage 1 maps `chain_fraction` f to f/N.
  - Stage 2 maps it to (1 + f·k)/N.
  - The result never decreases, and reaches 1 exactly once, as the gui-enhance spec requires.
- **The wrapper.** It rewrites the report's `chain_fraction` and posts it to the same mailbox. The run uses the
  `Mailbox<InferenceProgress>`; the export posts `ExportProgress::Enhancing`.
- **A cached removal** still advances by its whole share without reporting work, which `opai` already does inside
  stage 1.
- **The chip's label.**
  - `Indicator::of` names the report's family.
  - `presented(Family::ObjectRemoval)` returns a new presentation entry, `OBJECT_REMOVAL: Enhancement` (eraser icon,
    `enhancements.objectRemoval.name`, `preview.progress.objectRemoval`), kept beside `ENHANCEMENTS`, not inside it
    (D5).

### D5. Settings: Object Removal's model choice, without joining the seven

- **`ModelChoices` is indexed by `Family::APPLY_ORDER`** (eight families with a model choice), instead of by
  `ENHANCEMENT_ORDER`.
  - `lenient_models` accepts the `object_removal` key.
  - A file without it reads as the default, which is `dubai_fp32`, the catalogue's first precision.
- **`ENHANCEMENTS` and `ENHANCEMENT_ORDER` stay the seven user-added families.** The menu, Autopilot's family list,
  `AutopilotExcluded`, the i18n description test and `skipped::family_name` keep their meaning unchanged.
  - `AutopilotExcluded::set` and `lenient_excluded` ignore Object Removal; `position` already returns `None` for it.
- **The Enhancements page:**
  - It draws the Object Removal row first, from `OBJECT_REMOVAL`, using the same `row` function.
  - The model select works as for any other family (Dubai · HD / Dubai · SD, through `model_options`).
  - The Autopilot cell is empty.
  - "Reset to defaults" on that page clears the choice like the others (`Field::Models` already covers the whole
    `ModelChoices`).
- **i18n:** `settings.enhancements` has no new column. The new keys are `enhancements.objectRemoval.name` (or the
  existing `removal.name` reused), `preview.progress.objectRemoval`, and the description the page's i18n test requires,
  in all 14 locales.
- **Alternative rejected:** Adding Object Removal to `ENHANCEMENTS`. That would shift the menu's index mapping, add
  an Autopilot bit and switch, and make Autopilot request a family it can never suggest. Every consumer would then need
  a filter, where now one table entry suffices.

### D6. Analytics

- **`enhancement_added`.** `RemovalDialog::apply` sends `events::enhancement_added(Family::ObjectRemoval,
  EnhancementSource::Manual)` when the path had no mask before the Apply. The menu uses the same source value.
- **`enhancement_removed`.** The removal row's ✕ sends `events::enhancement_removed(Family::ObjectRemoval)`.
- **No events for edits.** Re-applying an edited mask, and Cancel, send nothing.
- **Spelling.** The family is spelled by `Family`'s serde name, `object_removal`, which the CLI would share.
- **Traces.** The run and the export already have spans ("Each action that starts the library's work is one
  trace"). The removal stage is a child span of the same trace, named `remove_objects`, so that its time can be told
  apart in Grafana (`service_name = opai`).

### Sessions, memory and providers

- **Session.** Dubai's session is `opai`'s, as slice 5 set out: one resident session per (artifact, provider),
  acquired by `process`, and swept 15 minutes after its last use. The GUI holds no session and no model handle.
- **Memory:**
  - **Peak during a run** is the decoded source (cached), the removed photograph (held by `opai`'s run store under its
    own budget, and by the run until framing ends), the framed picture, and stage 2's working set. For a 24 MP 8-bit
    run that is about 72 MB more than today, and it is released when the run ends, apart from the run store's copy.
  - **Per mask in the store:** the 8-bit mask (24 MB at 24 MP, as before), plus the operation's run-length form,
    which is small for masks of a few objects.
- **Provider.** Removal runs on the processor the run, export or detection was asked to use (Settings), with `opai`'s
  measured Dubai profile.
- **Validated against:** macOS on Apple Silicon (M2 Max), CPU and CoreML. **Untested:** CUDA, TensorRT, DirectML,
  Linux and Windows. These use the provider defaults that slice 5 left them on.

## Risks / Trade-offs

- **[Building the operation at Apply blocks the UI thread]** The run-length encoding and the XXH3 hash are linear in
  pixels, about 24 M bytes at 24 MP. → A task times `Masks::set` in release on a 6000×4000 mask. Above 16 ms, the
  build moves to the background executor, and the store records the mask when the build lands.
- **[The removed photograph doubles memory on very large files]** → It is held only while framing. The run store's
  copy is bounded by its existing budget and disk fallback.
- **[A mask outside the crop costs a removal that is not seen]** → This is accepted as the cost of the user's choice
  (D1). Regions do not depend on the crop, and the result is cached across reframes.
- **[Face choices made before a mask change are lost]** Faces are discarded on a mask change, as on a reframe, so a
  choice made in the picker resets. → This is accepted, and consistent with reframing. A face that may have been
  removed cannot keep a choice.
- **[The Settings row and the sidebar row have no design reference]** → They reuse the existing row components
  unchanged. The screenshot task records them for the user to judge against the neighbouring rows.

## Migration Plan

- **Settings file:** `models` may gain `"object_removal": "dubai_<p>"`. Older files read as the default. An older
  version reading a newer file drops the unknown key with a warning, as `lenient_models` does today.
- **Masks are not persisted,** so there is nothing to migrate.
- **Rollback.** Revert the slice. The mask then changes no output again.
