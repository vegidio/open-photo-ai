//! A scripted setup for debug builds, selected by `OPAI_GUI_SETUP_SCRIPT`, which makes the dialog reproducible.
//!
//! On macOS the real plan is one row, so the queued state, the hand-off, the weighting, extraction under a later row and
//! most failure shapes cannot be seen in a real run. The script sends the same [`Report`] values the real callbacks
//! build, through the same channel, on `tokio::time` delays. Release builds do not compile this module.
//!
//! Every script plans the same four rows with the real names and sizes. All but `failure-first` and
//! `failure-unrecoverable` open the same way: the runtime is already installed, and the dialog opens on CUDA's first
//! report.
//!
//! | Value                   | What happens                                                         | Shape | Kind          |
//! |-------------------------|----------------------------------------------------------------------|-------|---------------|
//! | `progress`              | CUDA downloads and extracts, the hand-off, cuDNN downloads, holds    | -     | -             |
//! | `failure`               | fails part way through CUDA's download                               | rest  | Transfer      |
//! | `failure-first`         | nothing installed yet; fails part way through the runtime's download | first | Transfer      |
//! | `failure-last`          | fails part way through TensorRT's download, after the other three    | last  | Transfer      |
//! | `failure-handoff`       | fails after CUDA finishes and before cuDNN reports                   | none  | Other         |
//! | `failure-none`          | fails after every row reports installed                              | none  | Other         |
//! | `failure-unrecoverable` | fails before the plan, with `UnsupportedPlatform`                    | none  | Unrecoverable |
//! | `tensorrt`              | the real initialization, then a report that offers CUDA and TensorRT | -     | -             |
//! | `location-new`          | the location screen for a new user; Continue then plays `progress`   | -     | -             |
//! | `location-missing`      | the same screen, for a location whose drive is missing               | -     | -             |
//!
//! The two `location-` scripts read the real default location, free space and download size, and check a picked folder
//! for real, but Continue records nothing and never restarts. Every other script skips the location step, so a script
//! plays whether or not this user has a location.
//!
//! Try again plays the same script again, since each attempt reads the variable afresh.
//!
//! `tensorrt` is the one script that reaches `Ready`, which needs a real `Opai`: it runs the real initialization (and
//! its dialog, if this machine has something to install) and widens only the providers it reports, so the TensorRT
//! question can be seen on a machine without an NVIDIA GPU. The answer is written to the real `gui-settings.json`, so the
//! question is asked once, as on a real machine. To see it again, remove `tensorrt_asked` from that file (in
//! `opai::app_dir()`; on macOS `~/Library/Application Support/io.vinicius.opai/`).

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::{App, Task};
use opai::{InitError, LibraryPath, LocationError, SupportedProviders};

use super::location::{Folder, Locations, Native, Standing};
use super::state::{RowState, SetupRow};
use super::{Outcome, ProgressRow, Ready, Report, SetupError, initialize, send};

/// The environment variable that selects a script.
const VARIABLE: &str = "OPAI_GUI_SETUP_SCRIPT";

/// How often a transfer reports.
const TICK: Duration = Duration::from_millis(50);

/// `opai` gives extraction the last fifth of a component's bar.
const DOWNLOADED: f64 = 0.8;

const RUNTIME: &str = "ONNX Runtime";
const CUDA: &str = "NVIDIA CUDA";
const CUDNN: &str = "NVIDIA cuDNN";
const TENSORRT: &str = "NVIDIA TensorRT";

/// Which script to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Progress,
    Failure,
    FailureFirst,
    FailureLast,
    FailureHandoff,
    FailureNone,
    FailureUnrecoverable,
    TensorRt,
    LocationNew,
    LocationMissing,
}

impl Script {
    /// The script `OPAI_GUI_SETUP_SCRIPT` names, if any. An unknown value is logged and the real initialization runs.
    pub fn from_env() -> Option<Self> {
        let value = std::env::var(VARIABLE).ok()?;
        match value.as_str() {
            "progress" => Some(Self::Progress),
            "failure" => Some(Self::Failure),
            "failure-first" => Some(Self::FailureFirst),
            "failure-last" => Some(Self::FailureLast),
            "failure-handoff" => Some(Self::FailureHandoff),
            "failure-none" => Some(Self::FailureNone),
            "failure-unrecoverable" => Some(Self::FailureUnrecoverable),
            "tensorrt" => Some(Self::TensorRt),
            "location-new" => Some(Self::LocationNew),
            "location-missing" => Some(Self::LocationMissing),
            other => {
                tracing::warn!(value = other, "unknown {VARIABLE}; running the real initialization");
                None
            }
        }
    }

    /// What the setup asks about the storage location while this script is selected.
    pub fn locations(self) -> Rc<dyn Locations> {
        let missing = if cfg!(windows) { "D:\\" } else { "/Volumes/Photos" };
        let standing = match self {
            Self::LocationNew => Standing::NotChosen,
            Self::LocationMissing => Standing::Unavailable(Some(missing.into())),
            _ => Standing::Available,
        };
        // `tensorrt` runs the real initialization, so what it finds missing is asked about for real.
        Rc::new(Rehearsed { standing, records: self == Self::TensorRt })
    }

