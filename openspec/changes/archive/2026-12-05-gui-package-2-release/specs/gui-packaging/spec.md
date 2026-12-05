## ADDED Requirements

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
