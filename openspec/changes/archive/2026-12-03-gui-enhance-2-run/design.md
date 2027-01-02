## Context

See proposal.md - Why. The current state of `crates/gui`:

- **Slice 1 (`gui-enhance-1-stack`, done).**
  - The global `Enhancements` entity holds one list per open image path, in apply order. It is pruned when `Files`
    closes an image.
  - `Enhancement::operation()` builds each entry's `opai::Operation` through the catalogue's seam.
  - Face recovery builds with no faces.
- **The canvas.**
  - `preview.rs` draws both panes from one `Showing` (`images/showing.rs`), which follows the current `ImageRecord`
    and asks the `Backend` for a `Rendition { identity, bound }` of the file.
  - The enhanced pane draws the source and is labelled *Original*.
  - Both panes draw at one normalised `View` (scale and centre as fractions), kept per path in `Views`.
- **Pixels.** `images/backend.rs` has two routes:
  - `Native::render` decodes through the `Decoded` cache (`opai::image::load_blocking`, keyed by identity), reduces
    on the tokio runtime (`pixels::reduce`), and keeps the result in the byte-budgeted `Renditions` cache. It drops
    evicted images from GPUI's sprite atlas.
  - `scripted` is the GPUI-test double.
- **Runtime and handle.**
  - `runtime::handle` gives the tokio handle.
  - The `Ready` global (`setup/mod.rs`) holds the `Opai` handle and the `SupportedProviders` once setup succeeds.
  - `settings::get(cx).processor` is the saved processor, resolved for display through `settings::performance::shown`.
- **Notices.**
  - `ui::tinted_notice` and `window.push_notification` raise a notice.
  - `images::opening::place_notices` keeps notices above the drawer.
- **What `opai` gives.**
  - `Opai::process(&Picture, &[Operation], Option<ProcessOptions>) -> Result<Enhanced, InferenceError>`.
  - `ProcessOptions` carries:
    - `provider`;
    - `depth`;
    - `on_progress: Option<OnInference>` (`Arc<dyn Fn(&InferenceProgress) + Send + Sync>`);
    - `cancel: CancellationToken`;
    - `faces: FaceSelection`.
  - `InferenceProgress` carries `subject` (with `family()`), `stage` (`Installing(Progress)` / `Running` /
    `Cached`) and `chain_fraction`.
  - `Enhanced` carries `picture`, `providers` and `faces: ChainFaces` (`NotAsked` / `Found` / `Failed`).
  - A stop answers `InferenceError::Cancelled`, and a runtime going down answers `Shutdown`. Either way there is
    **no image**.
- **The reference implementation.** `gui_tauri`'s run code:
  - `hooks/useEnhancementRun.ts`, `features/preview/ProgressBar.tsx` and `progressLabelKey` in `lib/enhancements.ts`;
  - the Rust side: `src/enhance/{run,slot,progress}.rs`.

  Its webview workarounds are not ported (see D2, D3 and D6):
  - run ids as strings;
  - the IPC progress thinning;
  - `opai://` result addressing;
  - `release_enhanced` commands.

## Goals / Non-Goals

**Goals:**
- The list drives `opai::process` with the reference's options, one run at a time, stopped by holding its token.
- The enhanced pane draws the latest result with no flash between runs and no partly-enhanced image, labelled
  *Enhanced*.
- The progress chip matches `gui_tauri`'s geometry, label rules and fill.
- Only the latest result is held, and closing its image releases it from memory, the rendition cache and the sprite
  atlas.

**Non-Goals:**
- **Crop.** It is not ported, so no run carries one and the framing requirements are out of scope until it is.
- **Choosing faces or counting them.** The faces a run finds are not recorded (slice 5).
- **Per-image result caches in the window.** A return to an image re-runs, and `opai`'s run cache serves it as
  `Stage::Cached`.
- **Analytics.**

## Slices

The `gui-enhance` series ports manual enhancements (design screens 10, 11, 11b, 12, 13, 14, 14b and 15) end to end.

