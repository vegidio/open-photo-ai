//! The drawer's body: the strip of open images.
//!
//! One square thumbnail per open file, in the order opened, scrolling sideways. Windowed with Kit's `h_virtual_list`:
//! only the thumbnails at or near the visible part are laid out, and only those ask for pixels, so several hundred open
//! files cost what the dozen in view cost.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{Button as BaseButton, CheckboxState, Scrollbar, VirtualListScrollHandle, h_virtual_list};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::{DRAWER_HEIGHT, Drawer};
use crate::file_menu::{self, MenuAnchor, file_menu_at};
use crate::images::backend::{self, Keep};
use crate::images::{Files, ImageRecord, Rendition, file_name_lossy};
use crate::theme::{ActiveAppTheme, RADIUS_LG};
use crate::ui::Checkbox;

/// The longest edge a thumbnail asks for. It covers a 104px square's cover-crop at 2x for every common aspect ratio.
pub const THUMBNAIL_BOUND: u32 = 384;

/// The strip's horizontal padding.
const PADDING_X: Pixels = px(16.0);

/// The strip's vertical padding.
const PADDING_Y: Pixels = px(12.0);

/// The gap between thumbnails.
const GAP: Pixels = px(16.0);

/// The design's outline around the current thumbnail.
const OUTLINE: Pixels = px(3.0);

/// The name bar's height.
const NAME_BAR: Pixels = px(22.0);

/// The overlaid checkbox's size.
const CHECKBOX: Pixels = px(18.0);

/// How many thumbnails either side of the laid-out ones keep their pixels. Further out they are let go, so the strip
/// holds what is near the view rather than everything ever scrolled past; scrolling back is served from the
/// byte-bounded rendition cache, which is also what lets an evicted rendition leave the atlas.
const KEPT_AROUND: usize = 8;

/// A thumbnail's pixels: asked for, drawn, or not to be had.
enum Thumb {
    Pending(Task<()>),
    Ready(Arc<RenderImage>),
    Failed,
}

/// What the strip remembers between frames.
pub struct Strip {
    scroll: VirtualListScrollHandle,
    /// A thumbnail's side: the height inside the strip's padding, as last laid out. A scrollbar that takes space would
    /// shrink it; Kit's overlays on every platform, so it is 104px.
    side: Pixels,
    /// The side the strip's measuring element last reported, shared with it so a frame that lays the strip out the
    /// same as the last schedules no update.
    measured_side: Rc<Cell<Pixels>>,
    /// One size per open file, rebuilt when the count or the side changes.
    sizes: Rc<Vec<Size<Pixels>>>,
    /// Keyed by identity: a thumbnail's photograph is fixed by its bytes, so two files with the same bytes share one.
    thumbnails: HashMap<String, Thumb>,
    /// The items the list last laid out. The list also lays out its first item each frame to measure it, so this is
    /// read once the frame is done, when the visible range was the last one written.
    laid_out: Range<usize>,
    requesting: bool,
    /// The range the thumbnails were last asked for, or `None` once the open files changed since: asking again for the
    /// same range over the same files would change nothing.
    requested: Option<Range<usize>>,
    /// Each thumbnail's button, by path, so the choice of thumbnail keeps its focus however the strip is re-laid out.
    focus: HashMap<PathBuf, FocusHandle>,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            scroll: VirtualListScrollHandle::new(),
            side: DRAWER_HEIGHT - PADDING_Y * 2.0,
            measured_side: Rc::new(Cell::new(DRAWER_HEIGHT - PADDING_Y * 2.0)),
            sizes: Rc::default(),
            thumbnails: HashMap::new(),
            laid_out: 0..0,
            requesting: false,
            requested: None,
            focus: HashMap::new(),
        }
    }
}

impl Strip {
    /// Lets go of thumbnails and focus handles for files that are no longer open.
    pub fn prune(&mut self, files: &Files) {
        let identities: HashSet<&str> =
            files.records().iter().filter_map(|record| record.identity.as_deref()).collect();
        self.thumbnails.retain(|identity, _| identities.contains(identity.as_str()));
        let paths: HashSet<&PathBuf> = files.records().iter().map(|record| &record.path).collect();
        self.focus.retain(|path, _| paths.contains(path));
        // A file opened or closed, or its identity arrived: what the laid-out range wants may differ.
        self.requested = None;
    }