    /// Plays the script into `sender`. `Progress`, and the location scripts that go on as it does, never resolve.
    pub async fn play(self, sender: Sender<Report>) -> Outcome {
        tracing::info!(script = ?self, "playing a scripted setup in place of the real initialization");

        if self == Self::TensorRt {
            // The only fake: what the report offers. Everything else, the answer's write included, is real.
            let Ready { opai, providers } = initialize(sender).await?;
            let providers = SupportedProviders { cuda: true, tensorrt: true, ..providers };
            return Ok(Ready { opai, providers });
        }

        if self == Self::FailureUnrecoverable {
            tokio::time::sleep(Duration::from_millis(400)).await;
            return Err(SetupError::Initialize(InitError::UnsupportedPlatform {
                dependency: RUNTIME,
                os: std::env::consts::OS,
                arch: std::env::consts::ARCH,
            }));
        }

        send(
            &sender,
            Report::Plan(
                [(RUNTIME, 184_000_000), (CUDA, 612_000_000), (CUDNN, 412_000_000), (TENSORRT, 1_000_000)]
                    .into_iter()
                    .map(|(name, size)| SetupRow::queued(name, size))
                    .collect(),
            ),
        );
        tokio::time::sleep(Duration::from_millis(400)).await;

        if self == Self::FailureFirst {
            ramp(&sender, RUNTIME, RowState::Downloading, 0.0, 0.3, Duration::from_secs(3)).await;
            return Err(transfer(RUNTIME, "runtime/1.30.0/onnxruntime-osx-arm64-1.30.0.7z"));
        }

        report(&sender, RUNTIME, RowState::Installed, 1.0);

        // The pause before the first transfer: the dialog opens on CUDA's first report, not before.
        tokio::time::sleep(Duration::from_millis(600)).await;

        let stop = if self == Self::Failure { 0.45 } else { DOWNLOADED };
        ramp(&sender, CUDA, RowState::Downloading, 0.0, stop, Duration::from_secs(6)).await;

        if self == Self::Failure {
            return Err(transfer(CUDA, "cuda/12.9.1/cuda-12.9.1-linux-x64.7z"));
        }

        ramp(&sender, CUDA, RowState::Extracting, DOWNLOADED, 1.0, Duration::from_secs(3)).await;

        // The hand-off: CUDA has finished and cuDNN has reported nothing yet.
        tokio::time::sleep(Duration::from_millis(1500)).await;

        if self == Self::FailureHandoff {
            return Err(io_failure("NVIDIA CUDA/.installed", std::io::ErrorKind::PermissionDenied));
        }

        if matches!(self, Self::Progress | Self::LocationNew | Self::LocationMissing) {
            ramp(&sender, CUDNN, RowState::Downloading, 0.0, 0.45, Duration::from_secs(4)).await;
            tracing::info!("the scripted setup is holding");
            return std::future::pending().await;
        }

        ramp(&sender, CUDNN, RowState::Downloading, 0.0, DOWNLOADED, Duration::from_secs(3)).await;
        ramp(&sender, CUDNN, RowState::Extracting, DOWNLOADED, 1.0, Duration::from_secs(1)).await;

        let stop = if self == Self::FailureLast { 0.5 } else { DOWNLOADED };
        ramp(&sender, TENSORRT, RowState::Downloading, 0.0, stop, Duration::from_secs(2)).await;

        if self == Self::FailureLast {
            return Err(transfer(TENSORRT, "tensorrt/10.14.1/tensorrt-10.14.1-linux-x64.7z"));
        }

        // `FailureNone`: every row installed, then a failure that belongs to none of them.
        ramp(&sender, TENSORRT, RowState::Extracting, DOWNLOADED, 1.0, Duration::from_secs(1)).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        Err(io_failure("manifest.json", std::io::ErrorKind::StorageFull))
    }
}

/// [`Native`] with the script's word for where the location stands, and nothing recorded unless it `records`.
struct Rehearsed {
    standing: Standing,
    records: bool,
}

impl Locations for Rehearsed {
    fn standing(&self, _: &mut App) -> Task<Result<Standing, LocationError>> {
        Task::ready(Ok(self.standing.clone()))
    }

    fn default_folder(&self, cx: &mut App) -> Task<Result<Folder, LocationError>> {
        Native.default_folder(cx)
    }

    fn check(&self, path: PathBuf, cx: &mut App) -> Task<Result<Folder, LocationError>> {
        Native.check(path, cx)
    }

    fn choose(&self, folder: Folder, cx: &mut App) -> Task<Result<(), LocationError>> {
        if self.records {
            return Native.choose(folder, cx);
        }
        tracing::info!("a scripted setup records no storage location");
        Task::ready(Ok(()))
    }

    fn free_space(&self, path: PathBuf, cx: &mut App) -> Task<Option<u64>> {
        Native.free_space(path, cx)
    }

    fn download_size(&self, cx: &mut App) -> Task<Option<u64>> {
        Native.download_size(cx)
    }

    fn follow_library_path(&self, cx: &mut App) -> Task<Result<LibraryPath, InitError>> {
        if self.records { Native.follow_library_path(cx) } else { Task::ready(Ok(LibraryPath::Ready)) }
    }

    fn restart(&self, cx: &mut App) {
        Native.restart(cx);
    }
}

/// A transfer that failed part way, as `opai` reports one, with the long reason a real one carries.
fn transfer(dependency: &'static str, asset: &str) -> SetupError {
    SetupError::Initialize(InitError::Transfer {
        dependency,
        reason: format!(
            "error sending request for url (https://github.com/vegidio/open-photo-ai/releases/download/{asset}): \
             connection closed before message completed"
        ),
    })
}

/// A filesystem failure under the dependencies directory: an `InitError` variant [`super::Failure::of`] sends to `_`.
fn io_failure(file: &str, kind: std::io::ErrorKind) -> SetupError {
    let path = PathBuf::from("/Users/someone/Library/Application Support/open-photo-ai/dependencies").join(file);
    SetupError::Initialize(InitError::Io { path, source: std::io::Error::from(kind) })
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
