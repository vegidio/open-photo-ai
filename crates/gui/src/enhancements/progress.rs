//! How a run's reports reach the window, and what the progress chip draws from them.
//!
//! `opai` calls a run's `on_progress` from tokio's blocking threads, up to thousands of times per run: once per tile, per
//! region and per pass. The chip only ever draws the latest state, so the reports cross into GPUI as *latest wins*: a
//! [`Mailbox`] overwrites one slot and rings a wake that holds at most one ring, and the run's drain takes the slot at
//! most once per frame. This replaces `gui_tauri`'s IPC thinning, which existed to keep messages off the webview bridge.

use std::sync::{Arc, Mutex, PoisonError};

use async_channel::{Receiver, Sender, TrySendError};
use opai::{Family, InferenceProgress, OnInference, Stage};
use rust_i18n::t;

/// The sending half: what `opai` reports into. Cheap to clone, `Send + Sync`.
#[derive(Clone)]
pub struct Mailbox {
    slot: Arc<Mutex<Option<InferenceProgress>>>,
    wake: Sender<()>,
}

/// The receiving half: what the run's drain waits on and takes from.
pub struct Inbox {
    slot: Arc<Mutex<Option<InferenceProgress>>>,
    wake: Receiver<()>,
}

/// A fresh mailbox and the inbox it delivers to.
pub fn mailbox() -> (Mailbox, Inbox) {
    let slot = Arc::new(Mutex::new(None));
    // One ring at most: a report that finds a ring already pending has nothing to add, since the slot it overwrote is
    // what the pending ring will take.
    let (wake, woken) = async_channel::bounded(1);
    (Mailbox { slot: slot.clone(), wake }, Inbox { slot, wake: woken })
}

impl Mailbox {
    /// Keeps `report` as the latest, replacing whatever was not taken yet, and rings the inbox unless a ring is pending.
    pub fn post(&self, report: &InferenceProgress) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(report.clone());
        match self.wake.try_send(()) {
            Ok(()) | Err(TrySendError::Full(())) => {}
            // The run's drain is gone, because the run was displaced: the report reaches nothing, as it should.
            Err(TrySendError::Closed(())) => {}
        }
    }

    /// This mailbox as `opai`'s progress callback.
    pub fn callback(&self) -> OnInference {
        let mailbox = self.clone();
        Arc::new(move |report: &InferenceProgress| mailbox.post(report))
    }
}

impl Inbox {
    /// Waits for a ring. `false` once every [`Mailbox`] is gone and nothing is pending: the run is over.
    pub async fn wait(&self) -> bool {
        self.wake.recv().await.is_ok()
    }

    /// The latest report not yet taken, if any.
    pub fn take(&self) -> Option<InferenceProgress> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Takes a pending ring without waiting, answering whether there was one. For the tests.
    #[cfg(test)]
    pub fn try_wait(&self) -> bool {
        self.wake.try_recv().is_ok()
    }
}

/// What the chip names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// Nothing reported yet: something is running and has not said what.
    Enhancing,
    /// A model is being fetched, at this whole percentage of its own transfer.
    Downloading(u32),
    /// An enhancement of this family is running, or was served from the run cache.
    Named(Family),
}

/// What the progress chip draws: its label, and how full it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Indicator {
    pub label: Label,
    /// How far the whole chain has got, in `0..=1`.
    pub fraction: f64,
}

impl Indicator {
    /// A run asked for that has not reported yet: empty, labelled Enhancing.
    pub const WAITING: Self = Self { label: Label::Enhancing, fraction: 0.0 };

    /// What `report` draws.
    ///
    /// - While a model is fetched, the fetch's own percentage, since a fetch occupies only the head of one operation's
    ///   share of the bar and would otherwise read as a stall.
    /// - Otherwise the enhancement's short name. A detection reads as Face Recovery, the enhancement that needed it
    ///   (`gui_tauri`'s `REPORTED_AS`): it is offered by no menu, and its download is the first thing a user sees of a
    ///   face recovery.
    /// - The fill is the chain's fraction, which `opai` keeps moving forward over the detection and every operation.
    pub fn of(report: &InferenceProgress) -> Self {
        let label = match &report.stage {
            Stage::Installing(install) => Label::Downloading(percent(install.fraction)),
            _ => match report.subject.family() {
                Family::Detection => Label::Named(Family::FaceRecovery),
                family => Label::Named(family),
            },
        };
        Self { label, fraction: report.chain_fraction.clamp(0.0, 1.0) }
    }