    /// The items the list laid out on the last frame.
    #[cfg(test)]
    pub fn laid_out(&self) -> Range<usize> {
        self.laid_out.clone()
    }

    /// Whether the strip holds anything, asked for or landed, for `identity`.
    #[cfg(test)]
    pub fn holds(&self, identity: &str) -> bool {
        self.thumbnails.contains_key(identity)
    }

    #[cfg(test)]
    pub fn scroll(&self) -> &VirtualListScrollHandle {
        &self.scroll
    }

    #[cfg(test)]
    pub fn focus(&self, path: &std::path::Path) -> Option<FocusHandle> {
        self.focus.get(path).cloned()
    }

    /// The sizes the list is laid out from, for `count` files.
    fn sizes(&mut self, count: usize) -> Rc<Vec<Size<Pixels>>> {
        if self.sizes.len() != count || self.sizes.first().is_some_and(|size| size.width != self.side) {
            self.sizes = Rc::new(vec![size(self.side, self.side); count]);
        }
        self.sizes.clone()
    }

    /// Records what is shown for `identity` once its render lands, unless it stopped being wanted meanwhile.
    fn land(&mut self, identity: &str, image: Option<Arc<RenderImage>>) -> bool {
        let Some(slot @ Thumb::Pending(_)) = self.thumbnails.get_mut(identity) else { return false };
        let landed = image.map_or(Thumb::Failed, Thumb::Ready);
        if let Thumb::Pending(task) = std::mem::replace(slot, landed) {
            // This task is the one running: let it finish rather than cancel it from inside itself.
            task.detach();
        }
        true
    }

    fn image(&self, record: &ImageRecord) -> Option<Arc<RenderImage>> {
        match self.thumbnails.get(record.identity.as_deref()?) {
            Some(Thumb::Ready(image)) => Some(image.clone()),
            _ => None,
        }
    }
}

/// What one laid-out thumbnail draws, taken from its record.
struct Shown {
    /// Its place in the open files.
    index: usize,
    path: PathBuf,
    /// The thumbnail's pixels, once they have landed.
    image: Option<Arc<RenderImage>>,
    current: bool,
    picked: bool,
}

