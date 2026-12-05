# Application icons

Byte-identical copies of the frozen Tauri GUI's icons in `crates/gui_tauri/icons/`, copied rather than referenced
because `gui_tauri` is frozen and will be deleted. `256x256.png` is `gui_tauri`'s `128x128@2x.png` under its pixel size.

| File | Used by |
|---|---|
| `icon.icns` | macOS: `CFBundleIconFile`, the icon before macOS 26 and the fallback |
| `Assets.car` | macOS 26+: the Liquid Glass icon, named `Icon` (`CFBundleIconName`) |
| `icon.ico` | Windows: resource id 1 in `packaging/windows/gui.rc` (file, window and taskbar icon) |
| `32x32.png`, `128x128.png`, `256x256.png` | Linux: the hicolor theme's `io.vinicius.opai.png` |

`Assets.car` is a compiled asset catalogue: it is produced by Xcode's `actool` from the Icon Composer source
(`crates/gui_tauri/icons/icon.icon`), and cannot be edited directly. A new icon means recompiling it with `actool` and
regenerating the other files from the same source.
