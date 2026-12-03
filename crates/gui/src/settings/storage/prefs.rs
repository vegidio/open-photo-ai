//! The two auto-delete preferences as the settings file stores them, and the sweep that reads them once per launch.

use super::*;

/// Whether unused models are deleted, for a user who never chose.
pub const AUTO_DELETE: bool = true;
/// After how many days without use, for a user who never chose.
pub const AUTO_DELETE_DAYS: u16 = 30;
/// The fewest and the most days the box accepts.
pub const DAYS_MIN: u16 = 1;
pub const DAYS_MAX: u16 = 365;

/// A day, as the sweep and the relative dates count it: 24 hours.
pub(super) const DAY: u64 = 86_400;

/// Reads the stored auto-delete choice, answering anything but a boolean with on and a warning, so it costs the file
/// nothing else.
pub(in crate::settings) fn lenient_auto_delete<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    lenient_or(deserializer, AUTO_DELETE, "auto-delete choice")
}

/// Reads the stored number of days: a finite number that rounds into `1..=365`. Anything else - a string, `null`, or a
/// number outside the range - reads as [`AUTO_DELETE_DAYS`] with a warning, and costs the file nothing else.
///
/// Out of range is dropped rather than clamped, as the export qualities are: a 4000 written by something other than
/// this application is no evidence the user wanted 365.
pub(in crate::settings) fn lenient_auto_delete_days<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<u16, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let days = value
        .as_f64()
        .filter(|days| days.is_finite())
        .map(f64::round)
        .filter(|days| (f64::from(DAYS_MIN)..=f64::from(DAYS_MAX)).contains(days));
    Ok(match days {
        Some(days) => days as u16,
        None => {
            tracing::warn!(%value, "unusable auto-delete days in the GUI settings; using {AUTO_DELETE_DAYS}");
            AUTO_DELETE_DAYS
        }
    })
}

/// How long a model may go unused before the sweep deletes it, or `None` while auto-delete is off.
pub fn sweep_age(settings: &Settings) -> Option<Duration> {
    settings.auto_delete.then(|| Duration::from_secs(u64::from(settings.auto_delete_days) * DAY))
}

/// The sweep, once per launch: called when setup succeeds, after the [`Ready`] global is set. If the saved settings
/// have auto-delete on, asks `opai` to delete every model unused for longer than the saved number of days.
///
/// In the background: the tokio task is detached and nothing in the UI waits on it or shows its result, which `opai`
/// logs as a summary of what was deleted and a warning per model skipped; a failure to list the models is logged here.
/// `opai` skips a model a run is using, and makes a run that asks for one mid-delete wait and reinstall it, so nothing
/// here orders the sweep against anything else.
///
/// Once: [`Setup::start`](crate::setup::Setup::start) refuses to begin after a success, so a success, and this, happen
/// at most once per process.
pub fn sweep_after_setup(cx: &mut App) {
    let Some(age) = sweep_age(&crate::settings::get(cx)) else {
        tracing::debug!("auto-delete is off; no model sweep this launch");
        return;
    };
    #[cfg(test)]
    test_sweeps::record();

    let (opai, handle) = match backend(cx) {
        Ok(backend) => backend,
        Err(reason) => {
            tracing::warn!(%reason, "nothing to sweep the models with");
            return;
        }
    };

    // `opai` logs what the sweep deleted and each model it left.
    drop(handle.spawn(async move {
        if let Err(error) = opai.sweep_models(age).await {
            tracing::warn!(%error, "the model sweep could not list the installed models");
        }
    }));
}

/// How many sweeps [`sweep_after_setup`] has asked for on this thread: the counter seam the setup tests read, since a
/// test cannot build the `Opai` a real sweep needs.
#[cfg(test)]
pub mod test_sweeps {
    use std::cell::Cell;

    thread_local! {
        static SWEEPS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn record() {
        SWEEPS.set(SWEEPS.get() + 1);
    }

    /// The sweeps asked for on this thread since the last reset.
    pub fn count() -> usize {
        SWEEPS.get()
    }

    pub fn reset() {
        SWEEPS.set(0);
    }
}
