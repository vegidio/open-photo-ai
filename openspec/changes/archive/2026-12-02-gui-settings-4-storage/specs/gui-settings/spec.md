## MODIFIED Requirements

### Requirement: A setting is a draft until it is saved, and cancelling restores everything

While the settings surface is open, every preference the user changes SHALL be held as a draft. Saving SHALL make
every draft the application's actual preference. Cancelling or dismissing SHALL restore every preference to what it
was when the surface was opened, with no exception for any individual setting.

Nothing outside the surface SHALL observe a draft. A preference that is acted on the moment a control is touched
cannot be undone by cancelling, so anything the application does in response to a preference SHALL happen on save
rather than on the change - which is why the chosen language takes effect only once the user saves.

A draft SHALL NOT be recorded where preferences survive a restart. Saving is what records one. Quitting, crashing or
losing power while the surface is open is the one exit that neither button is on: a draft written down as the control
moved would outlive the session that made it and be read at the next launch as a preference the user chose, which is
a cancellation the user can never perform.

Restoring SHALL cover every preference the surface holds. A setting that is added to the surface and left out of the
restore is one that cancelling silently keeps, which is indistinguishable to the user from the application ignoring
the button.

The storage actions - emptying the image cache and deleting a model - are not preferences and SHALL NOT be drafts.
They change what is on disk once the user has asked for them (and, for a delete, confirmed), and neither saving nor
cancelling SHALL change their outcome. A file deleted cannot be restored by a button, so the surface SHALL NOT present
either action as something cancelling would undo.

#### Scenario: Cancelling several changes at once

- **WHEN** the user changes the language, the processor, a default model and an export quality, then cancels
- **THEN** all four are what they were before the surface was opened
- **AND** the application is still in the language it was in

#### Scenario: Saving applies the language

- **WHEN** the user picks a different language and saves
- **THEN** the application's text is shown in the chosen language

#### Scenario: A language picked but not saved is never applied

- **WHEN** the user picks a different language and then cancels
- **THEN** the application's text is unchanged throughout, before and after

#### Scenario: The application stops while a draft is open

- **WHEN** the user changes a setting and the application stops before they save or cancel
- **THEN** the next launch reads that preference as it was before the surface was opened

#### Scenario: A model deleted and then cancelled

- **WHEN** the user deletes a model, confirms, and then cancels the settings surface
- **THEN** the model is still deleted
- **AND** every preference is what it was before the surface was opened

### Requirement: The settings surface is divided into pages, one shown at a time

The settings surface SHALL divide its preferences into five pages - General, Performance, Enhancements, Export and
Storage - and SHALL show one page at a time. A list of the five pages SHALL always be visible beside it, and choosing a
page from that list SHALL show that page in place of the one before it.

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

### Requirement: A page's settings can be reset to their defaults

The settings surface SHALL offer a way to put the settings on the page being viewed back to their defaults. Only that
page's settings SHALL change; the settings on the other pages SHALL be left as they are in the draft.

A reset SHALL change the draft and nothing else. Nothing SHALL be applied until the user saves, and cancelling after a
reset SHALL leave every preference as it was when the surface was opened. A reset SHALL NOT empty the image cache,
delete a model, or undo either.

A setting's default SHALL be the value it reads as for a user who has never chosen: the language the application
would start in on a first launch, the particle field, analytics on, the automatic processor, each enhancement's first
catalogue model at its first quality level, every enhancement allowed for Autopilot, each export format's starting
quality, and unused models deleted after 30 days.

#### Scenario: Resetting the Export page

- **WHEN** the user changes the JPEG quality and the language, then resets the Export page
- **THEN** every export quality reads its starting value
- **AND** the language still reads as the user changed it

#### Scenario: A reset is a draft

- **WHEN** the user resets a page and then cancels
- **THEN** every preference is what it was before the surface was opened

#### Scenario: A reset that is saved

