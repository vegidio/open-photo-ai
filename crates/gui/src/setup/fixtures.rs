//! Test data shared by the setup's, the state's and the shell's tests.

use super::state::{RowState, SetupRow};
use super::{ProgressRow, Report};

/// `gui_tauri`'s `PLAN` fixture: the four components with the sizes its tests use.
pub fn plan_rows() -> Vec<SetupRow> {
    vec![
        SetupRow::queued("ONNX Runtime", 184_000_000),
        SetupRow::queued("NVIDIA CUDA", 612_000_000),
        SetupRow::queued("NVIDIA cuDNN", 412_000_000),
        SetupRow::queued("NVIDIA TensorRT", 1_000_000),
    ]
}

/// [`plan_rows`] as the report that carries it.
pub fn plan() -> Report {
    Report::Plan(plan_rows())
}

/// One progress report.
pub fn progress(name: &str, state: RowState, fraction: f64) -> Report {
    Report::Progress(ProgressRow { name: name.into(), state, fraction })
}