| # | Change | Delivers | Screens | Depends on | Status |
|---|--------|----------|---------|------------|--------|
| 1 | `gui-enhance-1-stack` | Each image's own enhancement list; the add menu with already-added entries unavailable; sidebar rows in apply order with their info line; remove on hover or focus | 10, 15 | — | done |
| 2 | `gui-enhance-2-run` | The list drives `opai::process`: the enhanced pane draws the result and is labelled Enhanced; progress chip on the canvas; a new run replaces the one in flight; failures reported; the result released when its image closes | (06) | 1 | **current** |
| 3 | `gui-enhance-3-options` | A row opens its options popover, anchored to the row. The popover has: the model tray (HD/SD per model, download-size tip on HD); the upscale scale control (typed value, Max, 1x/2x/4x/Custom); and, for colorization, the model only | 11, 13 | 2 | pending |
| 4 | `gui-enhance-4-intensity` | The amount control (typed % field and slider): Strength for denoise and sharpen (0–300%, 100 marked); Bias for light adjustment and colour balance (−100…100%, 0 marked) | 11b, 12 | 3 | pending |
| 5 | `gui-enhance-5-faces` | Face detection for a face recovery, the face-recovery options with *Select faces (N)*, the Select faces dialog (one box per face, apply or dismiss), and the face count in the row | 14, 14b | 3 | pending |

Out of the series:
- **Autopilot analysis** (screens 04/05) is a series of its own.
- **Colorization's Recolor toggle** (screen 13) is a change of its own. It is not in `gui_tauri` or `opai` and is not
  specified anywhere yet.

**What slice 5 inherits from this one.** Slice 5 replaces `FaceSelection::restorable()` with the user's choice. It
also records the `ChainFaces::Found` faces this slice's outcome already carries, which this slice discards.

## Decisions

### D1. One `Run` entity, in `enhancements/run.rs`, decides when to run

It is a global entity beside `Enhancements`, with `init` and an accessor, following the slice-1 pattern. It observes:
- `Enhancements` (a list edited);
- `Files` (the current image changed, an image closed);
- the settings (the processor changed);
- `Setup` (it became ready).

**The wanted run.** On every notification it computes the run it wants:

```
Wanted { path, identity, operations: Vec<Enhancement>, provider: ExecutionProvider }
```

- `identity` and `path` come from `Files::current()`.
- `operations` is `Enhancements::get(path)`.
- `provider` is the saved processor resolved through `performance::shown` against `Ready::providers`. That is the
  processor the Settings page shows, so a stored choice the machine no longer offers runs as Auto.

**What it does with it:**

| Wanted | Action |
|--------|--------|
| Equal to the run in flight or the one last settled | nothing (a `Files` notify for picking or a drawer change re-runs nothing) |
| `None`: no current image, an image with no identity, an empty list, or no `Ready` | cancel the token in flight; start nothing |
| Anything else | cancel the token in flight; start a new run |

**Each run has a generation number.** An outcome is applied only if its generation is still current. This is the
in-process equivalent of the reference's `mine.current === run`. A displaced run that returns `Ok` anyway, because
stopping is cooperative, is dropped like a stop.

*Alternative:* trigger runs from the views that edit the list, as the reference's hook does inside the canvas
component. This was rejected because GPUI has no effect dependency arrays. Observers on the three models are the
direct equivalent, and they keep the rule "what starts a run" in one place that can be tested without a window.

### D2. The run goes through the `Backend` seam; the window holds the token

`Backend` gains one method:

```
fn enhance(&self, request: RunRequest, reports: Mailbox, cancel: CancellationToken, cx: &mut App) -> Task<RunOutcome>;

RunRequest { path, identity, operations: Vec<opai::Operation>, provider }
RunOutcome  = Enhanced { picture: opai::Picture, faces_failed: bool }
            | Stopped
            | Failed(String)        // the error's Display, for the log
```

**`Native::enhance`** runs on the tokio runtime:
1. Takes `Ready.opai` (cloned), or answers `Failed` if setup never finished.
2. Loads the source through the shared `Decoded` cache (`load_blocking(identity, path)`), so a run reuses the decode
   the canvas already made. An identity mismatch, meaning the file changed since it was opened, answers `Failed`.
