## 1. Icons

- [x] 1.1 Vendor the frame's icons under `crates/gui/assets/icons/` (D2):
      - `chevrons-up`, `chevrons-down`, `plus`, `minus` and `upload`, copied from `gpui-kit-assets` 0.11 with
        `stroke-width="1.5"`;
      - `folder-open` at `1.25`;
      - `preview-full`, `preview-side` and `preview-split`, built from the paths in
        `crates/gui_tauri/frontend/components/icons/preview-modes.tsx` inside Lucide's 24×24 wrapper at 1.5;
      - Lucide's ISC licence as `LICENSE-LUCIDE`.
      Verify the files are present and each Lucide copy differs from Kit's file only in `stroke-width`.
- [x] 1.2 Add `AppAssets`: it answers `icons/app/*` from the embedded files, delegates every other path to
      `gpui_kit::assets::Assets`, and replaces `Assets` in `with_assets`. Verify with unit tests that each
      `icons/app/<name>.svg` loads and parses as SVG, that `list("icons/app/")` returns all nine, and that a Kit path
      (`icons/check.svg`) still loads.

## 2. App-styled controls (GUI)

- [x] 2.1 Add `ui::Button` (D1), which wraps Kit's `Button` with the reference's variants (default, ghost, outline,
      secondary), sizes (default, `sm`, `icon-sm`, plus caller-set height) and whole-control opacity when disabled
      (50% by default, overridable). First draw one disabled and one enabled instance of each variant, and compare a
      screenshot with `gui_tauri`'s `components/ui/button.tsx`. If refinements cannot make it match, draw it in raw
      GPUI instead and record which was used in this task. Verify by that screenshot comparison.
      **Done:** Kit's `Button` with refinements (not raw GPUI). Kit replays the instance style over its disabled
      colours, and `opacity` on the instance fades the whole control. Compared by screenshot in the running frame
      (default enabled; ghost enabled and disabled; outline and secondary disabled) rather than in a separate gallery.

- [x] 2.2 Add `ui::Separator` (Kit's, `border` colour, vertical at a given height) and `ui::Switch` (raw GPUI: 32×18.4
      track, 16px `background` thumb, caller-set on and off colours, `disabled`, a change handler). Verify with a GPUI
      test that clicking an enabled switch reports the new value and that clicking a disabled one reports nothing.
- [x] 2.3 Add `ui::Checkbox` (`size-4 rounded-sm border-input`, checked, indeterminate and disabled states) and
      `ui::Slider` (an `h-1.5 muted` track, a `primary` range and a `size-4` white thumb with a `primary` border, drawn
      from a value in a range, 50% opacity when disabled, no dragging yet). Verify with GPUI tests that a disabled
      checkbox ignores a click, and that the slider places its thumb at the start, middle and end for values at
      `min`, the midpoint and `max`.
- [x] 2.4 Add `ui::SegmentedControl`: an `h-8 rounded-lg secondary p-0.5` tray with 2px gaps, and `h-7 w-11
      rounded-md` items holding an 18px icon each. The chosen item is `input` with `foreground`, the others are
      `muted-foreground`, nothing is chosen when `None`, and each item (not the tray) is at 50% opacity when disabled.
      Verify with a GPUI test that clicking an item reports its value when enabled and reports nothing when
      disabled.
      **Note:** disabled fades the items, not the tray: Radix disables each item (`disabled:opacity-50`) and the
      group root has no opacity, so this follows the reference rather than "the whole control".

## 3. The empty frame (GUI)

- [x] 3.1 Restructure `app::Shell` into the four-region layout (D3): the navbar over `main`, which holds the
      `relative overflow-hidden` canvas region (`Preview` inset 48px from the bottom, `Drawer` absolute at the
      bottom) and the 256px `Sidebar`. Each region is its own module, and `DRAWER_BLEEDING` and `DRAWER_HEIGHT` are
      named constants. Verify with a GPUI test that the canvas region's height equals the window's content height
      minus the navbar, and that the preview's bounds end 48px above the window's bottom edge.
