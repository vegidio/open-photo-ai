//! How a run's reports reach the window, and what the progress chip draws from them.
//!
//! `opai` calls a run's `on_progress` from tokio's blocking threads, up to thousands of times per run: once per tile, per
//! region and per pass. The chip only ever draws the latest state, so the reports cross into GPUI as *latest wins*: a
//! [`Mailbox`] overwrites one slot and rings a wake that holds at most one ring, and the run's drain takes the slot at
//! most once per frame.

use std::sync::{Arc, Mutex, PoisonError};

use crate::settings::enhancements::presented;
use async_channel::{Receiver, Sender};
use opai::{Family, InferenceProgress, OnInference, Stage};
use rust_i18n::t;

/// The sending half: what `opai` reports into. Cheap to clone, `Send + Sync` for a `Send` report.
///
/// Generic over the report, so an export's own [`ExportProgress`](crate::images::backend::ExportProgress) crosses
/// through the same latest-wins slot and wake as a canvas run's [`InferenceProgress`].
#[derive(Clone)]
pub struct Mailbox<T = InferenceProgress> {
    slot: Arc<Mutex<Option<T>>>,
    wake: Sender<()>,
}

/// The receiving half: what the run's drain waits on and takes from.
pub struct Inbox<T = InferenceProgress> {
    slot: Arc<Mutex<Option<T>>>,
    wake: Receiver<()>,
}

/// A fresh mailbox for a canvas run's reports and the inbox it delivers to.
pub fn mailbox() -> (Mailbox, Inbox) {
    mailbox_of()
}

/// A fresh mailbox for reports of type `T` and the inbox it delivers to.
pub fn mailbox_of<T>() -> (Mailbox<T>, Inbox<T>) {
    let slot = Arc::new(Mutex::new(None));
    // One ring at most: a report that finds a ring already pending has nothing to add, since the slot it overwrote is
    // what the pending ring will take.
    let (wake, woken) = async_channel::bounded(1);
    (Mailbox { slot: slot.clone(), wake }, Inbox { slot, wake: woken })
}

impl<T: Clone> Mailbox<T> {
    /// Keeps `report` as the latest, replacing whatever was not taken yet, and rings the inbox unless a ring is pending.
    pub fn post(&self, report: &T) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(report.clone());
        // Full: a ring is already pending. Closed: the run's drain is gone, because the run was displaced, and the
        // report reaches nothing, as it should.
        let _ = self.wake.try_send(());
    }
}

impl Mailbox {
    /// This mailbox as `opai`'s progress callback.
    pub fn callback(&self) -> OnInference {
        let mailbox = self.clone();
        Arc::new(move |report: &InferenceProgress| mailbox.post(report))
    }
}

/// How often a drain hands the latest report on: once a frame at 60 Hz, which is as often as anything drawn from it
/// can change.
pub const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

/// Hands the reports arriving in `inbox` to `apply` on `this`, the latest one at most once a [`FRAME`], until every
/// [`Mailbox`] is gone or `this` is.
pub fn drain<E: 'static, T: 'static>(
    inbox: Inbox<T>,
    cx: &mut gpui_kit::Context<E>,
    mut apply: impl FnMut(&mut E, T, &mut gpui_kit::Context<E>) + 'static,
) -> gpui_kit::Task<()> {
    cx.spawn(async move |this, cx| {
        while inbox.wait().await {
            let Some(report) = inbox.take() else { continue };
            if this.update(cx, |this, cx| apply(this, report, cx)).is_err() {
                return;
            }
            cx.background_executor().timer(FRAME).await;
        }
    })
}

impl<T> Inbox<T> {
    /// Waits for a ring. `false` once every [`Mailbox`] is gone and nothing is pending: the run is over.
    pub async fn wait(&self) -> bool {
        self.wake.recv().await.is_ok()
    }

    /// The latest report not yet taken, if any.
    pub fn take(&self) -> Option<T> {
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
    /// - Otherwise the enhancement's short name. A detection reads as Face Recovery, the enhancement that needed it:
    ///   it is offered by no menu, and its download is the first thing a user sees of a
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
            Label::Named(family) => match presented(family) {
                Some(enhancement) => t!(enhancement.short_name).to_string(),
                None => t!("preview.progress.enhancing").to_string(),
            },
            Label::Enhancing => t!("preview.progress.enhancing").to_string(),
        }
    }
}

/// A fraction as a whole percentage, rounded as the info line rounds it, through [`super::entry::percent`].
fn percent(fraction: f64) -> u32 {
    super::entry::percent(fraction.clamp(0.0, 1.0)) as u32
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
    fn an_export_s_writing_posted_after_its_last_enhancing_is_the_latest() {
        use crate::images::backend::ExportProgress;

        let (mailbox, inbox) = super::mailbox_of::<ExportProgress>();
        mailbox.post(&ExportProgress::Enhancing(0.4));
        mailbox.post(&ExportProgress::Writing);

        assert!(inbox.try_wait());
        assert_eq!(inbox.take(), Some(ExportProgress::Writing));
        assert!(inbox.take().is_none());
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
    fn an_object_removal_report_reads_its_short_name() {
        let mut mask = opai::Mask::new(8, 8);
        mask.coverage_mut().put_pixel(2, 2, image::Luma([255]));
        let subject = Subject::from(opai::ObjectRemoval::dubai(opai::FloatPrecision::Fp32, &mask));
        let report = InferenceProgress {
            subject: Arc::new(subject),
            stage: Stage::Running,
            operation_fraction: 0.5,
            chain_fraction: 0.2,
        };

        let indicator = Indicator::of(&report);

        assert_eq!(indicator, Indicator { label: Label::Named(Family::ObjectRemoval), fraction: 0.2 });
        assert_eq!(indicator.text(), "Object Removal");
    }

    #[test]
    fn nothing_reported_yet_is_enhancing_at_zero() {
        assert_eq!(Indicator::WAITING.fraction, 0.0);
        assert_eq!(Indicator::WAITING.text(), "Enhancing");
    }
}
