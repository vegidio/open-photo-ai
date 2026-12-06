//! What each open image is set to have done to it.
//!
//! - [`entry`]: one enhancement, what it starts with, the operation it builds and the line its row reports.
//! - [`skipped`]: when an enhancement counts as skipped, and what is said about it.
//! - this module: one list per open image, kept beside [`Files`] rather than on its records, so editing a list redraws
//!   only what draws lists. A list emptied by the user is kept, empty, so an image that has had a list stays told apart
//!   from one that never had one ([`Enhancements::has_list`]), which is what Autopilot analyses. A path that closes is
//!   forgotten ([`Enhancements::prune`]), so a reopened image starts with no list. Nothing is persisted.

pub mod entry;
pub mod intensity;
pub mod menu;
pub mod model_tray;
pub mod options;
pub mod progress;
pub mod row;
pub mod run;
pub mod scale;
pub mod skipped;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, Global, Subscription};
use opai::{BuildError, Family, catalogue};

pub use entry::{Enhancement, new_enhancement};

use crate::images::{Files, files};

/// Where `family` runs in a chain: its place in the catalogue's published apply order. A family the catalogue gives
/// no place sorts last, so an unknown one never changes what the operations before it see.
fn apply_rank(family: Family) -> usize {
    catalogue()
        .iter()
        .find(|entry| entry.family == family)
        .and_then(|entry| entry.order)
        .unwrap_or(usize::MAX)
}

/// How much `list` enlarges its photograph: its upscale's factor, or 1 for a list with none.
///
/// The first upscale's, since a list holds one entry per family. A factor that is not a positive finite number reads as
/// 1, so a fault draws the photograph's own size rather than "0 x 0".
pub fn upscale_factor(list: &[Enhancement]) -> f64 {
    list.iter()
        .find_map(|enhancement| match enhancement.amount {
            entry::Amount::Scale(scale) => Some(scale.get()),
            _ => None,
        })
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .unwrap_or(1.0)
}

/// The enhancement list of every open image, keyed by path.
///
/// Keyed by path, as [`Views`](crate::images::views::Views) is: [`Files`] admits each path once, and a record whose
/// identity could not be computed still has one. **One entry per family** within a list, kept in the order the chain
/// runs in whatever order they were added in, so the list reads as it will run.
///
/// Every writer is GPUI-free and answers whether anything changed, for the caller to notify.
#[derive(Default)]
pub struct Enhancements {
    lists: HashMap<PathBuf, Vec<Enhancement>>,
    _files: Option<Subscription>,
}

impl Enhancements {
    /// Whether the image at `path` has had a list since it was opened: one added to, by hand or by an analysis, even if
    /// it was emptied since or the analysis answered that it needs nothing. What tells Autopilot it was looked at.
    pub fn has_list(&self, path: &Path) -> bool {
        self.lists.contains_key(path)
    }

    /// The list of the image at `path`, in apply order: empty for one with nothing added, or not open.
    pub fn get(&self, path: &Path) -> &[Enhancement] {
        self.lists.get(path).map_or(&[], Vec::as_slice)
    }

    /// Whether the image at `path` already carries an enhancement of `family`.
    pub fn contains(&self, path: &Path, family: Family) -> bool {
        self.find(path, family).is_some()
    }

    /// The entry of `family` on the list of the image at `path`, if it carries one.
    pub fn find(&self, path: &Path, family: Family) -> Option<Enhancement> {
        self.get(path).iter().find(|enhancement| enhancement.family == family).copied()
    }

    /// Adds `enhancement` to the list of the image at `path`, in apply order. Answers whether it was added: a family
    /// the list already carries is not added twice.
    ///
    /// # Errors
    ///
    /// The catalogue's refusal to build its operation, such as a stale choice of a model it no longer publishes. Such
    /// an entry is not added, so the list holds only what can run.
    pub fn add(&mut self, path: &Path, enhancement: Enhancement) -> Result<bool, BuildError> {
        enhancement.operation()?;
        if self.contains(path, enhancement.family) {
            return Ok(false);
        }
        insert(self.lists.entry(path.to_path_buf()).or_default(), enhancement);
        Ok(true)
    }

