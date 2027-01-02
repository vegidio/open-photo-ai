## Why

The GPUI `gui` opens centred at its 1280x720 minimum on every launch, however the user last arranged it. Someone
who works with the window enlarged, or on a second display, rearranges it every time. Design screen 17 adds a
"Remember window size and position" row to the General page for this. `gui_tauri` never had the row or the
behaviour, so the design artifact is the only reference.

Separately, the Storage page lists installed models in catalogue order. A user scanning it to decide what to delete
wants the most recently used models first and the forgotten ones together at the bottom.

## What Changes

- **Storage page order.** The installed models are listed by last use, most recent first. Models with no recorded
  use come last. Models with the same last use, and the never-used ones among themselves, keep catalogue order. The
  list keeps this order after a model is deleted.
- **New General page row, "Remember window size and position".**
  - Its description: "Reopen the app where it was, at the size it was, when you last closed it."
  - It is drawn in the first card, between Language and Analytics, as on design screen 17.
  - It is a switch, on for a user who never chose.
  - Like every other preference on the page, it is a draft until Save, and resetting the General page turns it back
    on.
- **The window's placement is recorded on every quit**, whether the setting is on or off. The record holds the
  window's normal position and size, and whether it was maximised. A window that quits fullscreen is recorded at the
  normal position and size it had before going fullscreen.
- **Launching with the setting on and a record present:** the window reopens at the recorded position and size, or
  maximised if it quit maximised.
  - A recorded size below the minimum opens at the minimum.
  - A recorded position that no longer overlaps any connected display opens centred, at the minimum size, as today.
  - Fullscreen is never restored.
- **Launching with the setting off, or with no record:** the window opens centred at its minimum size, as it does
  today. Switching the setting off keeps the record, so switching it back on restores the last placement.
- **i18n.** The row's title and description, in all fourteen `gui` locales.
- **Not in this change:** an "About" item in the macOS application menu; the About dialog (`gui-about-dialog`).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `gui-settings`:
  - The installed-models list gains its order.
  - A new requirement for remembering the window's size and position.
  - The page-reset defaults gain "remember the window: on".

## Impact

- **Crates.** `gui` only. Neither change is logic the `cli` could use: the CLI has no window, and the list order is
  how the Settings dialog presents `opai::installed_models()`, whose catalogue order stays as it is for any other
  caller. `opai` and `cli` are untouched.
- **Code.**
  - `crates/gui/src/settings/mod.rs`: the new preference, and the placement record beside `Settings` in the
    stored file.
  - `crates/gui/src/settings/general.rs`: the row.
  - `crates/gui/src/settings/pages.rs`: General page reset.
  - `crates/gui/src/settings/storage/`: the sort.
  - `crates/gui/src/lib.rs`: the window's opening bounds and recording them.
  - `crates/gui/locales/*.yml`: the new strings.
- **Stored file.** `gui-settings.json` gains `remember_window` and a `window` record. Both are read leniently, so a
  file written before this change loads unchanged, and an older build ignores the new fields.
- **rust-sak.** Nothing in it covers window placement or list ordering, and none is needed: GPUI reports and sets
  the window's bounds and lists the displays, and the record lives in the existing settings file and its writer.
- **Dependencies.** None added.
- **Size.** About 11 tasks: a single change, not a series.
