## Why

The navbar's Settings button is drawn but does nothing. `gui` stores three preferences (Autopilot, the processor and
the comparison), but the user cannot reach any of the preferences the settings surface holds: language, preview
background, analytics, processor, default models, Autopilot's enhancements and export qualities. `gui-settings`
requires all of them, and the language in particular is still re-detected on every launch because nothing can store
a choice.

This is slice 1 of the `gui-settings` series. It builds the surface every later page is drawn in, plus the first page,
General (screen 17).

## What Changes

- **The Settings button opens the settings surface.** It is a 768x640 card centred over a `black/50` backdrop. Its
  title bar holds "Settings" and a close control. Below that are the page list on the left, the current page in a
  scrolling pane, and a footer with Reset to defaults, Cancel and Save.
- **Every preference on the surface is a draft until Save.** Cancel, the close control and Escape all discard the
  draft. A click on the backdrop does nothing. Nothing outside the surface sees a draft, and a draft is never
  written to `gui-settings.json`, so a crash while the surface is open loses it.
- **Pages.** The page list is one table naming each page's icon, title, one-line description and the preferences it
  holds. The nav, the page header and Reset all read that table. The surface opens on General each time. Moving
  between pages keeps the draft. Reset to defaults puts only the current page's preferences back to their defaults,
  in the draft.
  - This slice adds only General to the table. Performance, Enhancements and Export are added by slices 2 and 3, and
    Storage by slice 5.
  - The processor stays reachable only through the TensorRT question until slice 2 puts it on Performance.
- **General page (screen 17), three cards:**
  - **Language.**
    - A select listing the fourteen shipped languages, each named in itself and sorted by that name.
    - The application starts in the stored language when there is one. Otherwise it detects the language from the
      system on each launch, as today.
    - Saving a different language switches the whole interface at once.
    - A stored language the build no longer ships reads as no choice made.
  - **Analytics.**
    - A switch, on by default, stored in `gui-settings.json`.
    - `gui` sends nothing yet. The `gui-analytics` port reads this value when it starts telemetry. Until then the
      choice is honoured trivially.
  - **Preview background.**
    - Two radio tiles, Particles and Dotted, each with a live sample of its surface.
    - The canvas draws the saved choice, and the default becomes **the particle field**. Today the canvas always
      draws dots.
    - An unrecognised stored value reads as Particles without costing the file's other settings.
  - **Logs.**
    - "Show logs" opens the platform's file manager with the log file selected.
    - A failure shows an error notice in the current language, and the full reason goes to the log.
- **The particle field.** It is ported from `gui_tauri`'s `Particles`, with the reference's three changes from
  upstream:
  - no attraction towards the mouse;
  - it follows its own bounds, not the window;
  - it animates only while the window is focused.

  The canvas uses 120 particles. The tile sample uses 40 at size 0.4.
- **Not in this slice:**
  - the Performance, Enhancements, Export and Storage pages;
  - sending analytics;
  - the `settings_*` analytics events `gui_tauri` sends.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. `gui-settings` already requires everything this slice delivers, and its requirements describe behaviour, not
the toolkit. The requirements involved are:

- "The application offers a settings surface that can be opened and dismissed without changing anything";
- "A setting is a draft until it is saved, and cancelling restores everything";
- "The preferences the settings surface holds survive a restart";
- "The user can choose the application's language from the languages it ships";
- "The user can choose what is drawn behind the image";
- "The settings surface can show the user their log file, and says so when it cannot";
- "The settings surface is divided into pages, one shown at a time", for General only;
- "A page's settings can be reset to their defaults", for General only.

Some requirements are still only partly met after this slice. Each names the change that completes it:

- The page requirements cover four pages. This slice has one; slices 2 and 3 add the other three.
- "The user can decline anonymous usage analytics" is met for storage and display only. Sending, and stopping
  sending, come with the `gui-analytics` port.
- "Shows the user their log file, and says so when it cannot" is only partly met. GPUI's `reveal_path` does not
  report a failure from the platform's file manager. The slice reports every failure it can detect: an unresolvable
  location or a missing file (design D6).

`gui_tauri` still meets all of these, so the requirements are not weakened. The change sets `skip_specs: true`.

One visual parity gap is accepted: the page header's `tracking-[-0.01em]` is not drawn, because GPUI has no letter
spacing. The header is otherwise the reference's 18px semibold.
Slice 5 (Storage) is the one that modifies `gui-settings`.

## Impact

**Crates: `gui` only.** `opai` and `cli` are untouched. These are the GUI's own preferences (the CLI takes its
choices per invocation and stores nothing), and the dialog, the draft and the canvas background are presentation.
`opai::log_path` already answers where the log is without creating anything, and the reveal is GPUI's own, so no
logic is trapped in the front end.

**`rust-sak`:** nothing new. The settings file already writes atomically through `rust-sak::fs`. Nothing in
`rust-sak` draws particles or reveals files, and neither belongs there.

**Kit:**

- The dialog is `ui::modal` on Kit's base `Dialog`, extended so this dialog can be dismissed by Escape and its close
  control but not by the backdrop.
- The language select is on base `Select`, the background choice on base `RadioGroup`, and the switch is the
  existing `ui::Switch`. The buttons are the existing `ui::Button`.
- The error notice is Kit's `Root` notification, which already draws the app's notices.
- The particle field is raw GPUI (`canvas` and `paint_quad`) because no Kit layer draws an animated field. See
  design D7.

**New dependencies:** none.

**i18n:** the keys under `settings.pages.general.*`, `settings.app.*`, `settings.reset` and `errors.showLogsFailed`.
They are copied from `gui_tauri`'s catalogue into all fourteen `gui` locales. `common.cancel` and `common.save` are
added if they are not already there.

**Assets:** Lucide `sliders-horizontal` (General's icon) and `x` (the close control), if not already bundled.

**Estimated size:** 15 tasks.
