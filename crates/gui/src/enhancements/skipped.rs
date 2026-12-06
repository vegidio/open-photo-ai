//! When an enhancement counts as **skipped**, and what the sidebar and the export queue say about one (screens 06b and
//! 16f).
//!
//! `opai` reports, for each step of a run, how many tiles its guard kept out of how many it ran, and deliberately makes
//! no judgement. The judgement is made here, once, so the sidebar and the export queue cannot disagree: a step that kept
//! every one of the tiles it ran changed nothing, so the enhancement was not applied. A step that reports no counts was
//! not checked, and one that kept fewer than all of them was applied where it could be: neither is skipped.

use std::path::Path;

use opai::{Operation, TileCount};
use rust_i18n::t;

use super::Enhancement;
use super::run::Held;
use crate::images::crop::Crop;
use crate::settings::enhancements::ENHANCEMENTS;

/// Whether a step that reported `tiles` counts as skipped: it ran at least one tile and kept every one of them.
pub fn skipped(tiles: Option<TileCount>) -> bool {
    tiles.is_some_and(|TileCount { run, kept }| run > 0 && kept == run)
}

/// The first step of `tiles`, in apply order, that counts as skipped.
pub fn first_skipped(tiles: &[Option<TileCount>]) -> Option<usize> {
    tiles.iter().position(|tiles| skipped(*tiles))
}

/// Whether the row at `index` of `list`, the list of the image at `path` with the mask whose removal is `removal` and
/// framed at `crop`, is marked skipped by the result `held`.
///
/// A mark follows the result it came from: it is shown only while that row and every row before it are the ones the
/// result was made with, at the removal and the framing it was made at. A change after the row leaves the mark, since
/// that step is not what a later step changes; a change to the row or before it clears it until a result for the new
/// list lands. The removal runs before every row, so a mask change clears every mark. The removal itself reports no
/// tile counts and is never marked.
pub fn marked(
    held: &Held,
    path: &Path,
    removal: Option<&Operation>,
    crop: Option<Crop>,
    list: &[Enhancement],
    index: usize,
) -> bool {
    held.path == path
        && held.removal.as_ref() == removal
        && held.crop == crop
        && index < list.len()
        && held.operations.get(..=index) == Some(&list[..=index])
        && skipped(held.tiles.get(index).copied().flatten())
}

/// The family's display name, as the sidebar names its row.
fn family_name(enhancement: &Enhancement) -> String {
    ENHANCEMENTS
        .iter()
        .find(|entry| entry.family == enhancement.family)
        .map_or_else(|| format!("{:?}", enhancement.family), |entry| t!(entry.name).to_string())
}

/// A skipped row's info line: "*{model}* skipped".
pub fn line(enhancement: &Enhancement) -> String {
    t!("enhancements.skipped.line", model = enhancement.model_name()).to_string()
}

/// What is said about a skipped enhancement: that its model cannot process this image and was skipped, and that
/// another model of its family may work. The sidebar's tooltip and the export queue's Warning tooltip both say it.
pub fn message(enhancement: &Enhancement) -> String {
    let (model, family) = (enhancement.model_name(), family_name(enhancement));
    t!("enhancements.skipped.tip", model = model, family = family).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(run: u32, kept: u32) -> Option<TileCount> {
        Some(TileCount { run, kept })
    }

    #[test]
    fn only_a_step_that_kept_every_tile_it_ran_is_skipped() {
        assert!(skipped(count(40, 40)));
        assert!(!skipped(count(40, 39)), "a partial keep was skipped");
        assert!(!skipped(count(40, 0)));
        assert!(!skipped(count(0, 0)), "a step that ran nothing was skipped");
        assert!(!skipped(None), "a step that was not checked was skipped");
    }

    #[test]
    fn the_first_skipped_step_is_the_first_in_apply_order() {
        assert_eq!(first_skipped(&[None, count(4, 4), count(2, 2)]), Some(1));
        assert_eq!(first_skipped(&[None, count(4, 3)]), None);
        assert_eq!(first_skipped(&[]), None);
    }
}
