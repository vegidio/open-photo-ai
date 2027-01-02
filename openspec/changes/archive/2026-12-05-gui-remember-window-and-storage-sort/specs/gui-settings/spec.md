## ADDED Requirements

### Requirement: The window can reopen where and at the size it was last closed

The settings surface SHALL let the user choose whether the window reopens at the position and size it had when the
application last quit. For a user who has never chosen, it SHALL be on. The choice SHALL be a preference like the
others: a draft until saved, and remembered across restarts.

Whenever the application quits, it SHALL remember the window's position and size, and whether the window was
maximised. It SHALL do so whether or not the choice is on, so switching the choice off and later back on restores the
last placement. A window that quits fullscreen SHALL be remembered at the position and size it had before it went
fullscreen, and not as fullscreen.

When the application starts with the choice on and a placement remembered, the window SHALL open at that position and
size, or maximised if it quit maximised. A remembered size smaller than the window's minimum SHALL open at the minimum.
A remembered position that overlaps none of the displays connected at launch SHALL be disregarded, and the window
SHALL open as it does with the choice off.

When the application starts with the choice off, or with no placement remembered, the window SHALL open centred on
the main display at its minimum size.

#### Scenario: The choice is on for a new user

- **WHEN** a user who never chose opens the settings surface
- **THEN** remembering the window's size and position reads as on

#### Scenario: The window reopens where it was

- **WHEN** the choice is on and the user moves and enlarges the window, quits, and starts the application again
- **THEN** the window opens at the position and size it had when the application quit

#### Scenario: A maximised window reopens maximised

- **WHEN** the choice is on and the application quits with the window maximised
- **THEN** on the next start the window opens maximised

#### Scenario: A fullscreen window reopens as a normal window

- **WHEN** the choice is on and the application quits with the window fullscreen
- **THEN** on the next start the window opens, not fullscreen, at the position and size it had before it went
  fullscreen

#### Scenario: The display the window was on is gone

- **WHEN** the choice is on and the window was last on a display that is no longer connected
- **THEN** on the next start the window opens centred on the main display at its minimum size

#### Scenario: The choice is off

- **WHEN** the user switches the choice off, saves, moves and enlarges the window, quits, and starts the application
  again
- **THEN** the window opens centred on the main display at its minimum size

#### Scenario: Switching the choice back on

- **WHEN** the choice is off, the application quits with the window moved and enlarged, and the user switches the
  choice back on, saves, and restarts the application
- **THEN** the window opens at the position and size it had when the application last quit

#### Scenario: The choice is a draft

- **WHEN** the user switches the choice off and cancels
- **THEN** remembering the window's size and position still reads as on

## MODIFIED Requirements

### Requirement: The settings surface lists the installed models and deletes one after the user confirms

The Storage page SHALL list the installed models, one row per model, with the enhancement it belongs to, its size on
disk and when it was last used, and SHALL show the total size and the number of models above the list.

The list SHALL be ordered by last use, the most recently used model first. Models with no recorded use SHALL come
after every model with one. Models with the same last use, and models with no recorded use among themselves, SHALL
keep the catalogue's order. The list SHALL keep this order after a model is deleted.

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

#### Scenario: The most recently used model is listed first

- **WHEN** Kyoto was last used today, Stockholm yesterday and Osaka ten days ago, and the user opens the Storage page
- **THEN** the list reads Kyoto, Stockholm, Osaka from the top

#### Scenario: Models never used are listed last

- **WHEN** Osaka was used ten days ago and Kyoto and Stockholm have no recorded use
- **THEN** Osaka is listed first
- **AND** Kyoto and Stockholm follow it, in the catalogue's order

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
- **AND** the remaining models are still listed most recently used first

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

### Requirement: A page's settings can be reset to their defaults

The settings surface SHALL offer a way to put the settings on the page being viewed back to their defaults. Only that
page's settings SHALL change; the settings on the other pages SHALL be left as they are in the draft.

A reset SHALL change the draft and nothing else. Nothing SHALL be applied until the user saves, and cancelling after a
reset SHALL leave every preference as it was when the surface was opened. A reset SHALL NOT empty the image cache,
delete a model, or undo either. A reset SHALL NOT change or forget the remembered window placement.

A setting's default SHALL be the value it reads as for a user who has never chosen: the language the application
would start in on a first launch, the window's size and position remembered, the particle field, analytics on, the
automatic processor, each enhancement's first catalogue model at its first quality level, every enhancement allowed
for Autopilot, each export format's starting quality, and unused models deleted after 30 days.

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

#### Scenario: Resetting the General page

- **WHEN** the user switches off remembering the window's size and position, then resets the General page
- **THEN** remembering the window's size and position reads as on

#### Scenario: Resetting the Storage page

- **WHEN** the user switches auto-delete off, sets 90 days, then resets the Storage page
- **THEN** auto-delete reads as on, after 30 days
- **AND** no model and no cached result is removed