- [x] 3.2 Add Settings and About to the navbar as ghost `sm` buttons after the spacer and before the version, with
      no click handler (D7). Verify on macOS by screenshot against `gui_tauri`'s navbar: spacing, order and label
      text, in `en` and `de`.
- [x] 3.3 Draw the dotted surface (D4) and the empty-canvas invitation over it:
      - the 72px `folder-open` in `primary`;
      - the two-line `preview.empty.title` at 15px with a 1.5 line height, centred;
      - `common.or` (`xs`, medium, wide tracking, `muted-foreground`);
      - the default-variant Browse images button, inert.
      Verify with a unit test that the dot positions for a 100×100 bounds are (24,24), (72,24), (24,72) and (72,72),
      and verify on macOS by screenshot against `gui_tauri`.
- [x] 3.4 Draw the folded drawer header (`h-12 border-t pr-3 pl-1.5 gap-2` on `card`) with, in order:
      - the fold button (ChevronsUp, `drawer.showImages` as its label);
      - a separator;
      - Add images (enabled, inert);
      - a separator;
      - the select-all checkbox with `drawer.selectAll`;
      - a spacer;
      - the preview-mode `SegmentedControl` with the three app icons and `drawer.preview.*` labels;
      - a separator with `mx-1.5`;
      - the zoom group (Minus, Slider at 1 of 1–8, Plus) at `min-w-26`, basis 11.5rem.
      Every `disabled` comes from one `has_image = false` (D5). Verify with a GPUI test that the fold button, the
      checkbox, the segmented control, both zoom buttons and the slider are disabled and Add images is not. Verify
      on macOS by screenshot against `gui_tauri`'s drawer header.
      **Note:** GPUI tests have no accessibility tree, so the disabled set is checked through `Availability`, the one
      value the header reads every `disabled` from, plus a GPUI render of the header. That a `disabled` reaching a
      control makes it ignore clicks is tested per control: `ui::Button`, `ui::Checkbox`, `ui::SegmentedControl` and
      `ui::Switch` each have a GPUI test clicking a disabled instance.

- [x] 3.5 Draw the sidebar (`w-64 border-l card`):
      - the `h-36` miniature area with `sidebar.noPreview`;
      - the `background p-6 gap-5` block with the Autopilot row (`sidebar.autopilot` at 13px semibold
        `success-bright`, a `ui::Switch` that is `success` on and `input` off) and the outline `h-10` Add enhancement
        (disabled, Plus icon);
      - a spacer;
      - the secondary `h-12` Export button (35% when disabled) with the Upload icon in `primary` and
        `t_plural("sidebar.exportImage", 1)`.
      The switch reads `settings::get` and writes through `settings::update`, and the sidebar observes the settings
      global (D6). Verify with a GPUI test that toggling the switch flips `settings::get(cx).autopilot` and that Add
      enhancement and Export are disabled. Verify on macOS by screenshot against `gui_tauri`'s sidebar.

## 4. Verification

- [x] 4.1 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace`, and verify that all three pass.
- [x] 4.2 Run `just run gui` on macOS and verify the whole slice against `gui_tauri` side by side. The full empty
      window should match in layout, spacing, colours, typography and icon weight, with the canvas dotted (the known
      gap: `gui_tauri` defaults to particles). Turn Autopilot off, quit and relaunch, and verify that it is still off
      and that `gui-settings.json` holds `"autopilot": false`. Record any parity gap left open in this task.
      **Done:** compared side by side with the packaged `gui_tauri` (en), and run in `en`, `de` and `sv`. Autopilot
      turned off by a click wrote `{"autopilot": false}` to `gui-settings.json` and was still off after a relaunch.
      Parity gaps left open: no letter-spacing on "OR" (GPUI has none, 0.05em lost), GPUI's text rendering a shade
      heavier than WebKit's at identical metrics, and the dotted canvas where `gui_tauri` defaults to particles.
