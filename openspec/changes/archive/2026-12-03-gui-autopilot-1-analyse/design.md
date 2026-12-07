## Context

See proposal.md - Why. This is the state of `crates/gui` after the `gui-enhance` series.

**What exists:**
- **The switches.** The sidebar's Autopilot switch writes `settings.autopilot`. Settings' Enhancements page writes
  `settings.autopilot_excluded` (`AutopilotExcluded`, a set over the apply-order families). Nothing reads either one
  for an analysis.
- **The list.** `Enhancements` is a global entity keyed by path and pruned by an observer of `Files`. Its writers answer
  "changed?". `remove` deletes a path's entry once its list is empty, so `get` answers `&[]` both for "never had a list"
  and for "emptied".
- **What the add menu builds.** `new_enhancement(family, record, settings)` uses the default model, its quality and the
  starting amount. An upscale's scale comes from `opai::suggested_scale` on the record's dimensions.
- **Runs.** `enhancements::run::Run` observes `Files`, `Enhancements`, `Faces`, the settings and the setup. It works out
  the run it wants and holds that run's `CancellationToken`. A failure is a `RunEvent` that the shell turns into
  `settings::notify_failure`.
- **Faces.** `faces::record(path, identity, found, cx)` refuses a closed path or a different identity, and writes
  nothing for equal faces. `Backend::detect(path, identity, provider)` runs the same detection a face recovery runs, so
  `opai`'s run store serves whichever asks second.
- **The backend seam.** `images/backend.rs` defines `Backend`. `Native` calls `opai` on the tokio runtime this front end
  owns, and the GPUI tests install a scripted backend.
- **What `opai` publishes:**
  - `Opai::suggest(&Picture, Option<&[Family]>, Option<ExecuteOptions>) -> Result<Suggestions, InferenceError>`.
  - `Suggestions { suggested, incomplete }`, in `Family::APPLY_ORDER`.
  - `Suggestion::Upscale { scale }`, which carries the scale. Every other arm is a unit.
  - `Suggestion::FaceRecovery`, which is answered only where some face is `restorable`.
  - `Cancelled` and `Shutdown`, the errors a stopped analysis answers with.

**The reference** is `gui_tauri`'s `hooks/useAutopilot.ts` (`analyse` and the trigger), `stores/autopilot.ts` (the
in-flight map and `declined`), `EnhancementList.tsx` (`AnalysingRow`) and `src/autopilot.rs`.

## Goals / Non-Goals

**Goals:**
- Meet every `gui-autopilot` requirement that does not depend on Export, Crop or analytics.
- Port behaviour, not mechanism. The reference names each analysis with a string and stops it across IPC. Here the
  window holds the token.

**Non-Goals:**
- **Export, framing and analytics** (see Slices).
- **Any change to `opai`.** Its analysis, signals, scale ladder and restorable rule are used as they are.
- **Showing an analysis on the progress chip.** The spec forbids it.

## Decisions

### D1. A global `Autopilot` entity owns the in-flight set and the trigger

```
Autopilot {
    analysing: HashMap<PathBuf, InFlight>,  // one per photograph at most
    declined:  Option<PathBuf>,             // the current photograph whose analysis just failed
    seen:      (Option<PathBuf>, bool),     // current path and switch as the last pass saw them
    _observers: [Files, Enhancements, settings, setup],
}
InFlight {
    generation: u64,
    identity:   String,              // the bytes asked about, for the follow-up face detection (D4)
    provider:   ExecutionProvider,   // the processor asked on, for the same detection
    cancel:     CancellationToken,   // cancelled when the entry is dropped
    landing:    Option<Task<()>>,    // awaits the answer; taken and detached while it is applied
}
```

The setup is observed through `follow_setup`, which the shell calls once it holds the setup entity, as `Run`'s is.

`Autopilot` follows `Run`'s pattern: it is one entity, every input is observed, and every notification re-evaluates
one function, `wanted(cx)`. The pass runs these steps in order, ported from `useAutopilot`:

```
 0. current path or switch differs from `seen` (switched on)  -> clear `declined`
 1. Autopilot off                     -> stop all; done
 2. setup not Ready / no current file / no identity  -> done
 3. current photograph in `analysing` -> done      (coming back asks nothing new)
 4. Enhancements::has_list(current)   -> done      (analysed once; emptied counts)
 5. declined == current               -> done      (no retry loop)
 6. analyse(current)
```

**Closing a photograph.** The `Files` observer drops every in-flight entry whose path is no longer open. Dropping the
entry cancels its token and drops its task. This is the same single rule that prunes `Enhancements` and `Faces`, so
*Close*, *Close all* and every other route are covered.

**Nothing is stopped as a side effect of re-evaluation.** Only the close prune and step 1 stop analyses. The reference
documents the bug the other way caused: the list being written, or the user moving off, stopped the analysis.

*Alternative: fold the trigger into `Run`.* Rejected. A run is one at a time and is displaced by the next one.
Analyses are many at a time and never displace each other or a run. Sharing an entity would put both rules in one
`wanted`.

