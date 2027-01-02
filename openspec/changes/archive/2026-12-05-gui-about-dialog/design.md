## Context

See proposal.md for why. The current state:

- **Specs and reference.** The behaviour contract is `gui-shell`'s two About requirements. The visual reference is
  `gui_tauri`'s `AboutDialog.tsx`, with design screen 20 where that is unclear. The two agree.
- **The navbar.** `crates/gui/src/navbar.rs` draws `navbar-about` with no handler. Settings is the precedent: the
  navbar emits `OpenSettings`, and the shell (`app.rs`) subscribes to it, owns the dialog and draws its overlay last.
- **Dialog building blocks** already in `gui`:
  - `ui::modal::overlay(name, focus, label, card, Dismiss::Anywhere(..), cx)` for the backdrop, focus trap, Escape
    and backdrop press;
  - `modal::surface` and `modal::closable_title_bar` for the card and the 48px title bar with its close control.
- **Version and name.** `opai::version()` gives the version the navbar already shows, and `crate::TITLE` gives the
  application name.
- **Selectable text.** GPUI-Kit 0.11.0's styled `component::text::TextView` offers `.selectable(true)`, mouse
  selection with copy.
- **The icon.** `gui` has no application icon among its assets; `gui_tauri` ships `frontend/assets/icon.avif`.

## Goals / Non-Goals

**Goals:**
- Pixel parity with `gui_tauri`'s About dialog.
- The links are a closed set, so nothing in `gui` can open an arbitrary address. This is the GPUI form of the spec's
  "decided outside the window".

**Non-Goals:**
- The Releases link and the update control.
- An application-menu About item.
- Any change to `gui-shell`'s requirements beyond the logging clause the Risks section explains.

## Decisions

### D1. A new `about` module owned by the shell, opened by a navbar event

- **The event.** `navbar.rs` gains `pub struct OpenAbout` and an `EventEmitter<OpenAbout>`. The About button emits
  it, the same way Settings emits `OpenSettings`.
- **The shell.** It subscribes and sets an `about_open` flag, with a `FocusHandle`. While the flag is set, it draws
  `about::dialog(...)` through `modal::overlay("about", .., Dismiss::Anywhere(close))` after everything else.
- **Why no entity.** The dialog holds no state of its own, so a render function is enough, unlike Settings.

### D2. A closed link set in `about.rs`

```
enum Link { Repository, Website }
impl Link { fn url(self) -> &'static str; fn label(self) -> &'static str }
```

- **Values.** The URLs and labels are `gui_tauri`'s:
  - `https://github.com/vegidio/open-photo-ai`, labelled "Github";
  - `https://vinicius.io`, labelled "vinicius.io".
- **Opening.** A click calls `cx.open_url(link.url())`. The function takes only a `Link`, so no other address can
  reach it.
- **Releases.** It joins the enum in the update port, which is the change that first needs it.
- **Alternative: plain string constants.** Rejected, because a closed type is what makes the spec's "cannot open an
  arbitrary address" scenario a compile-time property.

### D3. Selectable lines through Kit's `TextView`

- **The version and copyright lines** are each a `component::text::TextView` with `.selectable(true)`, styled to 13px
  `muted_foreground`. That is step 1 of the GPUI-Kit preference order.
- **Everything else** is plain GPUI text, not selectable, as the rest of the window is.
- **Fallback.** If `TextView`'s block layout cannot reproduce the 13px single centred line (extra paragraph margins
  it will not drop), the next step is Kit's base `gpui_base::TextView`, with its style set entirely by the
  application. The implementation records what it tried, per the project's rule.
- **What the implementation found.** The styled `TextView` laid the line out correctly (19.5px tall, centred), but it
  parses its text as a Markdown paragraph and copies it with the paragraph's line break: a drag across the version
  line copied `"Version 26.10.0\n"`, where the reference's `<span>` copies the line alone. The base `TextView` is the
  same engine (the styled one wraps it), so it has the same break. Both lines are therefore Kit's base
  `SelectableText`, the plain-text selectable run `gui` already uses for the setup failure reason. It copies exactly
  the line and takes its 13px size and colour from the parent.
- **The links.** Kit's styled `component::link::Link` was also tried and rejected. It is always underlined, dims to
  `link` at 80% on hover instead of turning `link-hover`, and takes no keyboard focus. The reference's link is
  underlined only under the pointer and is a focusable control with a `ring-2`. So the links are Kit's base `Link`,
  with every colour, the hover underline and the focus ring set by `gui`, opening through `on_activate` with a
  `Link` value.

### D4. The icon as a WebP asset

