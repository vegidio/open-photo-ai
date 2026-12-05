## Context

See proposal.md for why. What is in place today:

- **`settings.rs`** stores `Settings { autopilot, processor, preview_mode }`, which is `Copy`. It is flattened into
  `gui-settings.json` beside the `tensorrt_asked` record (`Stored`).
  - The file is read once by `settings::init` and written atomically in the background by `settings::update`.
    `update` skips the write when nothing changed.
  - `settings::observe*` re-renders a view on change.
  - Unknown fields are ignored. `preview_mode` is read leniently, so an unknown value does not cost the file's other
    fields.
- **`i18n::init`** detects the language from `sys_locale` and calls `gpui_kit::component::set_locale`, which
  switches both `rust-i18n` and Kit. `lib.rs` calls it *before* `settings::init`. `i18n::LANGUAGES` holds the
  fourteen shipped tags.
- **`ui::modal::overlay`** draws an answer-only dialog on Kit's base `Dialog`:
  - Escape and a backdrop press are both off.
  - The backdrop is `black/50` and focus is trapped.
  - There is a 200ms fade in.
  - The setup and TensorRT dialogs use it, and `App::follow_modal` decides which one is up.
- **`preview.rs`** always draws `surface::dotted`, with a comment that the particle field "arrives with the
  background setting".
- **The navbar's** Settings `Button` has no handler.
- **`ui/`** already has `Button`, `Switch`, `Checkbox`, `Slider`, `SegmentedControl` and `tooltip`, on Kit base
  primitives. It has no select and no radio group.
- **`opai::log_path(name)`** resolves the log file's path without creating anything.

The behavioural reference is `gui_tauri`'s `features/settings/`:

- `SettingsDialog.tsx` (the card, footer and Reset);
- `draft.tsx` (the draft);
- `pages.ts` (the page table and its "every preference is on a page" check);
- `SettingsNav.tsx`;
- `rows.tsx` (the card, row and control metrics);
- `GeneralPage.tsx`.

