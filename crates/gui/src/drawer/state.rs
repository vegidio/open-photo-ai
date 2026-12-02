//! Whether the drawer's body is unfolded: `gui_tauri`'s `stores/drawer.ts` and the count effect in `Drawer.tsx`.
//!
//! An entity behind a global handle rather than the drawer's own field, because it is read outside the drawer's
//! subtree: the canvas's pane labels and drop region stand clear of the unfolded body, and so do the notices, which are
//! not under the drawer at all. Not persisted: the window starts folded, because it starts with nothing open.

use gpui_kit::{App, AppContext, Context, Entity, Global, Subscription};

use crate::images::{files, opening};

/// Whether the drawer is unfolded, and the count of open images its rules key on.
pub struct DrawerState {
    open: bool,
    /// How many images were open when [`Files`](crate::images::Files) last changed.
    count: usize,
    _files: Subscription,
}

impl DrawerState {
    /// Whether the drawer's body, the strip of open images, is showing.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Unfolds or folds the drawer. Notices move with it, including one already on screen.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        opening::place_notices(open, cx);
        cx.notify();
    }

    /// Folds an unfolded drawer, or unfolds a folded one.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.set_open(!self.open, cx);
    }
}

/// Whether the drawer is unfolded after the count of open images went from `previous` to `now`, given it was `open`.
///
/// Keyed on the count, not on the batch, as `gui_tauri` keys it: a batch that is all already open leaves the count
/// alone, so a drawer the user folded stays folded, while any batch that adds a file unfolds it again. Reaching zero
/// folds it, by whichever route images were closed.
pub fn follow_count(previous: usize, now: usize, open: bool) -> bool {
    if now == 0 {
        false
    } else if now != previous && now > 1 {
        true
    } else {
        open
    }
}

/// The window's [`DrawerState`], as a global handle.
struct Drawer(Entity<DrawerState>);

impl Global for Drawer {}

/// Creates the window's [`DrawerState`], folded, following the window's [`Files`](crate::images::Files). Call after
/// [`files::init`].
pub fn init(cx: &mut App) {
    let files = files::files(cx);
    let state = cx.new(|cx| {
        let subscription = cx.observe(&files, |this: &mut DrawerState, files, cx| {
            let now = files.read(cx).records().len();
            let open = follow_count(this.count, now, this.open);
            this.count = now;
            this.set_open(open, cx);
        });
        DrawerState { open: false, count: files.read(cx).records().len(), _files: subscription }
    });
    cx.set_global(Drawer(state));
}

/// The window's [`DrawerState`]. Panics if [`init`] has not run.
pub fn drawer_state(cx: &App) -> Entity<DrawerState> {
    cx.global::<Drawer>().0.clone()
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::TestAppContext;

    use super::{drawer_state, follow_count};
    use crate::images::{files, test_record};

    #[test]
    fn a_second_image_unfolds_the_drawer() {
        assert!(follow_count(1, 2, false));
        assert!(follow_count(0, 7, false), "a first batch of several unfolds it");
    }

    #[test]
    fn one_image_into_an_empty_window_leaves_it_folded() {
        assert!(!follow_count(0, 1, false));
    }

    #[test]
    fn a_further_batch_after_a_fold_unfolds_it_again() {
        assert!(follow_count(3, 4, false));
    }

    #[test]
    fn an_all_duplicate_batch_leaves_a_fold_alone() {
        assert!(!follow_count(3, 3, false));
        assert!(follow_count(3, 3, true), "nor does it fold an unfolded drawer");
    }

    #[test]
    fn reaching_zero_folds_it() {
        assert!(!follow_count(3, 0, true));
        assert!(!follow_count(0, 0, false));
    }

    #[gpui::test]
    fn the_state_follows_the_count_of_open_images(cx: &mut TestAppContext) {
        let open = |cx: &mut TestAppContext| cx.update(|cx| drawer_state(cx).read(cx).is_open());
        let admit = |records, cx: &mut TestAppContext| {
            cx.update(|cx| {
                files::files(cx).update(cx, |files, cx| {
                    files.admit(records);
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        cx.update(|cx| {
            crate::ui::test_init(cx);
            crate::images::test_init(cx);
        });
        assert!(!open(cx), "the window starts folded");

        admit(vec![test_record("/a.jpg", 4, 3)], cx);
        assert!(!open(cx));
        admit(vec![test_record("/b.jpg", 4, 3)], cx);
        assert!(open(cx));

        cx.update(|cx| drawer_state(cx).update(cx, |state, cx| state.toggle(cx)));
        admit(vec![test_record("/a.jpg", 4, 3), test_record("/b.jpg", 4, 3)], cx);
        assert!(!open(cx), "a batch that added nothing unfolded a folded drawer");
        admit(vec![test_record("/c.jpg", 4, 3)], cx);
        assert!(open(cx));
    }
}
