## MODIFIED Requirements

### Requirement: The answer to the TensorRT question sets the processor, and is remembered apart from the preferences

Answering the TensorRT question (see `gui-setup`) SHALL set the processor preference: **Yes** to the automatic choice,
**No** to CUDA. The answer SHALL be applied and recorded at once, exactly as a processor saved from the settings
surface is - there is no draft to save or cancel, because the question is not the settings surface.

That the question was answered SHALL be remembered across restarts, apart from the preferences the settings surface
holds. It is not a preference: the settings surface SHALL NOT show it, and resetting a page to its defaults SHALL NOT
clear it, since doing so would ask a user who has already answered to answer again.

The processor preference and the record that the question was answered SHALL be stored together, so that a restart
can never find one without the other.

An answer recorded by an earlier application this one replaces SHALL NOT be read: a user upgrading from it is asked
once more, and their answer is then remembered as for any other user.

#### Scenario: Answering Yes

- **WHEN** the user answers Yes
- **THEN** the processor preference is the automatic choice
- **AND** the Performance page shows the automatic choice selected

#### Scenario: Answering No

- **WHEN** the user answers No
- **THEN** the processor preference is CUDA
- **AND** the Performance page shows CUDA selected

#### Scenario: The answer survives a restart

- **WHEN** the user answers the question and restarts the application
- **THEN** the processor preference is the one the answer set
- **AND** the question is not asked again

#### Scenario: Resetting the Performance page after answering

- **WHEN** the user answered No, then resets the Performance page and saves
- **THEN** the processor preference is the automatic choice
- **AND** the question is not asked on the next launch

#### Scenario: A user upgrading from the application this one replaces

- **WHEN** the application starts for the first time on a machine reporting TensorRT supported, where the
  application it replaces had recorded the question as answered
- **THEN** the question is asked
- **AND** once answered, it is not asked on any later launch

#### Scenario: Stored preferences without the record

- **WHEN** the application starts with stored preferences that predate the record of the question being answered
- **THEN** the preferences they hold are kept
- **AND** the question is treated as never answered