### D2. Ownership checks use a generation number

`analyse` stamps the entry with a fresh generation and spawns:

```
backend.suggest(SuggestRequest { path, identity, families, provider }, cancel.clone())
   |
   v   back on the GPUI thread
 ours()?  -- entry for `path` exists AND carries this generation
   no  -> drop the answer (stopped, closed, or switched off then back on)
   yes -> apply (D4), then remove the entry, in the same update
```

The token alone cannot tell an old analysis from a new one. If the user switches off and on again, a new analysis
starts, and the old answer can still land, because stopping is cooperative. The generation tells them apart, as `Run`'s
generation does.

**The list is written before the entry is removed, in one update.** Removing the entry first would give one
notification in which the photograph has neither a list nor an analysis, and step 6 would start a second analysis.
The reference writes in this order for the same reason.

### D3. `Enhancements` keeps an emptied list, and answers `has_list`

`remove` no longer deletes the map entry when the list becomes empty. A new `has_list(path)` returns `contains_key`.
`get`, `contains`, `find` and `prune` are unchanged, so every existing reader sees the same `&[]`.

A new writer, `add_all(path, entries) -> bool`, inserts each entry by the same apply-rank rule `add` uses. It skips a
family already present, and **it creates the entry even for an empty `entries`**. That is how "needs nothing" becomes a
list. It answers whether anything changed, so one notification covers the whole batch.

*Alternative: a separate `analysed: HashSet<PathBuf>`.* Rejected (decided in explore). It would be a second set,
pruned by a second rule, that has to agree with the first. The map entry already says what the spec means by "has had
a list".

### D4. Applying an answer

```
families = Family::APPLY_ORDER minus settings.autopilot_excluded   (read when asking)
answer   = Suggestions { suggested, incomplete }
incomplete.is_some()  -> tracing::warn!(reason); not reported to the user
entries  = suggested.map(|s| new_enhancement(s.family(), record, settings)   (read when applying)
                             .with_scale(scale) if s is Upscale { scale })
           .filter_map(..)   // a family with no resolvable model is dropped and logged
Enhancements::add_all(path, entries)
if FaceRecovery in entries -> backend.detect(path, identity, provider) -> faces::record(..)
```

- **The exclusions are read when asking and the models when applying**, as the reference does. The answer is for the
  framing and families that were asked. The models are the user's current preference.
- **`record` is the file record of the analysed path**, looked up again when the answer lands. A path no longer open
  fails `ours()` first. If the file was rewritten since, its identity differs, the backend refuses it, and the analysis
  fails as unreadable.
- **The follow-up detection** (decided in explore) is a separate task. It is not part of the in-flight entry, so the
  analysing row does not wait for it. It cannot be stopped, like the picker's own detection in slice 5. `faces::record`
  refuses a closed path or a changed identity. A failed detection records nothing and is logged. The face recovery then
  detects in its run and reports any failure there, as `gui-autopilot` requires.
  - **Cost.** With the cache mode *Memory* or *Disk*, `opai`'s run store serves this detection from the analysis's own
    detection. With *None*, it detects a second time. Slice 5 accepted the same exception for the picker.
- **The run follows on its own.** Writing to `Enhancements` notifies `Run`, which then asks for the chain as for any
  other edit.

### D5. Failure, decline and the notice

`backend.suggest` answers `Result<Suggestions, SuggestError>`, where `SuggestError` is `Stopped` or `Failed(String)`:
- **`Stopped`**, or an answer whose generation is stale: nothing is reported and nothing is written.
- **`Failed`**: the reason is logged, and `Autopilot` emits `AutopilotEvent::Failed`. `app.rs` subscribes to it as it
  does to `RunEvent` and calls `notify_failure("autopilot-failed-notice", t!("errors.autopilotFailed"))`. If the path
  is still current, it becomes `declined`. No list is written, so the photograph is analysed again once step 0 clears
  the decline.
- **`Stopped` while the entry is still ours** (the window did not stop it; in practice `opai` going down under it):
  nothing is reported, but the path is declined like a failure when it is still current. Without this, the trigger
  would ask again at once, be stopped again, and loop.

`Native::suggest` maps the errors like this:
- `opai`'s `Cancelled` and `Shutdown`, or any answer after the token was cancelled, become `Stopped`.
- A source that cannot be loaded or verified (`load_verified`, as for a run) becomes `Failed` with its reason.
- Every other error becomes `Failed`.

### D6. The analysing row is drawn by the sidebar, in place of the list

`sidebar.rs` already asks `row::list(path, cx)` for the current photograph. It now asks
`autopilot::is_analysing(path, cx)` first. When that is true, it draws `autopilot::row(cx)` instead, and the list,
including any entry added by hand during the analysis, is hidden until the analysis ends. This matches screen 04 and
the reference.