impl Drawer {
    /// The strip: on `secondary`, with 16px by 12px padding and 16px gaps, 128px tall, with Kit's horizontal scrollbar
    /// over it.
    pub(super) fn strip(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.files.read(cx).records().len();
        if count == 0 {
            self.strip.laid_out = 0..0;
        }
        let sizes = self.strip.sizes(count);
        let scroll = self.strip.scroll.clone();
        let entity = cx.entity().downgrade();
        let measured_side = self.strip.measured_side.clone();

        div()
            .debug_selector(|| "drawer-strip".into())
            .relative()
            .flex_none()
            .h(DRAWER_HEIGHT)
            .bg(cx.theme().secondary)
            .child(
                h_virtual_list(cx.entity(), "drawer-strip-list", sizes, |this: &mut Self, range, window, cx| {
                    this.items(range, window, cx)
                })
                .track_scroll(&scroll)
                .size_full()
                .px(PADDING_X)
                .py(PADDING_Y)
                .gap(GAP),
            )
            // Measures the height left inside the padding, which is the thumbnails' side.
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let side = (bounds.size.height - PADDING_Y * 2.0).max(px(0.0));
                        if measured_side.replace(side) == side {
                            return;
                        }
                        cx.defer(move |cx| {
                            let _ = entity.update(cx, |this, cx| {
                                if this.strip.side != side {
                                    this.strip.side = side;
                                    cx.notify();
                                }
                            });
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            // A thumbnail's menu is placed from where its trigger was laid out, so scrolling the strip from under it
            // closes it. Heard in the capture phase: the list stops a scroll it takes, so `on_scroll` here would miss it.
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    |_, hitbox, window, _| {
                        window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                            if phase.capture() && hitbox.should_handle_scroll(window) {
                                file_menu::dismiss_drawer_menu(window, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(div().absolute().inset_0().child(Scrollbar::horizontal(&scroll)))
    }

    /// The thumbnails at `range`, which the list lays out. Pixels are asked for once the frame is done.
    fn items(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.strip.laid_out = range.clone();
        if !self.strip.requesting {
            self.strip.requesting = true;
            cx.defer_in(window, |this, _, cx| {
                this.strip.requesting = false;
                if this.strip.requested.as_ref() != Some(&this.strip.laid_out) {
                    this.request_thumbnails(cx);
                }
            });
        }

        // Only what a thumbnail draws is taken out of the records, which stay borrowed from `files` otherwise.
        let files = self.files.read(cx);
        let current = files.current().map(|record| record.path.as_path());
        let shown: Vec<Shown> = files
            .records()
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .zip(range)
            .map(|(record, index)| Shown {
                index,
                path: record.path.clone(),
                image: self.strip.image(record),
                current: current == Some(record.path.as_path()),
                picked: files.is_picked(&record.path),
            })
            .collect();

        shown.into_iter().map(|shown| self.thumbnail(shown, window, cx).into_any_element()).collect()
    }

    /// Asks for the pixels of every laid-out thumbnail that has none. Drops what is pending for any that is no longer
    /// laid out, and what has landed for any more than [`KEPT_AROUND`] away. A render already running finishes and
    /// lands in the rendition cache for next time.
    fn request_thumbnails(&mut self, cx: &mut Context<Self>) {
        let records = self.files.read(cx).records();
        let laid_out = self.strip.laid_out.clone();
        self.strip.requested = Some(laid_out.clone());
        let around = laid_out.start.saturating_sub(KEPT_AROUND)..(laid_out.end + KEPT_AROUND).min(records.len());
        let wanted: Vec<(PathBuf, String)> = records
            .get(laid_out)
            .unwrap_or_default()
            .iter()
            .filter_map(|record| Some((record.path.clone(), record.identity.clone()?)))
            .collect();
        let near: HashSet<&str> = records
            .get(around)
            .unwrap_or_default()
            .iter()
            .filter_map(|record| record.identity.as_deref())
            .collect();

        let identities: HashSet<&str> = wanted.iter().map(|(_, identity)| identity.as_str()).collect();
        self.strip.thumbnails.retain(|identity, thumb| match thumb {
            Thumb::Pending(_) => identities.contains(identity.as_str()),
            Thumb::Ready(_) | Thumb::Failed => near.contains(identity.as_str()),
        });

        for (path, identity) in wanted {
            if self.strip.thumbnails.contains_key(&identity) {
                continue;
            }
            let rendition = Rendition { identity: identity.clone(), bound: THUMBNAIL_BOUND, crop: None };
            let rendering = backend::backend(cx).render(path, rendition, Keep::Passing, cx);
            let landing = identity.clone();
            let pending = cx.spawn(async move |this, cx| {
                let image = rendering.await;
                let _ = this.update(cx, |this, cx| {
                    if this.strip.land(&landing, image) {
                        cx.notify();
                    }
                });
            });
            self.strip.thumbnails.insert(identity, Thumb::Pending(pending));
        }
    }

    /// One open image: a button covering the square and holding the photograph, the outline when it is current, the
    /// name bar with the file options control, and the checkbox that picks it. The checkbox and the bar are the button's
    /// siblings, not its children.
    fn thumbnail(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Shown { index, path, image, current, picked } = shown;
        let name = file_name_lossy(&path);
        let focus = self.strip.focus.entry(path.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let ring = crate::ui::keyboard_focused(&focus, window);
        let (choose, pick) = (self.files.clone(), self.files.clone());
        let theme = cx.theme();
        let app = cx.app_theme();
        let (bar, bar_text) = if current {
            (theme.foreground.opacity(0.85), theme.background)
        } else {
            (theme.background.opacity(0.75), theme.foreground)
        };
        let outline = if current { Some(theme.primary) } else { ring.then_some(theme.ring) };

        div()
            .id(ElementId::from(Arc::<std::path::Path>::from(path.as_path())))
            .debug_selector(move || format!("drawer-item-{index}"))
            .relative()
            .flex_none()
            .size(self.strip.side)
            .rounded(RADIUS_LG)
            .child(
                BaseButton::new("drawer-item-button")
                    .track_focus(&focus)
                    .accessibility_label(name.clone())
                    .absolute()
                    .inset_0()
                    .rounded(RADIUS_LG)
                    .overflow_hidden()
                    .bg(app.surface_thumbnail)
                    .on_click({
                        // By path, not by the index this thumbnail was drawn at: an image closed before it since would
                        // make that index another image's.
                        let path = path.clone();
                        move |_, _, cx| {
                            choose.update(cx, |files, cx| {
                                files.set_current_path(&path);
                                cx.notify();
                            });
                        }
                    })
                    // Drawn whole, never cropped: the strip answers which photographs are open.
                    .children(image.map(|image| {
                        img(ImageSource::Render(image))
                            .debug_selector(move || format!("drawer-item-{index}-image"))
                            .size_full()
                            .rounded(RADIUS_LG)
                            .object_fit(ObjectFit::Cover)
                    })),
            )
            // GPUI has no outline: a border 3px outside the square, so it costs the square no space. Its corners follow
            // the square's, out by the outline's width, as a CSS outline's do. Kit's list masks to its padded bounds,
            // and the padding is wider than the outline, so nothing clips it. The keyboard's focus uses the same shape
            // in `ring`.
            .children(outline.map(|color| {
                div()
                    .when(current, |this| this.debug_selector(|| "drawer-item-outline".into()))
                    .absolute()
                    .top(-OUTLINE)
                    .left(-OUTLINE)
                    .right(-OUTLINE)
                    .bottom(-OUTLINE)
                    .border(OUTLINE)
                    .border_color(color)
                    .rounded(RADIUS_LG + OUTLINE)
            }))
            // Takes no presses but its control's, so a press along the bottom edge still chooses the image.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(NAME_BAR)
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(6.0))
                    .rounded_b(RADIUS_LG)
                    .bg(bar)
                    .text_color(bar_text)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.0))
                            .line_height(px(16.5))
                            .truncate()
                            .child(name.clone()),
                    )
                    // Takes its own presses, so opening the menu does not choose the image.
                    .child(
                        div()
                            .debug_selector(move || format!("drawer-item-{index}-options"))
                            .flex_none()
                            .block_mouse_except_scroll()
                            .child(
                                file_menu_at("drawer-item-options", path.clone(), name.clone(), MenuAnchor::Thumbnail)
                                    .color(bar_text),
                            ),
                    ),
            )
            // Over the button, and taking its own presses, so picking a file does not also choose it.
            .child(
                div()
                    .debug_selector(move || format!("drawer-item-{index}-checkbox"))
                    .absolute()
                    .top_1()
                    .right_1()
                    .block_mouse_except_scroll()
                    .child(
                        Checkbox::new("drawer-item-checkbox")
                            .size(CHECKBOX)
                            .overlay(true)
                            .state(if picked { CheckboxState::Checked } else { CheckboxState::Unchecked })
                            .label(t!("drawer.selectImage", name = name).to_string())
                            .on_change(move |_, _, cx| {
                                pick.update(cx, |files, cx| {
                                    files.toggle_picked(&path);
                                    cx.notify();
                                });
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::PathBuf;

    use gpui_kit as gpui;
    use gpui_kit::base::ScrollbarHandle;
    use gpui_kit::{Entity, Point, ScrollStrategy, TestAppContext, VisualTestContext, px};

    use super::super::Drawer;
    use super::super::tests::{drawer_frame, press, records, set_open, settle};
    use super::{GAP, THUMBNAIL_BOUND};
    use crate::app::test_frame;
    use crate::images::backend::Keep;
    use crate::images::backend::scripted::Scripted;
    use crate::images::{ImageRecord, files, test_admit};

    fn item(index: usize, cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        cx.debug_bounds(Box::leak(format!("drawer-item-{index}").into_boxed_str()))
    }

    fn checkbox(index: usize, cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        cx.debug_bounds(Box::leak(format!("drawer-item-{index}-checkbox").into_boxed_str()))
    }

    fn image(index: usize, cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds(Box::leak(format!("drawer-item-{index}-image").into_boxed_str())).is_some()
    }

    /// The identities asked for as thumbnails, in order, checking each was a passing read at the thumbnail bound.
    fn thumbnails_asked(scripted: &Scripted) -> Vec<String> {
        scripted
            .state()
            .asked
            .borrow()
            .iter()
            .filter(|(_, keep)| *keep == Keep::Passing)
            .map(|(rendition, _)| {
                assert_eq!(rendition.bound, THUMBNAIL_BOUND);
                rendition.identity.clone()
            })
            .collect()
    }

    fn identities(records: &[ImageRecord], range: std::ops::Range<usize>) -> HashSet<String> {
        records[range].iter().filter_map(|record| record.identity.clone()).collect()
    }

    fn current(cx: &mut VisualTestContext) -> Option<PathBuf> {
        cx.update(|_, cx| files::files(cx).read(cx).current().map(|record| record.path.clone()))
    }

    fn picked(cx: &mut VisualTestContext) -> Vec<PathBuf> {
        cx.update(|_, cx| {
            let files = files::files(cx);
            let files = files.read(cx);
            files.records().iter().filter(|r| files.is_picked(&r.path)).map(|r| r.path.clone()).collect()
        })
    }

    fn order(cx: &mut VisualTestContext) -> Vec<PathBuf> {
        cx.update(|_, cx| files::files(cx).read(cx).records().iter().map(|r| r.path.clone()).collect())
    }

    fn laid_out(drawer: &Entity<Drawer>, cx: &mut VisualTestContext) -> std::ops::Range<usize> {
        cx.update(|_, cx| drawer.read(cx).test_strip().laid_out())
    }

    fn scroll_to(index: usize, drawer: &Entity<Drawer>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            drawer.read(cx).test_strip().scroll().scroll_to_item(index, ScrollStrategy::Top);
            window.refresh();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }

    // ── The strip ───────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn seven_files_draw_seven_squares_in_the_order_opened(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        test_admit(records(7), cx);
        settle(cx);

        let items: Vec<_> = (0..7).map(|index| item(index, cx).expect("every file has a thumbnail")).collect();
        assert!(item(7, cx).is_none());
        let strip = cx.debug_bounds("drawer-strip").unwrap();
        assert_eq!(items[0].left(), strip.left() + px(16.0), "the strip's px-4");
        assert_eq!(items[0].top(), strip.top() + px(12.0), "the strip's py-3");
        for pair in items.windows(2) {
            assert_eq!(pair[0].size.width, px(104.0));
            assert_eq!(pair[0].size.width, pair[0].size.height, "a thumbnail is not square");
            assert_eq!(pair[1].left() - pair[0].right(), GAP, "the gap-4");
        }
    }

    #[gpui::test]
    fn five_hundred_files_lay_out_only_the_ones_in_view_and_scroll_over_all_of_them(cx: &mut TestAppContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        test_admit(records(500), cx);
        settle(cx);

        let shown = laid_out(&drawer, cx);
        assert_eq!(shown.start, 0);
        // 1024px holds eight and a half 120px steps; the list overdraws one past the end.
        assert!(shown.len() <= 10, "{shown:?} laid out");
        assert!(item(shown.end, cx).is_none() && item(499, cx).is_none());
        let extent = cx.update(|_, cx| drawer.read(cx).test_strip().scroll().content_size().width);
        // Every square and the gaps between them, inside the strip's 16px padding at both ends.
        assert_eq!(
            extent,
            px(500.0 * 104.0 + 499.0 * 16.0 + 2.0 * 16.0),
            "the scroll range does not cover every file"
        );

        scroll_to(499, &drawer, cx);
        assert!(item(499, cx).is_some(), "the last file was not laid out at the end");
        assert!(item(0, cx).is_none(), "the first file was still laid out at the end");
    }

    // ── Thumbnail pixels ────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn only_the_thumbnails_laid_out_ask_for_pixels(cx: &mut TestAppContext) {
        let (scripted, drawer, cx) = drawer_frame(cx);
        let all = records(500);
        test_admit(all.clone(), cx);
        settle(cx);

        let first = laid_out(&drawer, cx);
        let asked: HashSet<String> = thumbnails_asked(&scripted).into_iter().collect();
        assert_eq!(asked, identities(&all, first.clone()), "something other than the visible files was asked for");
        assert_eq!(thumbnails_asked(&scripted).len(), first.len(), "a thumbnail was asked for twice");

        scroll_to(499, &drawer, cx);
        let last = laid_out(&drawer, cx);
        let asked: HashSet<String> = thumbnails_asked(&scripted).into_iter().collect();
        assert!(identities(&all, last).is_subset(&asked), "the newly visible files were not asked for");
        assert!(!asked.contains(all[300].identity.as_ref().unwrap()), "a far-off file was asked for");
    }

    #[gpui::test]
    fn a_landed_thumbnail_is_drawn_and_a_failed_or_unreadable_one_leaves_the_square(cx: &mut TestAppContext) {
        let (scripted, _, cx) = drawer_frame(cx);
        let mut opened = records(3);
        opened[2] = ImageRecord { identity: None, ..opened[2].clone() };
        test_admit(opened.clone(), cx);
        settle(cx);
        assert_eq!(thumbnails_asked(&scripted).len(), 2, "a file with no identity was asked for");

        scripted.land(opened[0].identity.as_deref().unwrap(), Some((384, 288)));
        scripted.land(opened[1].identity.as_deref().unwrap(), None);
        cx.run_until_parked();

        assert!(image(0, cx), "a landed thumbnail is not drawn");
        for index in [1, 2] {
            assert!(!image(index, cx), "thumbnail {index} drew a photograph it does not have");
            assert!(item(index, cx).is_some(), "thumbnail {index}'s square went with its pixels");
            assert!(checkbox(index, cx).is_some(), "thumbnail {index}'s checkbox went with its pixels");
        }
    }

    #[gpui::test]
    fn landed_thumbnails_far_from_view_are_let_go_and_asked_for_again_on_return(cx: &mut TestAppContext) {
        let (scripted, drawer, cx) = drawer_frame(cx);
        let all = records(500);
        test_admit(all.clone(), cx);
        settle(cx);
        let first = laid_out(&drawer, cx);
        for record in &all[first.clone()] {
            scripted.land(record.identity.as_deref().unwrap(), Some((384, 288)));
        }
        cx.run_until_parked();
        let identity = all[0].identity.clone().unwrap();
        let holds = |identity: &str, cx: &mut VisualTestContext| {
            cx.update(|_, cx| drawer.read(cx).test_strip().holds(identity))
        };
        assert!(holds(&identity, cx), "a landed thumbnail in view was not kept");

        scroll_to(499, &drawer, cx);
        assert!(!holds(&identity, cx), "a thumbnail far out of view kept its pixels");
        let near_end = all[laid_out(&drawer, cx).start].identity.clone().unwrap();
        assert!(holds(&near_end, cx));

        let asked = thumbnails_asked(&scripted).iter().filter(|asked| **asked == identity).count();
        scroll_to(0, &drawer, cx);
        let again = thumbnails_asked(&scripted).iter().filter(|asked| **asked == identity).count();
        assert_eq!(again, asked + 1, "coming back did not ask for the thumbnail again");
    }

    // ── One thumbnail ───────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn exactly_the_current_thumbnail_carries_the_outline(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        test_admit(records(3), cx);
        settle(cx);

        let outline = cx.debug_bounds("drawer-item-outline").expect("the current thumbnail is outlined");
        assert_eq!(outline.center(), item(0, cx).unwrap().center());
        assert_eq!(outline.size.width, item(0, cx).unwrap().size.width + px(6.0), "the outline is not 3px outside");

        press(item(2, cx).unwrap().center(), cx);
        let outline = cx.debug_bounds("drawer-item-outline").expect("the current thumbnail is outlined");
        assert_eq!(outline.center(), item(2, cx).unwrap().center(), "the outline did not move");
    }

    #[gpui::test]
    fn clicking_a_thumbnail_or_its_name_bar_makes_it_current_and_changes_nothing_else(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        test_admit(records(3), cx);
        settle(cx);
        let (before, picks) = (order(cx), picked(cx));

        press(item(1, cx).unwrap().center(), cx);
        assert_eq!(current(cx), Some(before[1].clone()));
        // Along the name bar, left of its control.
        let bar = item(2, cx).unwrap();
        press(Point::new(bar.left() + px(20.0), bar.bottom() - px(8.0)), cx);
        assert_eq!(current(cx), Some(before[2].clone()), "a press on the name bar did not choose the image");

        assert_eq!(order(cx), before);
        assert_eq!(picked(cx), picks);
        assert!(super::super::tests::is_open(cx), "choosing an image folded the drawer");
    }

    #[gpui::test]
    fn the_checkbox_picks_and_unpicks_only_its_own_file(cx: &mut TestAppContext) {
        let (_, _, cx) = drawer_frame(cx);
        test_admit(records(3), cx);
        settle(cx);
        let paths = order(cx);

        press(checkbox(2, cx).unwrap().center(), cx);
        assert_eq!(picked(cx), [paths[0].clone(), paths[2].clone()]);
        assert_eq!(current(cx), Some(paths[0].clone()), "picking a file also chose it");

        press(checkbox(0, cx).unwrap().center(), cx);
        assert_eq!(picked(cx), [paths[2].clone()]);
    }

    #[gpui::test]
    fn the_canvas_and_the_miniature_follow_the_thumbnail_chosen(cx: &mut TestAppContext) {
        let (scripted, cx) = test_frame(cx);
        let opened = records(3);
        test_admit(opened.clone(), cx);
        settle(cx);

        press(item(1, cx).unwrap().center(), cx);

        let followed: Vec<String> = scripted
            .state()
            .asked
            .borrow()
            .iter()
            .filter(|(rendition, keep)| {
                *keep == Keep::Decoded && rendition.identity == *opened[1].identity.as_ref().unwrap()
            })
            .map(|(rendition, _)| rendition.identity.clone())
            .collect();
        assert_eq!(followed.len(), 2, "the canvas and the miniature did not both ask for the chosen photograph");
        assert!(cx.debug_bounds("navbar-file").is_some());
    }

    // ── The keyboard ────────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn tab_reaches_each_thumbnail_then_its_checkbox_and_space_or_enter_chooses_it(cx: &mut TestAppContext) {
        let (_, drawer, cx) = drawer_frame(cx);
        test_admit(records(3), cx);
        settle(cx);
        let paths = order(cx);
        let handle = |index: usize, cx: &mut VisualTestContext| {
            cx.update(|_, cx| drawer.read(cx).test_strip().focus(&paths[index]).expect("the thumbnail is drawn"))
        };
        let focused = |cx: &mut VisualTestContext| cx.update(|window, cx| window.focused(cx));

        // Through the header's controls to the first thumbnail.
        let first = handle(0, cx);
        for _ in 0..12 {
            if focused(cx).as_ref() == Some(&first) {
                break;
            }
            crate::ui::test_tab(cx);
        }
        assert_eq!(focused(cx), Some(first), "Tab never reached the first thumbnail");

        // Its file options control and its checkbox, in that order, and then the next thumbnail.
        for stop in ["file options control", "checkbox"] {
            crate::ui::test_tab(cx);
            let between = focused(cx);
            assert!(between.is_some() && between != Some(handle(1, cx)), "Tab skipped the first thumbnail's {stop}");
        }
        crate::ui::test_tab(cx);
        assert_eq!(focused(cx), Some(handle(1, cx)));

        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(current(cx), Some(paths[1].clone()), "Space did not choose the thumbnail");

        for _ in 0..3 {
            crate::ui::test_tab(cx);
        }
        assert_eq!(focused(cx), Some(handle(2, cx)));
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();
        assert_eq!(current(cx), Some(paths[2].clone()), "Enter did not choose the thumbnail");
        assert!(super::super::tests::is_open(cx));
    }

    #[gpui::test]
    fn a_fold_lets_go_of_nothing_the_strip_needs(cx: &mut TestAppContext) {
        let (scripted, _, cx) = drawer_frame(cx);
        test_admit(records(3), cx);
        settle(cx);
        let asked = thumbnails_asked(&scripted).len();

        set_open(false, cx);
        set_open(true, cx);

        assert_eq!(thumbnails_asked(&scripted).len(), asked, "folding and unfolding asked for the thumbnails again");
    }
}
