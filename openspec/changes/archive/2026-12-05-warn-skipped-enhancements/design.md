## Context

The guard is in `crates/opai/src/models/filter.rs`, the cross-family filter pipeline that denoise and sharpen both
run. Its per-tile closure runs the model, and if `Guard::accepts` refuses the output it tries the rescue, which only
Stockholm has. If the rescue fails too, it copies the tile's input into the output. The only record of this is the
`#[cfg(test)]` statics `GUARDED` and `RESCUED`, so a production run cannot tell that it kept anything.

What leaves the pipeline is a bare `DynamicImage`, through `ImagePipeline::run`. It has five implementations: the
filter, upscale's passes, Osaka, colorization, and the test fake in `pipeline/mod.rs`. The chain driver
(`inference/process/mod.rs`) gathers each operation's result into `Enhanced { picture, providers, faces }`. It also
stores each prefix in the run cache as PNG bytes through `rust_sak::memo`, and walks stored prefixes forward without
decoding them.

On the GUI side, `enhancements/run.rs` keeps one `Held` result for the current image. `enhancements/row.rs` draws
each row, and `export/` runs `opai::process` once per queued file. `ui/tooltip.rs` already wraps Kit's styled
`Tooltip` and base `TooltipOverlay`, with an inverted tone and a red danger tone; the red tone is what the export
Failed pill uses.

## Goals / Non-Goals

**Goals:**
- Report each guarded operation's tile counts from `opai`, including for steps served from the cache.
- Apply the "every tile kept" rule in `gui`, and draw screens 06b and 16f.

**Non-Goals:**
- Adding a guard to any model that doesn't have one, or changing a threshold.
- Retrying a skipped operation with another model automatically.
- The metadata warning that the 16f mock uses as its example.

## Decisions

### Division across crates

| Crate | Owns |
|-------|------|
| `opai` | Counting tiles in the filter, carrying the counts out of the pipeline and into `Enhanced`, and storing them in the cache. |
| `gui` | The rule `kept == tiles && tiles > 0`, and when a mark applies to a row. Also the sidebar warning state, the export Warning stage, the tooltips and the strings. |
| `cli` | Nothing. |

The counts are a fact about the run, so both front ends would want them, and they belong in `opai`. "Skipped" is a
presentation rule that the user chose to keep in the front end. `opai` deliberately offers no `is_skipped()` helper,
so that the rule has only one home.

### The counts leave the pipeline with the picture

`ImagePipeline::run` returns `Ran { image: DynamicImage, tiles: Option<TileCount> }` instead of a bare image.
`TileCount` is public and `Copy`, and holds `run: u32` and `kept: u32`. The filter counts with two local counters in
its tile closure. A tile counts as kept only on the path that copies its input, so a tile the rescue saves is not kept.
Every other implementation returns `tiles: None`.

Alternatives considered:
- **Promote the test statics.** They are process-global and shared across concurrent runs, so they cannot say which
  run they describe.
- **Add an out-parameter or callback to `run`.** That is the same signature change as a return value, and a callback
  that an implementation forgets to call fails silently. With a return value, every implementation has to state
  `None`.

### `Enhanced` gains `tiles: Vec<Option<TileCount>>`

The vector has one entry per operation, in apply order, and an empty chain gives an empty vector. It is a plain field
on a struct that already promises source compatibility to callers that destructure with `..`. Code that builds an
`Enhanced` with a struct literal still has to name the new field. The name says what it
holds and makes no judgment. It is not part of the picture's identity.

### The cache stores a small envelope ahead of the PNG

A stored picture entry becomes:

```
+----------+---------+-----------+----------------------------+-----------+
| magic(4) | ver(1)  | flag(1)   | run(u32 LE) kept(u32 LE)   | PNG bytes |
+----------+---------+-----------+----------------------------+-----------+
                       0 = no counts (the 8 count bytes are absent)
```

`put_later` writes the header, and `get_bytes` callers split it off. The forward walk already reads every hit's bytes,
so it reads each hit's header there and records that step's counts without decoding the PNG. Bytes that don't start
with the magic and version are treated as a miss, which runs the step again and overwrites the entry. The existing
rule that a picture entry and a measurement entry can't be read as each other still holds, because the measurement
(JSON) encoding is unchanged and JSON can't begin with the magic.

Alternatives considered:
- **A sidecar key per step.** That is two writes that can disagree, and one more lookup per step on every walk.
- **Not caching skipped steps.** The user rejected this: every downstream edit would re-run the failing model.