    /// Adds `entries` to the list of the image at `path`, each in apply order: what an Autopilot analysis suggested.
    /// A family the list already carries, added by hand during the analysis, is kept as it is and its suggestion
    /// dropped. Creates the list even for no `entries`, so a photograph that needs nothing has had one. Answers whether
    /// anything changed, so the whole batch is one notification.
    ///
    /// An entry whose operation the catalogue refuses is skipped and logged, as [`Self::add`] refuses it.
    pub fn add_all(&mut self, path: &Path, entries: impl IntoIterator<Item = Enhancement>) -> bool {
        let mut changed = !self.has_list(path);
        let list = self.lists.entry(path.to_path_buf()).or_default();
        for enhancement in entries {
            if let Err(error) = enhancement.operation() {
                tracing::warn!(family = ?enhancement.family, %error, "a suggested enhancement could not be added");
                continue;
            }
            if list.iter().any(|existing| existing.family == enhancement.family) {
                continue;
            }
            insert(list, enhancement);
            changed = true;
        }
        changed
    }

    /// Puts `enhancement` in place of the entry of its family in the list of the image at `path`: a model or an amount
    /// changed from its options. The family is unchanged, so the entry keeps its place in the apply order. Answers
    /// whether anything changed: an identical value, or a family the list does not carry, changes nothing, so nobody
    /// is told and no run is asked for.
    ///
    /// # Errors
    ///
    /// The catalogue's refusal to build its operation. Such an edit is not written, so the list holds only what can
    /// run.
    pub fn replace(&mut self, path: &Path, enhancement: Enhancement) -> Result<bool, BuildError> {
        enhancement.operation()?;
        let Some(entry) = self
            .lists
            .get_mut(path)
            .and_then(|list| list.iter_mut().find(|existing| existing.family == enhancement.family))
        else {
            return Ok(false);
        };
        if *entry == enhancement {
            return Ok(false);
        }
        *entry = enhancement;
        Ok(true)
    }

    /// Removes the enhancement of `family` from the list of the image at `path`, leaving the rest in order. Answers
    /// whether anything was removed. A list emptied this way is kept, empty, until its image closes: see
    /// [`Self::has_list`].
    pub fn remove(&mut self, path: &Path, family: Family) -> bool {
        let Some(list) = self.lists.get_mut(path) else { return false };
        let before = list.len();
        list.retain(|enhancement| enhancement.family != family);
        list.len() != before
    }

    /// Forgets the list of every image that is no longer open. Answers whether anything was forgotten. Every remover
    /// of [`Files`] reaches this through one rule, so a closed image's list cannot outlive it by any route.
    pub fn prune(&mut self, files: &Files) -> bool {
        let before = self.lists.len();
        let open = files.open_paths();
        self.lists.retain(|path, _| open.contains(path.as_path()));
        self.lists.len() != before
    }
}

/// Inserts `enhancement` into `list` at its family's place in the apply order.
fn insert(list: &mut Vec<Enhancement>, enhancement: Enhancement) {
    let at = list.partition_point(|existing| apply_rank(existing.family) <= apply_rank(enhancement.family));
    list.insert(at, enhancement);
}

/// The window's [`Enhancements`], as a global handle.
struct OpenEnhancements(Entity<Enhancements>);

impl Global for OpenEnhancements {}

/// Creates the window's [`Enhancements`], empty, forgetting a list as soon as [`Files`] closes its image. Needs
/// [`files::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let enhancements = cx.new(|cx| Enhancements {
        _files: Some(cx.observe(&files, |enhancements: &mut Enhancements, files, cx| {
            if enhancements.prune(files.read(cx)) {
                cx.notify();
            }
        })),
        ..Enhancements::default()
    });
    cx.set_global(OpenEnhancements(enhancements));
}

/// The window's [`Enhancements`]. Panics if [`init`] has not run.
pub fn enhancements(cx: &App) -> Entity<Enhancements> {
    cx.global::<OpenEnhancements>().0.clone()
}