- **The file.** `icon.avif` is converted once to `crates/gui/assets/images/app_icon.webp` at 288x288, so it is twice
  the 144px drawn size, for Retina.
- **Drawing it.** It is drawn with `img()` from the embedded assets, like `logo_tensorrt.webp`, with the accessible
  name taken from `navbar.about_dialog.iconAlt`.
- **Why WebP.** `gui` already ships and draws a WebP asset (`logo_tensorrt.webp`), so the format is proven in this
  GPUI build and keeps the bundled assets in one format. It is smaller than a PNG at the same quality, and it keeps
  the alpha channel. AVIF support in GPUI's loader is not guaranteed, and decoding it at runtime through rust-sak
  would be needless work for a fixed asset.
- **Lossless or lossy.** The conversion uses lossless WebP, or lossy at a quality where the 2x render shows no visible
  difference from `icon.avif`, whichever is smaller.

### D5. Strings and constants

- **Strings.** `navbar.about_dialog.version` ("Version %{version}") and `navbar.about_dialog.iconAlt` ("App Icon")
  are copied from each `gui_tauri` locale into the matching `gui` YAML file. The placeholder is converted from
  i18next's `{{version}}` to rust-i18n's `%{version}`.
- **Not translated.** The copyright line and the link labels are constants in `about.rs`, as in `gui_tauri`'s
  `constants.ts`.

### D6. Crate split and dependencies

- **Crates.** All in `gui`.
- **rust-sak.** Nothing used: GPUI covers opening URLs and drawing images.
- **New crates.** None.

## Risks / Trade-offs

- **[Open failures are invisible]** GPUI's `open_url` reports nothing back, so the spec's unconditional "failure SHALL
  be logged" could not be met when the system browser refuses. The dialog does stay open and unchanged, as required.
  → This change amends the requirement (delta spec `gui-shell`) to log the failure where the platform reports it back.
  It is the same gap `reveal_path` already has for Show logs. Launching the system opener ourselves (`open`,
  `xdg-open`, `start`, or the `open` crate) to get a result was rejected: a subprocess or a new dependency for a
  failure only a machine with no `https` handler can hit. If GPUI-Kit gains a reporting `open_url`, `gui` adopts it.
- **[Enter in a dialog]** Kit's base `Dialog` binds Enter to its own `Confirm` in its key context, and GPUI dispatches
  key bindings before an element's own key handling, so a focused base `Link` never sees Enter. → Each About link
  answers `Confirm` itself (`on_action`). An action bubbles from the focused element, so the link takes it before the
  dialog, and only while it has focus. The same gap affects other controls on `modal::overlay` and is out of scope.
- **[TextView selection highlights]** Kit's selection colour comes from the theme and may differ from the webview's.
  → Acceptable: Tauri drew the system's selection colour too, and the two differ only while text is selected.

## Validation

- **macOS.** Validated by running `crates/gui`, then `gui_tauri`, never at the same time, and comparing screenshots
  of the dialog side by side and against design screen 20.
- **Checks on the GPUI dialog:**
  - each link opens the browser;
  - Escape, the backdrop and the close control each dismiss it;
  - Space and Enter each follow the focused link;
  - selecting and copying the version line works.
- **Result (2026-12-05, macOS, 2x display, no image open).** `crates/gui` (`cargo run -p gui`) and `gui_tauri`
  (`pnpm tauri dev`) were each run alone, About opened and the window captured, then quit.
  - **Size.** Measured in points, the cards match: 384 x 366.5 in `gui` (the test's `366.5`) against 383 x 365 in
    `gui_tauri`, within a pixel of capture rounding. The icon, the name, the version, the copyright line, the rule and
    the links sit at the same offsets.
  - **Copy.** Identical: "About", "Open Photo AI", "Version 26.10.0", "© 2025—2026, Vinicius Egidio",
    "Github | vinicius.io".
  - **Design screen 20.** Same structure and measurements: 384px, the 48px title bar, `10px 24px 28px` body padding,
    gaps of 16, 4 and 6, `margin-top: 6px`, a 10px link gap and a 1x12 rule. Its "Version 26.9.2" is a mock value.
  - **Hover and copy.** Hovering Github turns it `link-hover` and underlines it. Dragging across the version line and
    pressing Cmd+C copied `Version 26.10.0` with no trailing newline (15 bytes).
  - **Differences.** None in the dialog. The navbar's "Update Available" control appears only in `gui_tauri`; it
    belongs to the update port, not this change.
- **Windows and Linux.** Untested. The dialog uses no platform-specific code beyond `open_url`.
- **Execution providers.** Not involved.
