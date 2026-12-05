# gui-packaging Specification

## Purpose

How the GPUI-Kit GUI is built into installable bundles on macOS, Linux and Windows that the operating system recognises
as the Open Photo AI application, with its identity, version, icons, desktop integration, runtime dependencies and
supported OS versions.

## Requirements

### Requirement: The GUI can be packaged on every shipping platform

Packaging the GUI SHALL produce, on the host OS and for the requested architecture (`arm64` or `x64`), the
distributable files named `opai-gui_<os>_<arch>.<ext>` in the build output directory:

- macOS: `opai-gui_macos_<arch>.zip`, holding the `OpenPhotoAI.app` bundle with its symbolic links preserved;
- Linux: `opai-gui_linux_<arch>.deb` and `opai-gui_linux_<arch>.rpm`;
- Windows: `opai-gui_windows_<arch>.zip`, holding `OpenPhotoAI.exe`.

Building the GUI without packaging it SHALL stage the same bundle unarchived: `OpenPhotoAI.app`, `OpenPhotoAI.deb`
and `OpenPhotoAI.rpm`, or `OpenPhotoAI.exe`. Packaging SHALL NOT overwrite or remove the frozen Tauri GUI's
`opai-gui_tauri_*` or `OpenPhotoAITauri.*` files.

When a tool that packaging needs is missing, packaging SHALL fail before compiling and name the missing tool and how to
install it.

#### Scenario: Packaging on macOS

- **WHEN** the GUI is packaged on macOS for `arm64`
- **THEN** `opai-gui_macos_arm64.zip` exists and unzips to `OpenPhotoAI.app`

#### Scenario: Packaging on Linux

- **WHEN** the GUI is packaged on Linux for `x64`
- **THEN** `opai-gui_linux_x64.deb` and `opai-gui_linux_x64.rpm` both exist

#### Scenario: Packaging on Windows

- **WHEN** the GUI is packaged on Windows for `x64`
- **THEN** `opai-gui_windows_x64.zip` exists and holds `OpenPhotoAI.exe`

#### Scenario: The Tauri GUI's output is left alone

- **WHEN** the GUI is packaged after the Tauri GUI was packaged on the same machine
- **THEN** the Tauri GUI's `opai-gui_tauri_*` files are still present and unchanged

#### Scenario: A packaging tool is missing

- **WHEN** the GUI is packaged on Linux and the `.deb` packager is not installed
- **THEN** packaging stops before compiling, with a message naming the packager and the command that installs it

### Requirement: Every bundle carries the application's identity and version

Every bundle SHALL identify the application as "Open Photo AI" with the identifier `io.vinicius.opai`, and SHALL carry
the workspace version, which is the version `opai` reports, as its version. On macOS this is the bundle's
identifier, display name, and short and build versions. On Windows it is the executable's file and product version,
product name, file description and company ("Vinicius Egidio"). On Linux it is the package version and the launcher
entry's name.

#### Scenario: The macOS bundle's version

- **WHEN** the workspace version is `26.12.0` and the GUI is packaged on macOS
- **THEN** the bundle's identifier is `io.vinicius.opai`, its displayed name is "Open Photo AI", and both its short
  version and its build version are `26.12.0`

#### Scenario: The Windows executable's details

- **WHEN** the workspace version is `26.12.0` and the GUI is packaged on Windows
- **THEN** the executable's properties show the product name "Open Photo AI", product version `26.12.0` and company
  "Vinicius Egidio"

#### Scenario: The Linux package's version

- **WHEN** the workspace version is `26.12.0` and the GUI is packaged on Linux
- **THEN** the `.deb` and `.rpm` both report version `26.12.0`

### Requirement: The application shows its own icon

The application's icon SHALL be the same one the Tauri GUI ships. It SHALL appear wherever the platform shows an
application icon: in Finder, the Dock and Launchpad on macOS, including the Liquid Glass variants on macOS versions
that have them; on the executable, the window and the taskbar on Windows; and in the launcher and on the running
window on Linux.

#### Scenario: The macOS Dock

- **WHEN** the packaged application is running on macOS
- **THEN** its Dock tile shows the Open Photo AI icon, not a generic executable icon

#### Scenario: The Windows taskbar

- **WHEN** the packaged application is running on Windows
- **THEN** both the executable file and its taskbar button show the Open Photo AI icon

#### Scenario: The Linux window matches its launcher

- **WHEN** the application installed from the `.deb` or `.rpm` is started from the desktop's launcher
- **THEN** the desktop matches the running window to the launcher entry and shows the Open Photo AI icon for it

### Requirement: The Linux packages integrate with the desktop and declare their dependencies

The `.deb` and `.rpm` SHALL install the executable on the `PATH` as `OpenPhotoAI`, a launcher entry named "Open Photo
AI" in the `Graphics` and `Photography` categories, and the application icon in the desktop's shared icon theme. They
SHALL declare dependencies on the runtime libraries the GUI loads, so that the package manager installs them: the
Vulkan loader, xkbcommon (with its X11 support), the Wayland client library and fontconfig, in addition to the
libraries the executable links against. The package SHALL be named `open-photo-ai`, the name the Tauri GUI's
packages use, so that installing it replaces an installed Tauri GUI package rather than sitting next to it. The `.deb`
SHALL name "Vinicius Egidio" as its maintainer.