`rust-sak`: `memo` stores opaque bytes and needs nothing new. The envelope is this cache's own encoding, so it is
local code, beside the encoding the cache already owns in `cache.rs`. It isn't general enough to be worth adding to
`rust-sak`.

### When a mark applies to a row (gui)

`Held` gains the operation list it was made with, and its `tiles` report. Row *i* is marked only if `held.operations[..=i]`
equals the current list's first *i+1* entries, the framing matches, and `tiles[i]` reports every tile kept. This keeps
a skipped Denoise marked while a later Upscale is re-run, which is common when someone drags a slider. It also clears
the mark as soon as the Denoise itself changes. Clearing every mark whenever a new run starts was considered and
rejected, because the warning would flicker on every slider drag.

### Row layout and tooltips (gui)

- **Row:** the warning state is a variant of the existing row in `row.rs`. The tint, glyph colour and info-line colour
  come from the theme's warning token where one matches 06b's `#facc15`, and from a named constant otherwise, in the
  way `tooltip.rs` documents `RED_600`. The icon is Kit's bundled Lucide `triangle-alert`, at 16px.
- **Hover:** the trailing slot becomes a horizontal pair. When the row is not hovered, the warning icon fills the
  remove control's slot. When it is hovered, the remove control takes the slot and the icon sits to its left with a
  small gap. The remove control keeps its existing reveal, emphasis and focus behaviour unchanged.
- **Sidebar tooltip:** `ui::tooltip::hover` in the existing inverted tone. It is placed below the icon and aligned to
  its end, with the arrow on the top edge and 264px wide, as in 06b. If the helper can't align the bubble to the end,
  that alignment is added to `HoverOptions`. This is not raw GPUI.
- **Export tooltip:** a new `Tone::Warning` in `ui/tooltip.rs`, with a yellow bubble and dark text, 300px wide and
  placed to the left as in 16f. It uses the same hover path as the Failed pill, minus the copy-on-click.
- **Strings:** `enhancements.skipped.line` ("%{model} skipped"), `enhancements.skipped.tip`
  ("%{model} can't process this image, so it was skipped. Another %{family} model may work.", the one tooltip
  message, in place of 06b's longer sentence), `export.queue.warning` (beside the existing `export.queue.done` and
  `export.queue.failed`), and `endedWarned` / `endedFailedWarned` variants of the
  export title. All of them go in all 14 locales under `crates/gui/locales`. The family name in the tooltip uses the
  existing family display string.

### The frozen `gui_tauri` gains one line in two test helpers

`crates/gui_tauri` is frozen, but two of its test helpers build an `Enhanced` with a struct literal:
`enhance/test_support.rs` and the `tests` module of `export/run.rs`. With the new field they no longer compile, and
`cargo test --workspace` fails. Each gains exactly `tiles: Vec::new(),`, which is the only edit made to the crate. The user approved this exception during implementation. No
production code and no behaviour change: `gui_tauri` ignores the field.

Alternatives considered:
- **`#[non_exhaustive]` or a constructor on `Enhanced`.** Either still edits `gui_tauri`, since its helpers would
  have to call the constructor, and it changes `opai`'s public API for the sake of a crate that is about to be deleted.
- **Excluding `gui_tauri` from the workspace tests.** That hides the frozen reference's own tests, which still guard
  it while it is the side-by-side reference.

## Risks / Trade-offs

- [No real photograph is known to trip every tile] → Tests force it with the fake session in
  `pipeline/test_support.rs`, extended so it can diverge on every tile. Visual checks use a GUI test hook, or a debug
  build flag, that marks a row skipped. If the user has a sample photo, it is run once on CPU and CoreML as a live
  check.
- [Every cached entry misses once after the upgrade] → This is a one-time cost of one re-run per step, and the
  entries expire within 24 hours anyway.
- [`ImagePipeline::run`'s signature change touches five implementations] → The change is mechanical. Four of them
  return `tiles: None`.
- [The new visuals have no `gui_tauri` reference] → Screens 06b and 16f are checked against the design artifact. The
  unchanged parts of each row and each queue row are still compared side by side with `gui_tauri`.

## Validation

All of this is CPU-side logic, so execution providers make no difference to it. The `opai` tests run on the CPU with
the fake backend. The GUI is checked on macOS. Windows and Linux are not checked by hand, and nothing in the change is
platform-specific.