The row's metrics and colours come from `EnhancementList.tsx`'s `AnalysingRow` and screen 04:
- **Padding:** 12/16/12/40, with a 16px gap, and a 16px top margin that sets the row further from *Add enhancement*
  (asked for on review; `gui_tauri` has none).
- **Ring:** 22px with a 2px border in `border`, its top edge in `success_bright` and its right edge in `activity`,
  turning once every 1s, linearly (Tailwind's default `animate-spin`, which `gui_tauri` uses).
- **Label:** 14px bold `primary`.

The sidebar subscribes to `Autopilot` so the row comes and goes with the entity. It has an accessible role of status,
as the reference's `role="status"` does.

GPUI-Kit order, as the project config requires:
1. **Kit's styled spinner** (`gpui_kit::component`), if there is one and its ring colours and size can be set through
   its refinements.
2. **Otherwise its base primitive.**
3. **Otherwise a raw `div` ring** with a rotation animation (`with_animation` and `Transformation::rotate`). Both of
   the first two options must be named as tried, with what they could not reproduce (two border colours on one ring
   is the likely gap).

### D7. The backend seam

```rust
fn suggest(&self, request: SuggestRequest, cancel: CancellationToken, cx: &mut App)
    -> Task<Result<Suggestions, SuggestError>>;
```

`SuggestRequest { path, identity, families: Vec<Family>, provider: ExecutionProvider }` is built only from the record
in `Files`, as `RunRequest` is.

`Native` loads the picture through the same `load_verified` a run uses, so a decode kept for the canvas is reused, and
calls `opai.suggest(&picture, Some(&families), Some(ExecuteOptions { provider, cancel, .. }))`. It runs on the
front end's tokio runtime, as `enhance` does.

The scripted backend records every asked analysis (its path, families and token) and lets a test answer one. This is
the pattern `AskedRun` and `AskedDetection` use.

## Division across crates

- **`opai`: unchanged.** The analysis, its signals, the scale ladder, the restorable-face rule and the run store that
  makes the follow-up detection free.
- **`gui`:** the trigger, the in-flight set, the decline, turning a suggestion into an entry, the row, and the notice.
  All of it is window state, or reads preferences that only `gui`'s settings hold. The CLI's `--autopilot` already
  builds its own operations from `Suggestions`.
- **`cli`: unchanged.**

**rust-sak:** no feature is used directly. Nothing here is infrastructure. **New crates:** none.

**Sessions, budgets and providers.** An analysis holds no session (`Opai::suggest` says so). Its face detection leases
one through `opai`'s registry for the length of that detection, as the picker's detection does. The provider is the
saved processor, resolved by `opai`, with the CPU as fallback. Stopping an analysis cancels its token. `opai` releases
any lease in flight when the cancelled call returns.

## Risks / Trade-offs

- **[Cache mode *None* detects twice.]** With caching off, the follow-up detection runs the detector again (D4).
  → This is accepted, matching slice 5. It is bounded at one extra detection per analysed photograph with faces.
- **[The list hidden during an analysis.]** A user who adds an enhancement during the analysis does not see it until
  the analysis ends.
  → This is the reference's and screen 04's behaviour, and the entry survives the merge.
- **[An answer for a photograph the user has left.]** It is applied off-screen, and its run starts only when the
  photograph is current again, because `Run` runs only the current image.
  → This is what the spec requires.
- **[Decline looping.]** A photograph that always fails could be retried every time the user moves to it.
  → That retry is what the spec requires ("analysed again the next time"). The decline only stops an immediate retry
  without the user doing anything.
- **[Spinner fidelity.]** A raw ring with two edge colours may not exist in Kit (D6).
  → Compare it side by side with `gui_tauri` on screen 04.

**Platforms.** The design is platform-neutral: no platform API is touched. Verification is planned on macOS with CPU
and CoreML, the only providers available on the development machine. Windows and Linux (CUDA and TensorRT) are not
tested by this slice. The analysis's provider handling is `opai`'s, and its own tests cover it.

## Slices

The `gui-autopilot` series ports Autopilot's analysis (design screens 04 and 04b). Parts of the `gui-autopilot` spec
depend on features `gui` does not have yet. Each of those parts is delivered by the change that ports the feature, not
by a slice here.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-autopilot-1-analyse` | The trigger (current photograph, Autopilot on, never had a list); allowed families; one analysis per photograph; *Analysing image...* row; suggestions added as the menu would add them; faces recorded; failure notice and decline; stops on close and on switch-off | 04, 04b | `gui-enhance` 1–5 (done) | **current** |

Delivered with other features, when they are ported:
- **Export:** the analysis an export asks for, waiting for one already under way, and failures on the export row
  ("A photograph is analysed when..." export exception; "A failed analysis is reported..." export row).
- **Crop:** stopping an analysis on a reframe and asking again at the new framing ("An analysis the user has moved past
  is stopped", the reframe stop), and sending the framing with the request ("An analysis sees the photograph as the
  user has framed it").
- **Analytics:** the `autopilot_run` and `enhancement_added` (source *autopilot*) events.
