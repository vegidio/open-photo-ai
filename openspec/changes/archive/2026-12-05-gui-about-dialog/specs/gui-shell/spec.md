## MODIFIED Requirements

### Requirement: The About dialog's links open in the system browser

Each link in the About dialog SHALL open its page in the system's default browser. Neither SHALL navigate the
application window, however it is clicked.

The window SHALL be able to ask for only the pages the application links to - the repository, the author's website and
the releases page - to be opened: which address a link opens SHALL be decided outside the window, not by anything the
window sends.

If the page cannot be opened, the dialog SHALL stay open and unchanged. Where the platform reports the failure back to
the application, the failure SHALL be logged. Where it reports nothing back, as when the request is handed to the
system without a result, nothing is logged, and the dialog still stays open and unchanged.

#### Scenario: Opening the repository

- **WHEN** the user clicks the repository link
- **THEN** the project's repository opens in the system's default browser
- **AND** the application window still shows the About dialog

#### Scenario: Opening the website

- **WHEN** the user clicks the website link
- **THEN** the author's website opens in the system's default browser
- **AND** the application window still shows the About dialog

#### Scenario: The window cannot open an arbitrary address

- **WHEN** the window asks for a page to be opened that is not one of the pages the application links to
- **THEN** nothing is opened

#### Scenario: A page that cannot be opened

- **WHEN** the user clicks a link and the system cannot open its page
- **THEN** the application window still shows the About dialog, unchanged
- **AND** the failure is logged if the platform reported it back