3. Calls `opai.process` with the reference's options:

   ```
   ProcessOptions { provider, depth: OutputDepth::Eight, on_progress: Some(mailbox), cancel,
                    faces: FaceSelection::restorable(), ..Default::default() }
   ```

   (`cache` keeps its default, on.)
4. Maps the result:

   | `opai` answers | Outcome |
   |----------------|---------|
   | `Err(Cancelled)` or `Err(Shutdown)` | `Stopped` |
   | any other `Err` | `Failed` |
   | `Ok`, and the token was cancelled meanwhile | `Stopped` (the run landed after being displaced) |
   | `Ok` | `Enhanced`, with `faces_failed` set from `ChainFaces::Failed` |

Operations are built with `Enhancement::operation()` before the request is made. A build refusal, which slice 1
already keeps out of the list, answers `Failed` without calling the backend.

**`scripted`** records each request with its token and lets a test do three things:
- push reports into the mailbox;
- answer `Enhanced` (a solid-colour `Picture` with a given size and identity), `Failed` or `Stopped`;
- observe that a displaced request's token was cancelled.

No GPUI test runs a model.

*Alternatives considered:*
- **Call `Opai::process` from `Run` directly.** Rejected: GPUI tests could not run without models, and it would
  bypass the one seam the window already has to the platform.
- **The reference's string run ids and `cancel_enhance(run)`.** Rejected. The config lists "stopping jobs by string
  name" as a webview workaround to redesign: the window holds the `CancellationToken` itself, and the generation
  number does what the run id did.

### D3. Progress crosses threads as "latest wins", and is drawn at most once per frame

`opai` calls `on_progress` from tokio's blocking threads, up to thousands of times per run.

**The mailbox** is `Arc<Mutex<Option<InferenceProgress>>>` plus an `async_channel::bounded(1)` wake:
- Each report overwrites the slot and `try_send`s a wake. A full channel means a wake is already pending, so the
  extra wake is dropped.
- A GPUI task per run waits for a wake, takes the slot, updates the indicator and notifies. Then it waits one frame
  (`~16ms` timer on the foreground executor) before the next.
- The task is dropped with its run, so a displaced run's reports reach nothing.

This replaces the reference's IPC thinning, which existed to keep messages off the webview bridge. The spec still asks
for "a rate an interface can draw": here that is one redraw per frame at most. No report that matters is lost, because
the chip draws only the latest state, which the slot holds.

**The indicator** the chip draws is `Indicator { label, fraction }`:

```
label    = Downloading(pct)  when stage is Installing(progress), pct = round(progress.fraction * 100)
         | Named(family)     otherwise, with Detection read as FaceRecovery (the reference's REPORTED_AS)
         | Enhancing         before the first report
fraction = report.chain_fraction, 0 before the first report
```

*Alternative:* send every report through `async-channel` unbounded and drain it all. Rejected: it queues thousands of
`Arc<Subject>` clones only to throw all but the last away.

### D4. The chip: `gui_tauri`'s `ProgressBar`, on the app's `ui::Progress`

The chip is drawn by a new `progress_chip` function in `preview.rs`. It is absolutely placed in the canvas:

- **Box:** top 16px, right 16px, 148×32px (`w-37 h-8`), `rounded-lg` (8px), clipped.
- **Shadows:** three stacked drop shadows, 0 1 2 / 0 4 10 −2 / 0 12 28 −8, at 35/45/50% black.
- **Track:** `ui::Progress` filling the box on the `secondary` track, with the indicator at `fraction`.
- **Bevel:** an inset overlay drawn after the track, in a 1px light top edge, a 1px dark bottom edge and an 8% white
  hairline. GPUI has no inset box-shadow, so this is drawn as three bordered overlays.
- **Label:** centred, 13px, medium weight, white, no wrap.
- **Labels by state:**
  - `preview.progress.downloading` with `%{percent}`;
  - otherwise the family's short name: `preview.progress.denoise`, `faceRecovery`, `colorization`,
    `lightAdjustment`, `colorBalance`, `sharpen` or `upscale`;
  - otherwise `preview.progress.enhancing`.

