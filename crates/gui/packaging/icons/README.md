# Application icons

| File | Used by |
|---|---|
| `icon.icns` | macOS: `CFBundleIconFile`, the icon before macOS 26 and the fallback |
| `Assets.car` | macOS 26+: the Liquid Glass icon, named `Icon` (`CFBundleIconName`) |
| `icon.ico` | Windows: resource id 1 in `packaging/windows/gui.rc` (file, window and taskbar icon) |
| `32x32.png`, `128x128.png`, `256x256.png` | Linux: the hicolor theme's `io.vinicius.opai.png` |

`Assets.car` is a compiled asset catalogue: it is produced by Xcode's `actool` from the Icon Composer source
(`icon.icon`, in this folder), and cannot be edited directly. A new icon means recompiling it with `actool` and
regenerating the other files from the same source.
