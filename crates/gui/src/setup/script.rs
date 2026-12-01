//! A scripted setup for debug builds, selected by `OPAI_GUI_SETUP_SCRIPT`, which makes the dialog reproducible.
//!
//! On macOS the real plan is one row, so the queued state, the hand-off, the weighting and extraction under a later row
//! cannot be seen in a real run. The script sends the same [`Report`] values the real callbacks build, through the same
//! channel, on `tokio::time` delays. Release builds do not compile this module.
//!
//! - `progress`: a four-row plan with the real names and sizes. The runtime is already installed, CUDA downloads and
//!   then extracts, the hand-off happens, cuDNN downloads, and then the script holds with no outcome - the dialog stays
//!   up for as long as it is wanted.
//! - `failure`: the same script, failing part way through CUDA's download with a transfer error.

use std::time::Duration;

use async_channel::Sender;

use super::state::RowState;
use super::{Outcome, PlanRow, ProgressRow, Report, SetupError, send};

/// The environment variable that selects a script.
const VARIABLE: &str = "OPAI_GUI_SETUP_SCRIPT";

/// How often a transfer reports.
const TICK: Duration = Duration::from_millis(50);

/// `opai` gives extraction the last fifth of a component's bar.
const DOWNLOADED: f64 = 0.8;

/// Which script to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Progress,
    Failure,
}

impl Script {
    /// The script `OPAI_GUI_SETUP_SCRIPT` names, if any. An unknown value is logged and the real initialization runs.
    pub fn from_env() -> Option<Self> {
        let value = std::env::var(VARIABLE).ok()?;
        match value.as_str() {
            "progress" => Some(Self::Progress),
            "failure" => Some(Self::Failure),
            other => {
                tracing::warn!(value = other, "unknown {VARIABLE}; running the real initialization");
                None
            }
        }
    }

    /// Plays the script into `sender`. `Progress` never resolves.
    pub async fn play(self, sender: Sender<Report>) -> Outcome {
        tracing::info!(script = ?self, "playing a scripted setup in place of the real initialization");

        send(
            &sender,
            Report::Plan(vec![
                PlanRow { name: "ONNX Runtime".into(), size: 184_000_000 },
                PlanRow { name: "NVIDIA CUDA".into(), size: 612_000_000 },
                PlanRow { name: "NVIDIA cuDNN".into(), size: 412_000_000 },
                PlanRow { name: "NVIDIA TensorRT".into(), size: 1_000_000 },
            ]),
        );
        tokio::time::sleep(Duration::from_millis(400)).await;
        report(&sender, "ONNX Runtime", RowState::Installed, 1.0);

        // The pause before the first transfer: the dialog opens on CUDA's first report, not before.
        tokio::time::sleep(Duration::from_millis(600)).await;

        let stop = match self {
            Self::Progress => DOWNLOADED,
            Self::Failure => 0.45,
        };
        ramp(&sender, "NVIDIA CUDA", RowState::Downloading, 0.0, stop, Duration::from_secs(6)).await;

        if self == Self::Failure {
            return Err(SetupError::Initialize(opai::InitError::Transfer {
                dependency: "NVIDIA CUDA",
                reason: "error sending request for url (https://github.com/vegidio/open-photo-ai/releases/download/\
                         cuda/12.9.1/cuda-12.9.1-linux-x64.7z): connection closed before message completed"
                    .into(),
            }));
        }

        ramp(&sender, "NVIDIA CUDA", RowState::Extracting, DOWNLOADED, 1.0, Duration::from_secs(3)).await;

        // The hand-off: CUDA has finished and cuDNN has reported nothing yet.
        tokio::time::sleep(Duration::from_millis(1500)).await;

        ramp(&sender, "NVIDIA cuDNN", RowState::Downloading, 0.0, 0.45, Duration::from_secs(4)).await;

        tracing::info!("the scripted setup is holding");
        std::future::pending().await
    }
}

fn report(sender: &Sender<Report>, name: &str, state: RowState, fraction: f64) {
    send(sender, Report::Progress(ProgressRow { name: name.into(), state, fraction }));
}

/// Reports `name` moving from `from` to `to` over `over`, one report per [`TICK`].
async fn ramp(sender: &Sender<Report>, name: &str, state: RowState, from: f64, to: f64, over: Duration) {
    let steps = (over.as_millis() / TICK.as_millis()).max(1) as u32;
    for step in 0..=steps {
        report(sender, name, state, from + (to - from) * f64::from(step) / f64::from(steps));
        if step < steps {
            tokio::time::sleep(TICK).await;
        }
    }
}