**When it is drawn:** while a run is in flight, which is from the moment `Run` starts one. Its role is a progress
indicator, which `ui::Progress` already brings through Kit's base `Progress`.

`ui::Progress` is the app's existing wrapper on Kit's base `Progress` primitive (config step 2). Kit's styled bar has a
fixed height and cannot be 32px, so the styled component (step 1) does not fit.

### D5. The enhanced pane follows the held result through a second `Showing`

`Showing` learns a second kind of thing to follow:

```
enum Source { File(ImageRecord), Result(Held) }
Held { path, source_identity, picture: opai::Picture }      // picture: Arc'd pixels, cheap to clone
```

- **A file** goes through `Backend::render`, as today.
- **A result** goes through a new `Backend::render_picture(picture, rendition, cx)`. It reduces the picture's pixels
  on the tokio runtime with the same `pixels::reduce`, keyed in the same `Renditions` cache by
  `Rendition { identity: picture.identity(), bound }`.

**`Preview` holds two `Showing`s:**
- **The original pane** keeps the existing one.
- **The enhanced pane** follows `Run::held_for(current path)`. When there is a held result whose source path and
  identity are the current image's, it follows `Source::Result`. Otherwise it draws exactly what the original pane
  draws. No second render is made for the source.
- **The label** reads `preview.pane.enhanced` only while the enhanced pane draws a result.
- **No flash.** `Showing` keeps what it shows until the next rendition lands. Run after run, the previous result stays
  until the new one is reduced, and a stopped run never changes it (D1).
- **Bound and geometry.** The bound comes from `pixels::ladder_bound` against the result's own dimensions, so a 4x
  upscale can be zoomed into at its real detail. The plate is fitted at the result's dimensions. Every result today
  keeps the source's aspect ratio, so the shared normalised `View` lines both panes up.
- **Moving to another image.** The held result no longer matches the current path, so the enhanced pane drops to the
  new source at once. That is the reference's behaviour: a result belongs to the photograph it was made from.

*Alternative:* hold renditions of the result instead of the `Picture`. Rejected: zooming needs larger renditions on
demand, and the full pixels are what a later export reuses.

### D6. Holding and releasing the result, and the spec's webview-shaped requirements

**What `Run` holds.** `Run` holds at most one `Held`: the result of the most recent run that landed.
- **Replaced** when a newer run lands.
- **Released** when `Files` no longer holds its path, through the same prune rule `Enhancements` uses. That covers
  closing that image and *Close all*.
- **What a release does:**
  1. drops the `Picture`;
  2. removes that identity's renditions from `Renditions`, through a new `forget(identity)` on the budgeted cache;
  3. drops the removed images from GPUI's sprite atlas.
- **A run that lands for a closed path** is answered as stopped and not held. Closing the current image changes the
  wanted run (D1), so its generation is stale.

**How the webview-shaped requirements are met by construction:**

| `gui-enhance` requirement | How `gui` meets it |
|---------------------------|--------------------|
| "The enhanced result's pixels are served … by the same route" | A pane reaches the result's pixels through the same `Backend` and `Renditions` cache as a file's, keyed by identity and bound. The run's outcome carries the `Picture` handle (shared pixels, no copy) to the window that owns it, not across a message channel. |
| "Only the most recent enhanced result is held"; "refused as no longer held rather than unknown" | There is no address a pane could hold stale. A pane follows the `Held` value itself, and once it is released, nothing can name it. The refusal cases cannot arise. |
| "The record of produced results is bounded" | No record of produced identities is kept. The only one is `Renditions`, which is byte-budgeted. |
| "A request naming an identity the application has not admitted SHALL be refused" | A request is built from the current `ImageRecord` in `Files`. No other route reaches `enhance`. |

These are recorded as interpretations, not spec changes. `gui_tauri` still ships against the spec's wording.

### D7. Failures are notices; stops are silent

- **`Failed`:**
  - the reason is logged (`tracing::error!`, naming the image path);
  - an error notice is raised with `errors.enhanceFailed`, through `ui::tinted_notice` with the `danger` tint, placed
    as every notice is (bottom centre, clear of the drawer);
  - the pane keeps what it showed.