/// Writes `enhancement` in place of its family's entry in the list of the image at `path`, telling observers only if
/// it changed. A refused build writes nothing and is logged: the option controls offer only what the catalogue
/// publishes, so it is reachable only through catalogue drift.
pub fn replace(path: &Path, enhancement: Enhancement, cx: &mut App) {
    update(cx, |list| match list.replace(path, enhancement) {
        Ok(changed) => changed,
        Err(error) => {
            tracing::warn!(family = ?enhancement.family, %error, "the enhancement could not be changed");
            false
        }
    });
}

/// Runs `write` on the window's [`Enhancements`], and tells its observers when it answers that something changed.
pub fn update(cx: &mut App, write: impl FnOnce(&mut Enhancements) -> bool) {
    enhancements(cx).update(cx, |enhancements, cx| {
        if write(enhancements) {
            cx.notify();
        }
    });
}

/// A typed amount's text box: `input` with `unit` after the number, `height` tall and `padding` in from either side,
/// drawn as a bordered mono field. The caller sizes its width.
fn amount_input(
    input: gpui_kit::component::input::Input,
    unit: String,
    height: gpui_kit::Pixels,
    padding: gpui_kit::Pixels,
    cx: &App,
) -> gpui_kit::component::input::Input {
    use gpui_kit::component::ActiveTheme;
    use gpui_kit::{ParentElement, Styled, div};

    let theme = cx.theme();
    let unit = div()
        .flex_none()
        .text_size(crate::theme::TEXT_13)
        .font_family(theme.font_family.clone())
        .text_color(theme.muted_foreground)
        .child(unit);
    // `Styled::h` by name: Kit's own `h` sets only a multi-line input's height.
    Styled::h(input.suffix(unit), height)
        .min_w_0()
        .px(padding)
        .py_0()
        .rounded(crate::theme::RADIUS_MD)
        .border_1()
        .border_color(theme.input)
        .bg(theme.background)
        .text_size(crate::theme::TEXT_13)
        .font_family(theme.mono_font_family.clone())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;
    use opai::{Family, catalogue};

    use super::{Enhancement, Enhancements, enhancements, new_enhancement};
    use crate::images::files::tests::record;
    use crate::images::{Files, files};
    use crate::settings::Settings;
    use crate::settings::enhancements::{ENHANCEMENTS, ModelChoice};

    fn added(family: Family) -> Enhancement {
        new_enhancement(family, &record("/a.jpg", 1600, 1200), &Settings::default()).unwrap()
    }

    fn families(enhancements: &Enhancements, path: &str) -> Vec<Family> {
        enhancements.get(Path::new(path)).iter().map(|enhancement| enhancement.family).collect()
    }

    fn add(enhancements: &mut Enhancements, path: &str, family: Family) -> bool {
        enhancements.add(Path::new(path), added(family)).unwrap()
    }

    #[test]
    fn the_upscale_factor_is_the_lists_upscale_or_one() {
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Denoise);
        assert_eq!(super::upscale_factor(list.get(Path::new("/a.jpg"))), 1.0, "a list with no upscale enlarged");

        add(&mut list, "/a.jpg", Family::Upscale);
        // 1600 x 1200 starts its upscale at 2x.
        assert_eq!(super::upscale_factor(list.get(Path::new("/a.jpg"))), 2.0);
        assert_eq!(super::upscale_factor(&[]), 1.0);
    }

    #[test]
    fn two_images_keep_separate_lists() {
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Upscale);
        add(&mut list, "/b.jpg", Family::Denoise);

        assert_eq!(families(&list, "/a.jpg"), [Family::Upscale]);
        assert_eq!(families(&list, "/b.jpg"), [Family::Denoise]);
        assert!(list.get(Path::new("/c.jpg")).is_empty());
    }

    #[test]
    fn added_between_the_enhancements_already_there() {
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Denoise);
        add(&mut list, "/a.jpg", Family::Upscale);
        add(&mut list, "/a.jpg", Family::LightAdjustment);

        assert_eq!(families(&list, "/a.jpg"), [Family::Denoise, Family::LightAdjustment, Family::Upscale]);
    }

    #[test]
    fn colour_balance_denoise_sharpen_colorization_are_kept_in_pipeline_order() {
        let mut list = Enhancements::default();
        for family in [Family::ColorBalance, Family::Denoise, Family::Sharpen, Family::Colorization] {
            assert!(add(&mut list, "/a.jpg", family));
        }

        assert_eq!(
            families(&list, "/a.jpg"),
            [Family::Denoise, Family::Colorization, Family::ColorBalance, Family::Sharpen]
        );
    }

    #[test]
    fn a_family_is_added_once() {
        let mut list = Enhancements::default();
        assert!(add(&mut list, "/a.jpg", Family::Sharpen));
        assert!(!add(&mut list, "/a.jpg", Family::Sharpen));
        assert_eq!(families(&list, "/a.jpg"), [Family::Sharpen]);
    }

    #[test]
    fn an_entry_whose_operation_is_refused_is_not_added() {
        let mut list = Enhancements::default();
        let stale = Enhancement {
            model: ModelChoice { codename: "abacus", ..added(Family::Sharpen).model },
            ..added(Family::Sharpen)
        };

        assert!(list.add(Path::new("/a.jpg"), stale).is_err());
        assert!(list.get(Path::new("/a.jpg")).is_empty());
    }

    #[test]
    fn replacing_an_entry_edits_it_in_place() {
        let mut list = Enhancements::default();
        for family in [Family::Denoise, Family::Sharpen, Family::Upscale] {
            add(&mut list, "/a.jpg", family);
        }
        let path = Path::new("/a.jpg");
        let edited = list.get(path)[2].with_scale(4.0);

        assert!(list.replace(path, edited).unwrap());
        assert_eq!(families(&list, "/a.jpg"), [Family::Denoise, Family::Sharpen, Family::Upscale]);
        assert_eq!(list.get(path)[2], edited);

        assert!(!list.replace(path, edited).unwrap(), "an identical value changed something");
        assert!(
            !list.replace(path, added(Family::Colorization)).unwrap(),
            "a family not in the list was written"
        );
        assert!(!list.replace(Path::new("/b.jpg"), edited).unwrap(), "another image's list was written");
        assert_eq!(families(&list, "/a.jpg"), [Family::Denoise, Family::Sharpen, Family::Upscale]);
    }

    #[test]
    fn a_refused_replacement_writes_nothing() {
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Sharpen);
        let before = list.get(Path::new("/a.jpg")).to_vec();
        let stale = Enhancement {
            model: ModelChoice { codename: "abacus", ..added(Family::Sharpen).model },
            ..added(Family::Sharpen)
        };

        assert!(list.replace(Path::new("/a.jpg"), stale).is_err());
        assert_eq!(list.get(Path::new("/a.jpg")), before.as_slice());
    }

    #[test]
    fn removing_one_of_several_leaves_the_rest_in_order() {
        let mut list = Enhancements::default();
        for family in [Family::Upscale, Family::Denoise, Family::Sharpen] {
            add(&mut list, "/a.jpg", family);
        }

        assert!(list.remove(Path::new("/a.jpg"), Family::Sharpen));
        assert_eq!(families(&list, "/a.jpg"), [Family::Denoise, Family::Upscale]);
        assert!(!list.remove(Path::new("/a.jpg"), Family::Sharpen), "a family not there was removed");
        assert!(!list.remove(Path::new("/b.jpg"), Family::Denoise));
    }

    #[test]
    fn removing_the_last_entry_keeps_an_empty_list() {
        let mut list = Enhancements::default();
        assert!(!list.has_list(Path::new("/a.jpg")), "an image never added to has a list");
        add(&mut list, "/a.jpg", Family::Sharpen);

        assert!(list.remove(Path::new("/a.jpg"), Family::Sharpen));

        assert!(list.has_list(Path::new("/a.jpg")), "an emptied list was forgotten");
        assert!(list.get(Path::new("/a.jpg")).is_empty());
    }

    #[test]
    fn closing_an_image_forgets_its_emptied_list() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Sharpen);
        list.remove(Path::new("/a.jpg"), Family::Sharpen);

        files.close(Path::new("/a.jpg"));
        assert!(list.prune(&files));

        assert!(!list.has_list(Path::new("/a.jpg")), "a closed image kept its emptied list");
    }

    #[test]
    fn adding_nothing_makes_a_list_once() {
        let mut list = Enhancements::default();

        assert!(list.add_all(Path::new("/a.jpg"), []), "the first empty batch changed nothing");
        assert!(list.has_list(Path::new("/a.jpg")));
        assert!(list.get(Path::new("/a.jpg")).is_empty());
        assert!(!list.add_all(Path::new("/a.jpg"), []), "a second empty batch changed something");
    }

    #[test]
    fn adding_a_batch_keeps_a_hand_added_family_and_adds_the_rest_in_apply_order() {
        let mut list = Enhancements::default();
        let by_hand = added(Family::Upscale).with_scale(2.0);
        list.add(Path::new("/a.jpg"), by_hand).unwrap();

        let suggested = [Family::Colorization, Family::Upscale, Family::Denoise]
            .map(|family| if family == Family::Upscale { added(family).with_scale(4.0) } else { added(family) });
        assert!(list.add_all(Path::new("/a.jpg"), suggested));

        assert_eq!(families(&list, "/a.jpg"), [Family::Denoise, Family::Colorization, Family::Upscale]);
        assert_eq!(list.find(Path::new("/a.jpg"), Family::Upscale), Some(by_hand), "the hand-added upscale changed");
        assert!(!list.add_all(Path::new("/a.jpg"), suggested), "a batch already there changed something");
    }

    #[test]
    fn the_menu_order_agrees_with_the_catalogues_apply_order() {
        let mut ordered: Vec<_> = catalogue().iter().filter_map(|entry| Some((entry.order?, entry.family))).collect();
        ordered.sort_unstable_by_key(|(order, _)| *order);
        let apply: Vec<Family> = ordered.into_iter().map(|(_, family)| family).collect();

        // Object removal is first in the catalogue's order and is offered by the menu through its own entry, ahead of
        // every enhancement, rather than as one of them.
        assert_eq!(apply[0], Family::ObjectRemoval);
        assert_eq!(ENHANCEMENTS.map(|enhancement| enhancement.family).to_vec(), apply[1..]);
        assert!(!apply.contains(&Family::Detection), "detection has a place in the apply order");
    }

    #[test]
    fn closing_one_image_leaves_the_others_list() {
        let mut files = Files::default();
        files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
        let mut list = Enhancements::default();
        add(&mut list, "/a.jpg", Family::Upscale);
        add(&mut list, "/b.jpg", Family::Denoise);

        assert!(!list.prune(&files), "nothing was closed");
        files.close(Path::new("/a.jpg"));
        assert!(list.prune(&files));

        assert!(list.get(Path::new("/a.jpg")).is_empty());
        assert_eq!(families(&list, "/b.jpg"), [Family::Denoise]);
    }

    #[gpui::test]
    fn closing_and_reopening_the_same_path_gives_an_empty_list(cx: &mut TestAppContext) {
        cx.update(|cx| {
            files::init(cx);
            super::init(cx);
        });
        let admit = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                files::files(cx).update(cx, |files, cx| {
                    files.admit(vec![record("/a.jpg", 4, 3), record("/b.jpg", 4, 3)]);
                    cx.notify();
                })
            })
        };
        let read = |cx: &mut TestAppContext, path: &str| cx.update(|cx| families(enhancements(cx).read(cx), path));

        let closers: [fn(&mut Files); 2] = [|files| files.close(Path::new("/a.jpg")), Files::close_all];
        for close in closers {
            admit(cx);
            cx.update(|cx| super::update(cx, |list| add(list, "/a.jpg", Family::Sharpen)));
            assert_eq!(read(cx, "/a.jpg"), [Family::Sharpen]);

            cx.update(|cx| {
                files::files(cx).update(cx, |files, cx| {
                    close(files);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            admit(cx);

            assert!(read(cx, "/a.jpg").is_empty(), "a reopened image kept its closed list");
        }
    }
}
