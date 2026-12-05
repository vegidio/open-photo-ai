## Context

After slice 1, `crates/gui` has the full token table (`theme.rs`, Kit's `Theme` plus the `AppTheme` global), Geist,
`rust-i18n` with every screen-01 key in all 14 locales and `t_plural`, the settings global (`settings::get` /
`settings::update`, Autopilot on by default), and the 48px `Navbar` strip that is the macOS title bar. `app::Shell`
draws only that strip. See proposal.md for what this slice adds.

What the reference draws with no image open, which is what this slice reproduces:

- **`App.tsx`:** `flex h-screen flex-col`: the navbar, then `main` (`flex flex-1 flex-row`) holding a
  `relative flex-1 overflow-hidden` region with `Preview` and `Drawer`, then `Sidebar`.
- **`Preview.tsx` / `lib/canvas.tsx`:** the canvas is `absolute inset-x-0 top-0 bottom-12`. Its dotted surface is
  `bg-background` plus a 1px radial `--surface-dot` dot centred in every 48px tile.
- **`PreviewEmpty.tsx`:** FolderOpen at 72px, stroke 1.25, in `primary`. Then `mt-4 mb-4.5 gap-2.5`, the title at
  15px/1.5 on two centred lines, "OR" (`text-xs font-medium tracking-wider muted-foreground`), and a default
  Button.
- **`Drawer.tsx` / `DrawerHeader.tsx`:** the drawer is `absolute inset-x-0 bottom-0 bg-card`, with its 128px body
  translated out of view while folded, so only the header shows. The header is `h-12 gap-2 border-t pr-3 pl-1.5`.
  It holds:
  - the ghost `icon-sm` fold button with ChevronsUp (`size-5`);
  - a 20px vertical separator;
  - the ghost `sm` Add images button (`font-normal`, Plus `size-4.5`);
  - a separator;
  - the select-all label (`h-8 gap-2 px-2 text-[13px]`, 50% opacity when disabled) with a `size-4` checkbox;
  - a spacer;
  - the toggle group (`h-8 rounded-lg bg-secondary p-0.5`, 2px spacing). Its items are `h-7 w-11 rounded-md
    muted-foreground` with 18px icons, and none is chosen while disabled;
  - a separator with `mx-1.5`;
  - the zoom group (`min-w-26 flex-[0_1_11.5rem] gap-2.5`): ghost `icon-sm` Minus, a slider, ghost `icon-sm` Plus.
  Everything but Add images is disabled.
- **`Sidebar.tsx` / `SidebarMiniature.tsx`:** `w-64 border-l bg-card`. It holds:
  - the miniature area (`h-36 border-b`) with "No preview available" (`px-6 text-[13px] foreground-faint`);
  - a `bg-background p-6 gap-5 border-b` block with the Autopilot row and the outline `h-10` Add enhancement
    (disabled). The Autopilot row is the label (`text-[13px] font-semibold success-bright`) and a switch, `success`
    when on and `input` when off;
  - a spacer;
  - the secondary Export button (`h-12 w-full rounded-none border-t font-normal`, `disabled:opacity-35`) with an
    Upload icon in `primary` and the label `exportImage` at count 1.
- **`Navbar.tsx`:** after the spacer, ghost `sm` Settings and About buttons, then the version (already drawn).
- **The vendored shadcn primitives (`components/ui/`):**
  - Button: `rounded-md text-sm font-medium`, `disabled:opacity-50`. Sizes: default `h-9 px-4`, `sm h-8 px-3`,
    `icon-sm size-8`. Ghost hovers `accent/50`, outline is `border-input bg-input/30`, and secondary is
    `bg-secondary`.
  - Switch: 32×18.4 track and a 16px `background` thumb.
  - Checkbox: `size-4 rounded-sm border-input`.
  - Slider: an `h-1.5 bg-muted` track, a `primary` range, and a `size-4` white thumb with a `primary` border. Disabled
    is opacity 50%.
  - Separator: 1px `border`.
- **Icons:** `LucideProvider strokeWidth={1.5}` applies to every icon. Only the empty-canvas folder overrides it,
  with 1.25.

What Kit 0.11 offers, and where it differs:

- Kit's full Lucide catalogue ships at stroke 2. GPUI rasterises an SVG with the stroke width written in the file,
  so the width cannot be changed at draw time.
- Kit's `Button` takes instance style refinements over its variant styles. Its disabled state is a muted foreground
  over a 15%-tinted background rather than 50% opacity of the whole control.
- Kit's `Switch` comes only in 28×16 and 36×20.
- Kit's `ToggleGroup` paints the selected item in `accent`, which in this palette is the tray's own colour.
  `gui_tauri` worked around the same thing (see the comment in `DrawerHeader.tsx`).
- Kit's `Slider` paints its own track and thumb proportions.

## Goals / Non-Goals

**Goals:**

- A side-by-side screenshot of the empty window matches `gui_tauri`'s in layout, spacing, colours, typography and
  icons, on macOS.
- Each control `gui-shell` requires to be unavailable with no image open is present and disabled. The Autopilot
  switch toggles, and its value survives a restart.
- The controls built here are the ones later screens reuse, so a later slice adds behaviour, not lookalikes.

**Non-Goals:**

- Hover, focus and pressed states beyond what the empty frame can show. Disabled controls take no hover. The live
  ones (Settings, About, Browse, Add images, the switch) get the reference's hover colours, but keyboard focus rings
  are left to the slice that makes those controls do something.
- Tooltips. The preview-mode tooltips only show on enabled items.
- The drawer's body, the unfold animation, and the click-away fold.
- The drop region and its shine, and the particle background.

## Decisions

### D1. App-styled controls in `ui/`, on Kit where Kit can be styled, raw GPUI where it cannot

A `ui` module in `gui` holds each primitive the frame needs, named after its `gui_tauri` counterpart, with the
reference's variants and sizes as Rust enums. Each one's rule is "looks like `components/ui/<name>.tsx`".

- **Button** wraps Kit's `Button` with `ButtonVariant::Custom` and instance refinements for height, padding, radius,
  font weight and border. For the disabled state, `opacity` is set on Kit's button itself, at 50% (35% for the
  Export button). Kit replays the instance style over its own disabled colours, so those never show, and the opacity
  fades the whole control. Kit keeps the click, focus and disabled-input handling.