The rest of the reference is in `stores/settings.ts` (defaults and the lenient read), `components/ui/particles.tsx`,
`lib/canvas.tsx` (the canvas's 120 particles) and `lib/logs.ts`.

The design artifact's screen 17 agrees with the reference on General's layout. Where the two differ, the reference
wins.

## Goals / Non-Goals

**Goals:**

- A frame that later slices extend by adding a row to the page table and a page body, and nothing else.
- The draft is unobservable outside the dialog by construction, not by care at each reader.
- Screen 17 pixel for pixel against `gui_tauri`.

**Non-Goals:**

- The Performance, Enhancements, Export and Storage pages, and the preferences only they hold.
- Starting or stopping telemetry.
- An animation of the dialog beyond the existing modal fade.

## Decisions

### D1. Three new preferences in `Settings`, each read leniently

`Settings` gains:

- **`language: Option<Language>`**, `None` until the user saves one. `Language` is a `Copy` newtype over a
  `&'static str` drawn from `i18n::LANGUAGES`, so `Settings` stays `Copy`. It is stored as the tag (`"pt"`) and
  read back by looking the tag up in `LANGUAGES`. A tag the build does not ship reads as `None`, with a warning.
- **`background: Background { Particles, Dotted }`**, default `Particles`. It is stored lowercase, as `gui_tauri`
  spells it. An unknown value reads as `Particles`.
- **`analytics: bool`**, default `true`. A non-boolean reads as `true`.

All three use the `deserialize_with` pattern `preview_mode` introduced, so one bad field never costs the others or
the TensorRT record.

`None` for the language, rather than writing the detected tag, is what keeps "until the user has chosen, follow the
environment" true across launches. A user who has never chosen and later changes their system language gets the new
one. It also gives Reset a clean default: `None`. The draft *displays* `None` as the language that would be
detected now, `i18n::detect(sys_locale::get_locales())`. Saving with the select left on that same language therefore
writes nothing, because the draft's value is still `None`.

*Alternative:* store the detected tag at first launch, as `gui_tauri`'s store effectively does. Refused: it freezes
the first launch's environment into a preference the user never chose.

### D2. The stored language wins at startup

`lib.rs` swaps the order: `settings::init` runs first, then `i18n::init(settings::get(cx).language)`.
`i18n::init` takes the stored choice and calls `set_locale` with it, or with `detect(...)` when there is none.
`i18n::apply(language)` is the one place that calls `set_locale`, used at startup and on Save.

### D3. The draft is an entity owned by the dialog view

`SettingsDialog` is a view created when the Settings button is pressed and dropped when the dialog closes. It holds:

- **`draft: Settings`**: a copy of `settings::get(cx)` taken at creation. Every control writes here and nowhere else.
- **`page: PageId`**: starts at `General`. A new dialog is a new view, so the dialog always opens on General with
  nothing to reset.
- **The pane's scroll handle**, reset to the top on a page change.

The select's open state and highlight live inside `ui::Select` rather than in the dialog, so the widget carries them
wherever it is reused (slice 2's Enhancements page). Focus is the shell's `dialog_focus`, which `ui::modal` traps.

**Save** calls `settings::update(cx, |s| *s = merge(s, draft))`. Then, if the language changed, it calls
`i18n::apply` and `cx.refresh_windows()`. Then it closes. `merge` copies only the fields the surface holds: today
language, background and analytics; slice 2 adds processor. So a value outside the surface's scope that changed
while the dialog was open is not overwritten by the stale copy. This matters for the Autopilot switch, which the
modal hides but which the TensorRT path can change.

**Cancel, the close control and Escape** close without writing. Nothing to discard exists outside the view.

Because `settings::update` is the only path to the store and the file, a draft can be neither observed by the canvas
nor written to disk. "A crash while open loses the draft" holds by construction.

*Alternative:* hold the draft in the `Store` global beside the applied copy. Refused for the reason the reference's
`draft.tsx` gives: every reader would then have to choose a copy, and one that chose wrong would read drafts.

### D4. One page table, read by the nav, the header and Reset

`pages.rs` declares `PAGES: &[Page]`. Each `Page` has:

- `id`;
- `icon`;
- `title` and `description` keys;
- `fields: &[Field]`.

`Field` is an enum naming each surface preference (`Language`, `Background`, `Analytics`, and later `Processor` and
so on). It has two functions:

- `Field::reset(&mut Settings)`, which writes that field's default;
- `Field::copy(from, to)`, which is what `merge` in D3 is built from.

Reset to defaults runs `reset` for the current page's fields on the draft. That means it only ever touches the
current page, and it is a draft by construction.

A unit test asserts that every `Field` variant appears on exactly one page. `Field` is an exhaustive enum, and the
test iterates `Field::ALL` and counts its appearances. That is the reference's `_EveryPreferenceIsOnAPage` and
`pages.test.ts` together.

This slice's table has one row, General. The nav draws whatever the table holds, so slices 2 and 3 add rows and do
not touch the nav.

### D5. The frame: `ui::modal` gains a dismissible variant

`ui::modal::overlay` takes a `Dismiss` option:

- `None`, the setup and TensorRT dialogs, unchanged;
- `Escape(callback)`, which enables base `Dialog`'s Escape and routes it, and the title bar's close control, to the
  callback.

A backdrop press is ignored in both, as the spec requires.

The card is 768x640, `rounded-xl`, on `card`. Inside it:

- **The title bar (`TITLE_BAR`, 48px)** holds "Settings" and a 28px ghost close button with Lucide `x` at 16px.
- **The nav column** is 184px on `#141417` with a right border. Its items are 34px high, radius 6, `px-2.5`,
  `gap-2.5`, 13px text and a 16px icon. The current item is on `accent` with `foreground` text. The others are
  `muted-foreground`, with `accent/50` on hover. The current item carries `aria-current`-equivalent selected state.
- **The pane** has `p-6`, `gap-5` and `overflow_y_scroll` with a thin scrollbar. It holds the header (18px
  semibold, -0.01em tracking, then a 13px `muted-foreground` description) and then the page body.
- **The footer** has `py-3 pr-3 pl-6` and a top border. On the left is Reset to defaults as 13px
  `muted-foreground` link text, which turns `foreground` on hover. On the right are Cancel (secondary) and Save
  (primary), each 36px with `px-5` and a 12px gap.

`App::follow_modal` already decides which modal is up. The settings dialog joins it with the lowest priority:
setup and the TensorRT question win.

### D6. General page controls

**Row metrics** come from `rows.tsx`:

- A card is a 1px `border` with `rounded-lg`, and a rule between children.
- A row is `px-4 py-3.5` with `gap-6`: a 14px label over a 12px `foreground-dim` description, and the control on
  the right.
- A control column is 180x34 at 13px.

They become `settings/rows.rs` helpers: `card`, `row` and `CONTROL`.

**Language select** (`ui::Select`, new):

- It is on Kit's base `Select`. The trigger and the menu both stay on `background` in every state, as the reference
  pins.
- Its accessible label is the row's title.
- The items are `i18n::LANGUAGES`, each shown by its endonym (a new `i18n::ENDONYMS` table copied from the
  reference's `LANGUAGE_NAMES`), sorted by endonym with a plain `str` comparison. That order does not change with
  the active language.
- `ui::Select` is the widget slice 2's Enhancements page also needs, so it is built generic over its items.

**Analytics** uses the existing `ui::Switch`, with the off track on `input` and the thumb on `foreground`, as
`SettingsSwitch` pins.

**Background card** (`ui::RadioGroup`, new):

- It is on Kit's base `RadioGroup` and `Radio`. The whole tile and the label are hit targets.
- The tile is 52px high, radius 6, on `background`, with a 2px outline at -1px offset: `primary` when chosen,
  `border` otherwise.
- The radio is 16px with a 1px `foreground-faint` ring, `primary` when chosen, and an 8px dot.
- The group is named by the card's title.
- The Particles tile draws the particle field (D7) with 40 particles at size 0.4. The Dotted tile draws
  `surface::dotted` at a 16px pitch. `surface::dotted` gains a `pitch` argument, and the canvas keeps 48px.

**Logs** uses a 180x34 outline `ui::Button`, transparent with `accent` on hover. Pressing it:

1. resolves `opai::log_path`;
2. checks that the file exists;
3. calls `cx.reveal_path` on the main thread.

A failed step 1 or 2 is logged with its reason and shown as Kit's `Root` error notification with
`errors.showLogsFailed`.

GPUI's `reveal_path` returns nothing, so a failure of the platform's file manager itself cannot be reported. This is
the parity gap the proposal names. Running on the main thread avoids the macOS abort the reference's `reveal.rs`
documents for off-main-thread `NSWorkspace` calls.

*Kit:* the styled `component::Select`, `component::Radio` and `component::Switch` were tried first, per the
project's order. Their sizes, fills and hover states cannot be pinned to the reference's, which are the specific
pins `rows.tsx` exists to make. So the controls are built on step 2, the base primitives, as `ui::Switch` already
is.

### D7. The particle field is a raw GPUI element

`ui::particles::Particles { quantity, size, color, speed }` is an element that keeps its circles in element state.
It paints each one with `paint_quad` as a filled circle, and asks for the next frame with
`window.request_animation_frame()` only while `window.is_window_active()`. It ports the reference's model exactly:

- spawn position;
- `targetAlpha`;
- the edge fade;
- respawn on leaving the box;
- `speed` and the size distribution.

It also keeps the reference's three changes from upstream: no mouse attraction, its own bounds instead of the
window's, and animating only while focused. A change of bounds respawns the field, as the reference's
`ResizeObserver` does.

The canvas draws it with 120 particles when the saved background is `Particles`, and `surface::dotted` otherwise. It
reads `settings::get`, never the draft.

*Kit:* no styled component or base primitive draws an animated field. Both layers were checked and neither has a
particle, canvas-animation or decorative-surface primitive. So it is raw GPUI, which is step 3. It is decorative: it
takes no pointer events and has no accessibility node.

### D8. Where the work divides

Everything is in `gui`: the preferences, the draft, the dialog, the page, the controls and the particle field.

- `opai` already supplies `log_path`, and the reveal is GPUI's.
- The CLI has no settings surface and no canvas.
- `rust-sak`: no new feature. The settings write already uses `rust-sak::fs`.
- New crates: none.

### D9. Deferred analytics events

`gui_tauri` tracks settings events on Save. `gui` has no analytics, so the Save handler carries a comment naming
them, for the `gui-analytics` port, as `preview_mode_changed` and the TensorRT event do.

## Slices

The `gui-settings` series ports the Settings dialog: screens 17 to 17d, which `gui_tauri` has, and screen 17e
(Storage), which is new.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-settings-1-frame` | The dialog (dismissible modal, nav, scrolling pane, footer); the draft with Save, Cancel and per-page Reset; the page table; General: language select with stored language at startup, analytics switch, background radio tiles, Show logs; the particle field on the canvas and in the tile; `ui::Select`, `ui::RadioGroup`; i18n | `gui-images` series (done) | **current** |
| 2 | `gui-settings-2-processing` | Performance (screen 17b): processor cards built from the providers setup reported, Auto recommended, lenient read of an unoffered provider. Enhancements (17c): per-enhancement default model and precision from the `opai` catalogue, and the Autopilot allow-list in `gui-settings.json` | 1 | pending |
| 3 | `gui-settings-3-export` | Export (17d): per-format quality sliders with typed entry, bounds and lenient read (AVIF 60, HEIC 60, JPEG 90, WEBP 75) | 1 | pending |
| 4 | `storage-1-opai` | In `opai`: run-cache size and clear; installed models grouped by model name (every artifact and its compiled engines) with sizes; a last-used record written by every run, from GUI or CLI; delete a model, refused while it is leased or loaded; the auto-delete sweep run once after setup, skipping models in use | none | pending |
| 5 | `gui-settings-4-storage` | Storage (17e): image cache row with Free cache; models table with Default badge, size, last used and delete, which happen at once with a confirmation; auto-delete switch and days as drafted preferences (default on, 30 days); the `gui-settings` delta that makes the pages five and exempts Storage's actions from the draft | 1, 4 | pending |

Outside this series: the `gui-analytics` port, which starts telemetry from the stored analytics choice and adds the
deferred events.

## Validation

This slice is verified on macOS (Apple Silicon) only.

- **Pure tests** cover:
  - the lenient reads: a missing or unknown `language`, `background` and `analytics` each read as their defaults
    and leave `autopilot`, `processor`, `preview_mode` and `tensorrt_asked` as written;
  - a round trip writes the reference's spellings;
  - every `Field` is on exactly one page;
  - Reset on General restores language `None`, Particles and analytics on, and touches nothing else;
  - `merge` copies only surface fields;
  - endonym order;
  - the particle model's respawn and edge fade.
- **GPUI tests** cover:
  - the Settings button opens the dialog on General;
  - a backdrop press does not close it, and Escape and the close control do, both discarding;
  - Cancel after changing all three preferences leaves the store and the file unchanged;
  - Save writes them, and switches the interface language;
  - the canvas keeps its surface until Save;
  - a page change keeps the draft (exercised with a test-only second page);
  - Show logs with a missing file shows the notice;
  - the dialog does not open over the setup or TensorRT dialogs.
- **By hand:** screen 17 is screenshotted against `gui_tauri` and the design. The particle field is compared side by
  side for density and motion. Show logs is checked to reveal the file in Finder.

Windows and Linux are built in CI only. Their `reveal_path` behaviour and the particle field's frame pacing are
untested. No execution provider is involved.

## Risks / Trade-offs

- [`reveal_path` reports no failure.] → Every failure the app can detect beforehand is reported, and the gap is
  named in the proposal. If Kit or GPUI later returns a result, the notice covers it with no change to the copy.
- [The particle field repaints every frame while focused.] → The canvas field is 120 quads, and the reference makes
  the same trade. It stops when the window loses focus, and the tile's field exists only while the dialog is open.
- [Kit's base `Select` menu may not reproduce Radix's item-aligned positioning.] → The reference's look is the
  trigger and a list on `background`. If the menu cannot align the chosen item over the trigger, it opens below it,
  and the difference is recorded as a parity note in the archive.
- [Swapping the init order means a malformed settings file is logged before the language is set.] → That log line
  is not user-facing, so the order does not matter to the user.
- [Fourteen locales and a new endonym table.] → The endonyms are copied from the reference, and the
  locale-completeness test catches a missing key.