    /// The label in the window's language.
    pub fn text(&self) -> String {
        match self.label {
            Label::Downloading(percent) => t!("preview.progress.downloading", percent = percent).to_string(),
            Label::Named(family) => match short_name_key(family) {
                Some(key) => t!(key).to_string(),
                None => t!("preview.progress.enhancing").to_string(),
            },
            Label::Enhancing => t!("preview.progress.enhancing").to_string(),
        }
    }
}

/// A fraction as a whole percentage, `toPercent`'s rounding.
fn percent(fraction: f64) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// The catalogue key of `family`'s short name, the chip's label: `ENHANCEMENTS`' `shortNameKey`. Detection has none of
/// its own; [`Indicator::of`] reads it as Face Recovery before it gets here.
fn short_name_key(family: Family) -> Option<&'static str> {
    match family {
        Family::Denoise => Some("preview.progress.denoise"),
        Family::FaceRecovery => Some("preview.progress.faceRecovery"),
        Family::Colorization => Some("preview.progress.colorization"),
        Family::LightAdjustment => Some("preview.progress.lightAdjustment"),
        Family::ColorBalance => Some("preview.progress.colorBalance"),
        Family::Sharpen => Some("preview.progress.sharpen"),
        Family::Upscale => Some("preview.progress.upscale"),
        Family::Detection => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use opai::{Dependency, Family, InferenceProgress, ParameterValues, Phase, Progress, Stage, Subject, catalogue};

    use super::{Indicator, Label, mailbox};

    /// A report about `family`'s first published model at `stage`, `chain` of the way through the chain.
    pub fn report(family: Family, stage: Stage, chain: f64) -> InferenceProgress {
        let entry = catalogue().iter().find(|entry| entry.family == family).expect("the family is published");
        let variant = &entry.variants[0];
        let subject: Subject = variant.build(variant.precisions[0], &ParameterValues::new()).expect("buildable");
        InferenceProgress { subject: Arc::new(subject), stage, operation_fraction: chain, chain_fraction: chain }
    }

    /// An install report at `fraction` of the fetch.
    pub fn installing(fraction: f64) -> Stage {
        Stage::Installing(Progress {
            dependency: Dependency::Runtime,
            phase: Phase::Downloading,
            bytes: 0,
            total: None,
            fraction,
        })
    }

    #[test]
    fn five_thousand_reports_between_two_drains_are_one_update_carrying_the_last() {
        let (mailbox, inbox) = mailbox();
        let callback = mailbox.callback();
        for index in 0..5000 {
            callback(&report(Family::Upscale, Stage::Running, f64::from(index) / 5000.0));
        }

        assert!(inbox.try_wait(), "no wake was rung");
        let taken = inbox.take().expect("the latest report is held");
        assert_eq!(taken.chain_fraction, 4999.0 / 5000.0, "an earlier report was kept");
        assert!(!inbox.try_wait(), "more than one wake was pending");
        assert!(inbox.take().is_none(), "the slot was not emptied");
    }

    #[test]
    fn a_report_after_the_drain_is_gone_reaches_nothing() {
        let (mailbox, inbox) = mailbox();
        drop(inbox);

        mailbox.post(&report(Family::Upscale, Stage::Running, 0.5));
    }

    #[test]
    fn an_install_report_reads_its_own_rounded_percentage() {
        let indicator = Indicator::of(&report(Family::Upscale, installing(0.416), 0.05));

        assert_eq!(indicator.label, Label::Downloading(42));
        assert_eq!(indicator.fraction, 0.05, "the fill is not the chain's");
        assert_eq!(indicator.text(), "Downloading 42%");
    }

    #[test]
    fn a_detection_report_names_face_recovery() {
        let indicator = Indicator::of(&report(Family::Detection, Stage::Running, 0.1));

        assert_eq!(indicator.label, Label::Named(Family::FaceRecovery));
        assert_eq!(indicator.text(), "Face Recovery");
    }

    #[test]
    fn a_running_report_names_its_enhancement_and_fills_to_the_chain() {
        let indicator = Indicator::of(&report(Family::LightAdjustment, Stage::Cached, 0.75));

        assert_eq!(indicator, Indicator { label: Label::Named(Family::LightAdjustment), fraction: 0.75 });
        assert_eq!(indicator.text(), "Light Adjust");
    }

    #[test]
    fn nothing_reported_yet_is_enhancing_at_zero() {
        assert_eq!(Indicator::WAITING.fraction, 0.0);
        assert_eq!(Indicator::WAITING.text(), "Enhancing");
    }
}