- **Separator** is Kit's `Separator`, coloured `border`.
- **Switch, Checkbox, Slider and the segmented control** are drawn in raw GPUI, because their geometry is fixed in
  Kit and differs from the reference's (see Context). Each is a `RenderOnce` with `disabled`, a value and a change
  handler, so a later slice only wires it to state. The slider is drawn from a value and a range, with no drag
  handling in this slice: it is always disabled here, and dragging comes with the zoom.
- **Per-control check:** task 2.1 checks the Button wrapper against a screenshot before the views use it. If Kit's
  Button cannot be made to match through refinements, it is drawn in raw GPUI like the others, and the decision is
  recorded in the task.

*Alternative:* Kit's controls as they are, accepting the differences. Rejected because the config makes look-and-feel
parity a requirement, and the differences are visible at a glance (switch size, disabled colours, the selected
segment in the tray's colour).

*Alternative:* everything in raw GPUI. Rejected for Button, where Kit's click, focus and disabled behaviour is worth
keeping, and the config asks for raw GPUI only where Kit does not cover a need.

### D2. Icons: vendored SVGs under an app prefix, served ahead of Kit's assets

`crates/gui/assets/icons/` holds:

- the Lucide icons this frame uses (`chevrons-up`, `chevrons-down`, `plus`, `minus`, `upload`) copied from
  `gpui-kit-assets` with `stroke-width="1.5"`;
- `folder-open` at `1.25`;
- `preview-full`, `preview-side` and `preview-split`, built from the paths in `components/icons/preview-modes.tsx`
  inside Lucide's SVG wrapper (24×24, no fill, round caps and joins, stroke 1.5).

They are embedded with `include_bytes!`. An `AppAssets` source answers paths under `icons/app/` from them and
delegates everything else to `gpui_kit::assets::Assets`. It replaces `Assets` in `with_assets` in `lib.rs`. Views
draw them through Kit's `Icon` with `.path("icons/app/<name>.svg")`, sized and coloured like any Kit icon.

The separate prefix means Kit's own components keep drawing their own icons unchanged. A unit test asserts that
every embedded icon parses, that each Lucide copy differs from Kit's file only in stroke width, and that
`list("icons/app/")` returns them all.

LICENSE: the Lucide copies carry its ISC licence, in `assets/icons/LICENSE-LUCIDE`, copied from `gpui-kit-assets`.

*Alternative:* using Kit's icons at stroke 2. Rejected because the difference is visible at 16-20px, and every icon
in the frame would be heavier than the reference's.

*Alternative:* overriding Kit's own paths (`icons/plus.svg`). Rejected because it would silently restyle the icons
inside Kit's components too.

### D3. Layout: one positioned region for the canvas and the folded drawer

`Shell` becomes navbar, then `main` (`flex_1 min_h_0 flex_row`), which holds the canvas region (`relative flex_1
min_w_0 overflow_hidden`) and the `Sidebar`. Inside the canvas region:

- `Preview` is `absolute`, `top 0 / left 0 / right 0 / bottom 48px`;
- `Drawer` is `absolute bottom 0`, full width, `card`, drawing the 48px header only.

The canvas therefore keeps its size whatever the drawer does, which is the spec's rule. The body and its 128px
translate come with the drawer's own change. The 48 and 128 are named constants (`DRAWER_BLEEDING`,
`DRAWER_HEIGHT`) in `drawer.rs`, as in `lib/constants.ts`.

