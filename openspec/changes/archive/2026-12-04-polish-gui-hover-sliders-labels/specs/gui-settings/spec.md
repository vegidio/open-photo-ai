## MODIFIED Requirements

### Requirement: The settings surface is divided into pages, one shown at a time

The settings surface SHALL divide its preferences into five pages - General, Performance, Enhancements, Storage and
Export - and SHALL show one page at a time. A list of the five pages SHALL always be visible beside it, in that order,
and choosing a page from that list SHALL show that page in place of the one before it.

Each page SHALL open with its own name and one line saying what the page covers, so a user who arrives on a page can
tell what it is for without reading its controls.

Every preference the surface holds SHALL be on exactly one page. A preference on no page is one the user cannot
reach; a preference on two is one that can be changed in one place and read back in another.

Changing pages SHALL NOT discard, apply or reset anything. Every preference is a draft until Save wherever it was
changed, so a change made on one page SHALL still be there after moving to another page and back, and SHALL be
applied or discarded with the rest.

The surface SHALL open on the General page.

#### Scenario: Opening the settings surface

- **WHEN** the user opens the settings surface
- **THEN** the General page is shown, with its name and its one-line description
- **AND** the list of the five pages is shown beside it, with General marked as the current page

#### Scenario: The order of the pages

- **WHEN** the user opens the settings surface
- **THEN** the list of pages reads General, Performance, Enhancements, Storage, Export, from top to bottom

#### Scenario: Moving to another page

- **WHEN** the user chooses Storage from the list of pages
- **THEN** the Storage page is shown in place of the page before it
- **AND** Storage is marked as the current page

#### Scenario: A change survives moving between pages

- **WHEN** the user changes the language, moves to the Export page, then back to General
- **THEN** the language still reads as the user changed it
- **AND** nothing has been applied

#### Scenario: Every preference has a page

- **WHEN** the pages are compared with the preferences the surface holds
- **THEN** every preference is on exactly one page

### Requirement: The settings surface lists the installed models and deletes one after the user confirms

The Storage page SHALL list the installed models, one row per model, with the enhancement it belongs to, its size on
disk and when it was last used, and SHALL show the total size and the number of models above the list.

The model that finds faces belongs to no enhancement. Its row SHALL name its family as Detection, the name of the
family its operations carry, rather than by the task it serves in another enhancement.

The model each enhancement starts with, as the surface's own Enhancements page has it, SHALL be marked as the default,
so a user can see that deleting it means a download the next time the enhancement is added.

The last use SHALL be shown as a day count relative to today: today, yesterday, or a number of days ago. A model with
no recorded use SHALL be shown without a date rather than with an invented one.

Deleting a model SHALL ask the user first, naming the model, the space it frees, and that it downloads again the next
time it is used. For a default model the question SHALL also say that adding its enhancement will download it again.
Declining SHALL change nothing, and SHALL leave the settings surface open with its draft. Confirming SHALL delete the
model and show the list as it is afterwards.

A model a run is using SHALL NOT be deleted. The user SHALL be told it is in use, and the model SHALL stay listed. A
failure to remove its files SHALL be reported, and the list SHALL show what is left on disk.

#### Scenario: The list of installed models

- **WHEN** Kyoto, Osaka and Stockholm are installed and the user opens the Storage page
- **THEN** each is listed once, with its enhancement, its size and its last use
- **AND** the total of their sizes and the count of three are shown above the list

#### Scenario: The face-finding model's row

- **WHEN** New York, the model that finds faces, is installed and the user opens the Storage page
- **THEN** its row names its family as Detection

#### Scenario: The default model is marked

- **WHEN** Kyoto is the model Upscale starts with on the Enhancements page
- **THEN** Kyoto's row is marked as the default
- **AND** Osaka's row is not

#### Scenario: Deleting a model after confirming

- **WHEN** the user asks to delete Osaka and confirms
- **THEN** Osaka is deleted from disk
- **AND** it is no longer listed, and the total no longer counts it

#### Scenario: Declining the confirmation

- **WHEN** the user asks to delete Osaka and then declines
- **THEN** Osaka is still on disk and listed
- **AND** the settings surface is still open with every draft as it was

#### Scenario: Deleting the default model

- **WHEN** the user asks to delete Kyoto, the default Upscale model
- **THEN** the question also says that adding Upscale will download it again

#### Scenario: Deleting a model a run is using

- **WHEN** a run is enhancing an image with Kyoto and the user confirms deleting Kyoto
- **THEN** the user is told Kyoto is in use
- **AND** Kyoto is still listed, and the run completes

