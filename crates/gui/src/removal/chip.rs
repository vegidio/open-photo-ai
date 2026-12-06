//! The chip at the bottom left of the Object Removal canvas while automatic selection is prepared (screen 20b):
//! "Downloading N%" while Los Angeles is installed, then "Preparing" while its sessions open and the photograph is
//! encoded.
//!
//! **The same chip as the preview's.** It is [`crate::ui::progress_chip`], the one an enhancement's progress is drawn
//! in, so the two look alike; only where it stands differs. Its track is the app's [`Progress`](crate::ui::Progress),
//! on Kit's base `Progress`, because Kit's styled progress bar has a fixed height.

use gpui_kit::*;
use opai::{InferenceProgress, Stage};
use rust_i18n::t;

/// How far the chip stands in from the canvas area's bottom left corner.
const CHIP_INSET: Pixels = px(16.0);

/// What the chip draws while automatic selection is prepared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preparation {
    /// The install's own whole percentage while a graph is downloaded; `None` while sessions open and the photograph
    /// is encoded.
    pub downloading: Option<u32>,
    /// How far the whole preparation has got, in `0..=1`.
    pub fraction: f64,
}

impl Preparation {
    /// Asked for, nothing reported yet.
    pub const WAITING: Self = Self { downloading: None, fraction: 0.0 };

    /// What `report` draws: the install's own percentage while it downloads, since the install occupies only the head
    /// of the bar and would otherwise read as a stall; the fill is the preparation's fraction, which `opai` keeps moving
    /// forward.
    pub fn of(report: &InferenceProgress) -> Self {
        let downloading = match &report.stage {
            Stage::Installing(install) => Some((install.fraction.clamp(0.0, 1.0) * 100.0).round() as u32),
            _ => None,
        };
        Self { downloading, fraction: report.chain_fraction.clamp(0.0, 1.0) }
    }

    /// The label in the window's language.
    pub fn text(&self) -> String {
        match self.downloading {
            Some(percent) => t!("preview.progress.downloading", percent = percent).to_string(),
            None => t!("removal.preparing").to_string(),
        }
    }
}

/// The chip ([`crate::ui::progress_chip`], the preview's own) at 16px from the canvas area's bottom left, filled to
/// the preparation's fraction.
pub fn preparation_chip(preparation: Preparation) -> impl IntoElement {
    let text = preparation.text();

    crate::ui::progress_chip("removal-chip", preparation.fraction, text.clone())
        .debug_selector(move || format!("removal-chip:{text}"))
        .absolute()
        .left(CHIP_INSET)
        .bottom(CHIP_INSET)
}

#[cfg(test)]
mod tests {
    use opai::{Family, Stage};

    use super::Preparation;
    use crate::enhancements::progress::tests::{installing, report};

    #[test]
    fn an_install_reads_downloading_with_its_own_percentage_and_anything_else_preparing() {
        let downloading = Preparation::of(&report(Family::Detection, installing(0.4), 0.05));
        assert_eq!(downloading, Preparation { downloading: Some(40), fraction: 0.05 });
        assert_eq!(downloading.text(), "Downloading 40%");

        let preparing = Preparation::of(&report(Family::Detection, Stage::Running, 0.6));
        assert_eq!(preparing, Preparation { downloading: None, fraction: 0.6 });
        assert_eq!(preparing.text(), "Preparing");
        assert_eq!(Preparation::WAITING.text(), "Preparing");
    }
}