#### Scenario: Installing on a clean system

- **WHEN** the `.deb` is installed with the system's package manager on a supported distribution that lacks the
  Vulkan loader
- **THEN** the package manager installs the Vulkan loader as a dependency, and "Open Photo AI" appears in the
  launcher's Graphics category

#### Scenario: Replacing the Tauri GUI

- **WHEN** the `.deb` is installed on a system where the Tauri GUI's `.deb` is installed
- **THEN** it is installed as an upgrade of the `open-photo-ai` package, and only one "Open Photo AI" launcher entry
  remains

### Requirement: The macOS bundle opens without a damaged-app error

The macOS bundle SHALL be signed as a whole, ad hoc, so that macOS accepts the bundle's integrity once the user has
allowed an app from an unidentified developer, as the README describes. It SHALL NOT be reported as damaged because its
contents and signature disagree.

#### Scenario: Checking the bundle's signature

- **WHEN** the packaged `OpenPhotoAI.app` is verified with the system's code-signing verification
- **THEN** the verification passes for the bundle and everything inside it

### Requirement: The supported OS versions are stated and enforced where the platform allows

The GUI SHALL support macOS 15 or later on Apple Silicon, Windows 10 or later on x64 and arm64, and Linux distributions
of the Ubuntu 24.04, Fedora 40 and Debian 13 generation or later, on x64 and arm64, with a Vulkan-capable graphics
driver. The macOS bundle SHALL declare macOS 15 as its minimum, so that older macOS versions refuse to open it with
the system's own message instead of the application failing at start-up.

#### Scenario: An older macOS

- **WHEN** the bundle is opened on macOS 14
- **THEN** macOS refuses to open it and says that it needs a newer macOS version

### Requirement: Tagged releases publish this GUI

A tagged release SHALL publish this GUI's bundles, and not the frozen Tauri GUI's, as release assets named
`opai-gui_<os>_<arch>.<ext>` for every shipping platform and architecture:

- `opai-gui_macos_arm64.zip`;
- `opai-gui_linux_x64.deb`, `opai-gui_linux_x64.rpm`, `opai-gui_linux_arm64.deb` and `opai-gui_linux_arm64.rpm`;
- `opai-gui_windows_x64.zip` and `opai-gui_windows_arm64.zip`.

Each bundle SHALL be built on the operating system and architecture it targets, and SHALL carry the release tag's
version. No `opai-gui_tauri_*` asset SHALL be published. Nothing SHALL be published unless the test suite passed on the
tagged commit and every platform's bundle was built. A build that is not for a tag SHALL publish nothing.

#### Scenario: The release's GUI assets

- **WHEN** the tag `26.12.0` is pushed and the release completes
- **THEN** the release holds the seven `opai-gui_*` assets listed above, each built from this GUI and reporting
  version `26.12.0`, and holds no `opai-gui_tauri_*` asset

#### Scenario: The Windows assets carry their resources

- **WHEN** `opai-gui_windows_x64.zip` is downloaded from a release and its `OpenPhotoAI.exe` is inspected
- **THEN** the executable shows the Open Photo AI icon and its details show the release's version

#### Scenario: A failing platform stops the release

- **WHEN** the GUI fails to build on one platform for a tag
- **THEN** no release is published for that tag

#### Scenario: A build without a tag publishes nothing

- **WHEN** the build is started by hand on a branch
- **THEN** the bundles are built and kept for inspection, and no release is created or changed

### Requirement: A release replaces an installed Tauri GUI in place

A release of this GUI SHALL replace an installed Tauri GUI from an earlier release rather than install beside it. The
macOS bundle SHALL keep the name `OpenPhotoAI.app`, and the Windows executable the name `OpenPhotoAI.exe`. The Linux
packages SHALL keep the package name `open-photo-ai`. The install scripts SHALL install this GUI from the release's
`opai-gui_*` assets on every platform.

#### Scenario: The macOS install script over an earlier release

- **WHEN** the install script is run on macOS where the 26.11.0 GUI is installed in the install directory
- **THEN** `OpenPhotoAI.app` in that directory is replaced by this GUI, and no second copy of the app remains

#### Scenario: The Linux install script over an earlier release

- **WHEN** the install script is run on Ubuntu where the 26.11.0 `.deb` is installed
- **THEN** the `open-photo-ai` package is upgraded to this GUI, and the launcher shows one "Open Photo AI" entry

#### Scenario: The Windows install script over an earlier release

- **WHEN** the install script is run on Windows where the 26.11.0 GUI is installed
- **THEN** `OpenPhotoAI.exe` in the install directory is replaced by this GUI, and the Start Menu shortcut opens it