Each region is its own module (`preview.rs`, `drawer.rs`, `sidebar.rs`) and view, matching the `features/` split. A
region with no state of its own yet (the canvas and the drawer header) is a `RenderOnce` component. The sidebar is an
`Entity` because it observes the settings global.

### D4. The dotted surface as painted quads in a `canvas` element

The surface is a GPUI `canvas` element under the canvas's content. It fills `background`, then paints a circle of
1px radius in `surface_dot` at the centre of every 48px tile across its bounds. That is about 400 quads at 1280×720.
CSS's `radial-gradient(dot 1px, transparent 1px)` over a 48px tile puts the dot at (24, 24) plus 48 times n,
measured from the element's origin. The painter uses the same origin, so the grid lines up with the reference's.
The function is shared because the Crop/Rotate dialog will draw the same surface (`DOTTED_SURFACE` in
`lib/canvas.tsx`).

*Alternative:* a tiled image. Rejected because it needs a raster asset per scale factor, and the quads cost nothing.

### D5. Disabled-with-no-image is one input, not a check per control

`gui_tauri` asks `useHasFiles()` in each region. Here there is no file state yet, so each region takes a single
`has_image: bool` (always `false` in this slice) and derives every `disabled` from it. That keeps the rule ("shown,
not hidden, and unavailable") in one place per region. When opening images lands, it replaces the constant with the
real query and changes no view. Add images takes no `disabled`, as in the reference. Export is gated on the number of
picked images, which is 0 here, so it is disabled too.

### D6. Autopilot is the one live control

The sidebar renders the switch from `settings::get(cx).autopilot`. On change it calls
`settings::update(cx, |s| s.autopilot = value)`, which slice 1 made persist atomically off the UI thread. The sidebar
observes the settings global (`cx.observe_global`), so any writer re-renders it.

### D7. Inert controls are wired to nothing, not to stubs

Settings, About, Browse images and Add images are drawn enabled with no click handler, so they take hover but do
nothing. They do not show a "coming soon" message, log, or stub dialog. The changes that build those features give
them handlers. Leaving them unwired means nothing has to be removed later.

## Work across crates

- `gui`: everything. That is views, the `ui` controls, the icon assets and the asset source.
- `opai`, `cli`: untouched. Nothing here is shared logic: it is drawing, plus one existing GUI preference.

## `rust-sak` and other crates

- `rust-sak`: nothing applies. It has no UI or asset module, and none belongs there. The settings write reuses slice
  1's use of `fs`.
- No new crates. `include_bytes!` and GPUI's `AssetSource` cover the icons.

## Slices

The `gui-shell` series ports screen "01 · Empty state" to `crates/gui`.

| # | Change | Delivers | Depends on | Status |
|---|--------|----------|------------|--------|
| 1 | `gui-shell-1-foundation` | Full token table, Geist, `rust-i18n` with screen-01 keys x 14 locales, language detection, GUI settings file (Autopilot), macOS overlay title bar and the 48px navbar strip | `gui-gpui-scaffold` (done) | done |
| 2 | `gui-shell-2-empty` | The empty frame: navbar contents (Settings/About drawn but inert), dotted canvas with the invitation (Browse inert), folded drawer header with every image control disabled (including the custom segmented preview-mode control and its three icons), sidebar ("No preview available", live Autopilot switch, disabled Add enhancement and Export), app-styled controls and stroke-1.5 icons | 1 | **current** |

Planned as separate, later changes, outside this series: the particle background with the background setting, the
update check, the About dialog, the Settings dialog, the setup dialog, and opening images (picker and drop).

## Validation

This slice is verified on macOS (Apple Silicon). The empty window is run and screenshot side by side with
`gui_tauri`'s, and the Autopilot switch is toggled across a restart. Windows and Linux are built in CI only. Their
rendering of the frame (DirectWrite, cosmic-text, and the SVG rasterisation of the stroke-1.5 icons) is untested.
No execution provider is involved.

## Risks / Trade-offs

- [Kit's `Button` may resist being restyled through refinements, for example its disabled branch reapplying colours
  over the instance style.] → D1's fallback: draw Button in raw GPUI too. Task 2.1 makes this decision before any
  view depends on it.
- [Raw-GPUI controls lack the accessibility roles Kit's give its own.] → Accepted for now. The switch, checkbox and
  slider set `accessibility_label`-equivalent text where GPUI allows it. A full accessibility pass is outside screen
  parity.
- [Thin 1.5px strokes rasterise differently from WebKit's at 16-18px.] → Parity is judged by screenshot, and
  sub-pixel differences are accepted, as with Geist in slice 1.
- [The canvas is dotted where `gui_tauri`'s default is particles.] → A known parity gap, recorded in the proposal.
  The background setting closes it.
- [Drawing Settings, About and Browse as live controls that do nothing could look broken to someone trying the
  build.] → Accepted. This is a development build, and the frame's look is what is under test. Each control gets its
  handler in the change that builds its feature.