- **`Enhanced` with `faces_failed`:** logged, and a second notice is raised with `errors.faceDetectFailed`. The result
  is still held and drawn, as in the reference.
- **`Stopped`, or a stale generation:** nothing is logged above debug and nothing is shown.
- **The notice text** is read when the outcome lands, so it is in the window's current language.

### D8. A run needs `Ready`; until then nothing runs

Setup's modal covers the window until `opai` is initialized, so in practice nothing can be added before `Ready`
exists. `Run` still treats a missing `Ready` as "want nothing" (D1). When setup becomes ready, it observes that and
re-evaluates, so the order of events never matters.

## Work division

- **`opai`:** unchanged. `process`, its options, progress, outcome types and `FaceSelection::restorable()` already
  exist.
- **`gui`:**
  - the run controller, the held result and its release;
  - the `Backend` seam methods (`enhance`, `render_picture`) and `Renditions::forget`;
  - the progress mailbox, the chip, the enhanced pane and the notices;
  - the strings.

  All of this is window state. The CLI runs one chain per file to completion and has no current image, no
  displacement and no pane.
- **`cli`:** unchanged.
- **`rust-sak`:**
  - **Used:** nothing new is taken. The run's model fetching and caching are `opai`'s, already on rust-sak's `ai`,
    `fetch` and `memo`.
  - **Not covered:** the progress mailbox and in-memory reduction are GUI plumbing, not infrastructure another
    project would reuse, so they stay local.
- **New crates:** none. `CancellationToken` comes from `opai`'s re-export, and `async-channel` is already a `gui`
  dependency.

## Sessions, memory and execution providers

**Who owns what:**
- **Model sessions:** `gui` owns none. `Opai::process` acquires and releases them per operation inside the run. A
  cancelled run releases its leases as its future unwinds, and `opai` keeps sessions resident for reuse under its own
  15-minute policy.
- **The run itself:** `gui` owns the token and the generation only.

**Memory held by the window:**
- one result `Picture`, up to about a gigabyte for a 4x upscale of a large photograph, which the spec accepts;
- the result's renditions, inside the existing 512 MiB budget.

**Release order:** both go when a later result lands or the image closes. A displaced run's in-flight pixels are
dropped by `opai` when it answers `Cancelled`.

**Execution provider:** the saved processor, resolved against the providers setup reported. `opai` falls back to the
CPU when a provider cannot open a model. `Enhanced::providers` is logged at debug, and nothing is shown for it (the
reference shows nothing either).

## Risks / Trade-offs

- **[A stop is cooperative]** A cancelled run can keep a tokio blocking thread busy until its next tile.
  → `opai` checks the token between tiles, and its outcome is dropped by generation. This is the reference's
  behaviour.
- **[Two results in memory, briefly]** While a new result is reduced, the previous `Held` is still referenced by the
  enhanced pane's shown rendition.
  → Only the rendition (screen-sized) outlives the swap. The old `Picture` drops when `Held` is replaced.
- **[Same-aspect assumption]** The shared `View` assumes the result keeps the source's aspect ratio. Every published
  family does today.
  → Crop, which changes shape, is specified to drop the result first. The crop port keeps that.
- **[Face recovery without a choice]** Until slice 5, every face the default selection keeps is restored, and the user
  cannot exclude one.
  → The row shows *Athens, HD* with no count, as slice 1 left it. Slice 5 adds the choice.
- **[Settings drafts]** Only the saved processor triggers a run, never the dialog's draft. This matches the reference's
  fix, which stopped clicking through Performance radios from restarting runs.

## Validation

- **Platform:** validated on macOS (Apple Silicon). The real run is exercised on CPU and on CoreML, chosen through
  Settings, on `fixtures/test.dat`, and the screenshots are compared with `gui_tauri`.
- **Untested:** Windows and Linux, with CUDA and TensorRT, are not tested for this slice. It adds no platform-specific
  code: the provider is passed through to `opai`, which owns provider resolution and fallback.