- **WHEN** the user resets the Enhancements page and saves
- **THEN** every enhancement defaults to its first catalogue model at its first quality level
- **AND** Autopilot may suggest every enhancement

#### Scenario: Resetting the Storage page

- **WHEN** the user switches auto-delete off, sets 90 days, then resets the Storage page
- **THEN** auto-delete reads as on, after 30 days
- **AND** no model and no cached result is removed

## ADDED Requirements

### Requirement: The settings surface shows the image cache's size and can empty it

The Storage page SHALL show how much disk the image cache - the stored results of runs, which make a repeated run
instant - takes, and SHALL offer to empty it.

Emptying SHALL happen as soon as the user asks, without a confirmation: the cache holds nothing a later run cannot
compute again. Once it has been emptied, the page SHALL show the size measured afterwards and SHALL say that the cache
is empty, offering no second empty until the surface is next opened.

A cache that is not kept on disk SHALL be shown with no size rather than a figure, and SHALL still be emptied on
request. A failure to empty the cache SHALL be reported to the user, and the page SHALL keep showing the size as it
was.

#### Scenario: Freeing the cache

- **WHEN** the cache holds 1.8 GB and the user chooses Free cache
- **THEN** the cache is emptied with no question asked
- **AND** the page shows the size measured after the clear and says the cache is empty

#### Scenario: A cache kept in memory

- **WHEN** the cache could not be opened on disk and is kept in memory
- **THEN** the page shows no size figure for it
- **AND** Free cache still empties it

#### Scenario: Freeing fails

- **WHEN** the user chooses Free cache and the cache cannot be emptied
- **THEN** the user is told it could not be emptied
- **AND** the size shown is unchanged

### Requirement: The settings surface lists the installed models and deletes one after the user confirms

The Storage page SHALL list the installed models, one row per model, with the enhancement it belongs to, its size on
disk and when it was last used, and SHALL show the total size and the number of models above the list.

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

### Requirement: Unused models are deleted after an age the user chooses

The settings surface SHALL hold two preferences: whether models unused for a while are deleted automatically, on by
default, and after how many days without use, 30 by default, from 1 to 365. Both SHALL be drafts like every other
preference, and SHALL survive a restart once saved.

A typed number of days SHALL be brought into the range when it is committed. Empty or non-numeric text SHALL leave the
previous number. While automatic deletion is off, the number SHALL be shown but SHALL NOT be editable. A remembered
value outside the range or of the wrong kind SHALL read as its default.

While automatic deletion is on, the page SHALL mark every listed model whose last use is older than the chosen number
of days, so the user can see what the next deletion will take before saving.

Once per launch, after setup succeeds, the application SHALL delete every installed model not used within the saved
number of days, if automatic deletion is saved as on. It SHALL do so in the background, without blocking or
interrupting the user, and SHALL skip any model a run is using. A saved change SHALL take effect from the next launch.
A model with no recorded use SHALL NOT be deleted by that launch's deletion.

#### Scenario: The first launch with the defaults

- **WHEN** a user who never opened Storage launches the application, and Saitama was last used 45 days ago
- **THEN** Saitama is deleted after setup finishes
- **AND** a model used 3 days ago is kept

#### Scenario: Automatic deletion switched off

- **WHEN** the user switches automatic deletion off and saves, and next launches the application
- **THEN** no model is deleted for being unused

#### Scenario: Typing a number of days outside the range

- **WHEN** the user types 500 into the number of days and leaves the box
- **THEN** the number reads 365

#### Scenario: Models the chosen age would delete are marked

- **WHEN** automatic deletion is on with 30 days, and Osaka was last used 88 days ago and Kyoto today
- **THEN** Osaka's last use is marked
- **AND** Kyoto's is not

#### Scenario: A change is not applied until saved

- **WHEN** the user sets the number of days to 1 and cancels
- **THEN** the next launch deletes only models unused for longer than the number saved before
