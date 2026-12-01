//! The tokio runtime `opai` runs on, owned by this front end and kept as a GPUI global.
//!
//! `Opai::initialize` and the work after it need tokio (they call `tokio::task::spawn_blocking`), and GPUI's executor is
//! not tokio. Each front end owns its runtime, as `cli` does, so `opai` stays runtime-agnostic.
//!
//! GPUI code never blocks on it: work is put on it with [`Handle::spawn`], and the `JoinHandle` - a plain future - is
//! awaited from a GPUI task.

use gpui_kit::{App, Global, SharedString};
use tokio::runtime::Handle;

/// The runtime, or why there is none.
pub enum Runtime {
    /// Built and running.
    Running(tokio::runtime::Runtime),
    /// Failed to build, or already shut down; the reason is what a caller reports.
    Unavailable(SharedString),
}

impl Global for Runtime {}

impl Runtime {
    /// Builds the multi-thread runtime. A failure is logged and kept as [`Runtime::Unavailable`], so the window still
    /// opens and setup reports the reason.
    pub fn build() -> Self {
        match tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("opai-tokio").build() {
            Ok(runtime) => Self::Running(runtime),
            Err(error) => {
                tracing::error!(%error, "could not build the async runtime");
                Self::Unavailable(format!("could not start the async runtime: {error}").into())
            }
        }
    }

    /// Registers the runtime as a global and shuts it down when the application quits.
    ///
    /// `shutdown_background` rather than a drop: dropping waits for blocking tasks, and a Quit pressed during a
    /// multi-gigabyte archive expansion would hang the process until it finished. The half-written install is redone
    /// by `opai`'s own integrity check on the next launch.
    pub fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let previous = std::mem::replace(
                cx.global_mut::<Runtime>(),
                Runtime::Unavailable("the async runtime was shut down".into()),
            );
            if let Runtime::Running(runtime) = previous {
                runtime.shutdown_background();
            }
            async {}
        })
        .detach();
    }
}

/// A handle to spawn on, or the reason there is no runtime.
pub fn handle(cx: &App) -> Result<Handle, SharedString> {
    match cx.try_global::<Runtime>() {
        Some(Runtime::Running(runtime)) => Ok(runtime.handle().clone()),
        Some(Runtime::Unavailable(reason)) => Err(reason.clone()),
        None => Err("the async runtime was never started".into()),
    }
}
