//! The export dialog (design screens 16a to 16e): the picked photographs, queued in pipeline order, beside the
//! settings that decide each file. `gui_tauri`'s `features/export/`, re-derived.
//!
//! - [`batch`]: the batch Save runs: its phase, each file's stage, what Abort stops, and each file's request.
//! - [`choices`]: what the settings column remembers across launches.
//! - [`queue`]: the queue's snapshot and grouping, what each row describes, and when one quality stands for the queue.
//! - [`dialog`]: the dialog the shell draws over the frame.
//! - [`written`]: the files this session's exports wrote, the only ones the dialog reveals.
//!
//! Every rule about a file's name, format and quality is `opai::export`'s, asked in-process; nothing is restated here.

pub mod batch;
pub mod choices;
pub mod dialog;
pub mod queue;
pub mod written;

/// Asks the shell to open the export dialog over the picked photographs: the sidebar's Export button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenExport;
