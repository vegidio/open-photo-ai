//! The current image's enhancement list in the sidebar (screen 15): `gui_tauri`'s
//! `features/enhancements/EnhancementList.tsx` and `EnhancementRow.tsx`.
//!
//! One row per enhancement, in apply order: its glyph, its name, and an italic line saying what it will do. A row's
//! remove control is revealed while the pointer is over the row or the control holds keyboard focus, which is the
//! reference's `group-hover:opacity-100 focus-visible:opacity-100`: hover alone keeps a list reading as a list rather
//! than as a column of buttons, and focus is how the keyboard reaches it.
//!
//! In this slice a row is not a button and only its ✕ is focusable; slice 3 makes the row the options trigger.

use std::path::{Path, PathBuf};

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::{Enhancement, enhancements};
use crate::assets::icon;
use crate::settings::enhancements::ENHANCEMENTS;
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, ButtonSize, ButtonVariant, keyboard_focused};

/// A row's `min-h-13`.
const ROW_MIN_HEIGHT: Pixels = px(52.0);

/// A row's glyph, `size-5`.
const ROW_GLYPH: Pixels = px(20.0);

/// The remove control's `size-6.5`.
const REMOVE_SIZE: Pixels = px(26.0);

/// The remove control's glyph, `size-4`.
const REMOVE_GLYPH: Pixels = px(16.0);

/// The list of the image at `path`, or nothing while it has none.
pub fn list(path: &Path, cx: &App) -> Option<Div> {
    let entries = enhancements(cx).read(cx).get(path).to_vec();
    if entries.is_empty() {
        return None;
    }
    Some(
        div()
            .debug_selector(|| "enhancement-list".into())
            .flex()
            .flex_col()
            .py_2()
            .children(entries.into_iter().map(|enhancement| EnhancementRow { path: path.to_path_buf(), enhancement })),
    )
}

/// What one row keeps between frames.
struct RowState {
    hovered: bool,
    /// The remove control's focus, which reveals it.
    remove: FocusHandle,
}

/// One enhancement on the list.
#[derive(IntoElement)]
struct EnhancementRow {
    path: PathBuf,
    enhancement: Enhancement,
}

impl RenderOnce for EnhancementRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let family = self.enhancement.family;
        let Some(index) = ENHANCEMENTS.iter().position(|entry| entry.family == family) else {
            // A family the menu does not offer cannot arrive from it, and a row with no glyph and no name says less
            // than no row at all.
            return div().into_any_element();
        };
        let presented = &ENHANCEMENTS[index];
        // Keyed by path and family, which the one-entry-per-family rule makes unique, so a row keeps its state as rows
        // before it come and go.
        let key = SharedString::from(format!("enhancement-row-{}-{index}", self.path.display()));
        let state = window.use_keyed_state(ElementId::Name(key.clone()), cx, |_, cx| RowState {
            hovered: false,
            remove: cx.focus_handle(),
        });
        let (hovered, remove_focus) = {
            let state = state.read(cx);
            (state.hovered, state.remove.clone())
        };
        let revealed = hovered || keyboard_focused(&remove_focus, window);

        let theme = cx.theme();
        let app = cx.app_theme();
        let (border, secondary, input, foreground) = (theme.border, theme.secondary, theme.input, theme.foreground);

        let remove = Button::new(ElementId::Name(format!("{key}-remove").into()))
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::IconSm)
            .w(REMOVE_SIZE)
            .h(REMOVE_SIZE)
            .bg(input)
            .text_color(foreground)
            .icon(Icon::default().path(icon::X).size(REMOVE_GLYPH).text_color(foreground))
            .accessibility_label(t!("enhancements.remove").to_string())
            .track_focus(&remove_focus)
            .on_click({
                let path = self.path.clone();
                move |_, _, cx| super::update(cx, |list| list.remove(&path, family))
            });

        div()
            .id(ElementId::Name(key))
            .debug_selector(move || format!("enhancement-row-{index}"))
            .relative()
            .border_b_1()
            .border_color(border)
            .on_hover({
                let state = state.clone();
                move |hovered, _, cx| {
                    state.update(cx, |state, cx| {
                        if state.hovered != *hovered {
                            state.hovered = *hovered;
                            cx.notify();
                        }
                    })
                }
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .min_h(ROW_MIN_HEIGHT)
                    .py_2()
                    .pr(px(40.0))
                    .pl_4()
                    .when(hovered, |this| this.bg(secondary))
                    .child(Icon::default().path(presented.icon).size(ROW_GLYPH).flex_none().text_color(foreground))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap(px(1.0))
                            .child(div().text_size(TEXT_13).line_height(px(19.5)).child(t!(presented.name).to_string()))
                            .child(
                                div()
                                    .debug_selector(move || format!("enhancement-info-{index}"))
                                    // `text-xs`, at Tailwind's 16px line height rather than GPUI's default.
                                    .text_xs()
                                    .line_height(px(16.0))
                                    .italic()
                                    .text_color(app.foreground_dim)
                                    .child(self.enhancement.info()),
                            ),
                    ),
            )
            // Drawn at zero opacity rather than not drawn while hidden, which keeps it in the tab order. Its selector is
            // given only while it shows, so a test reads "drawn" as "visible".
            .child(
                div().absolute().top_0().bottom_0().right_2().flex().items_center().child(
                    div()
                        .when(revealed, |this| this.debug_selector(move || format!("enhancement-remove-{index}")))
                        .when(!revealed, |this| this.opacity(0.0))
                        .child(remove),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
    use opai::Family;

    use crate::app::test_frame;
    use crate::enhancements::{enhancements, new_enhancement};
    use crate::images::{files, test_admit, test_record};
    use crate::settings::Settings;
    use crate::settings::enhancements::ENHANCEMENTS;

    /// The menu index of `family`, which the row's selectors are numbered by.
    fn index(family: Family) -> usize {
        ENHANCEMENTS.iter().position(|entry| entry.family == family).unwrap()
    }

    fn selector(what: &str, family: Family) -> &'static str {
        Box::leak(format!("enhancement-{what}-{}", index(family)).into_boxed_str())
    }

    fn row(family: Family, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(selector("row", family))
    }

    fn add(path: &str, family: Family, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let enhancement = new_enhancement(family, &test_record(path, 1600, 1200), &Settings::default()).unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new(path), enhancement).unwrap());
        });
        cx.run_until_parked();
    }

    fn set_current(index: usize, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.set_current(index);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    fn families(path: &str, cx: &mut VisualTestContext) -> Vec<Family> {
        cx.update(|_, cx| {
            enhancements(cx)
                .read(cx)
                .get(Path::new(path))
                .iter()
                .map(|enhancement| enhancement.family)
                .collect()
        })
    }

    /// A shell with two images open, `/photos/a.jpg` current.
    fn shell(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200), test_record("/photos/b.jpg", 1600, 1200)], cx);
        set_current(0, cx);
        cx
    }

    #[gpui::test]
    fn each_image_shows_its_own_rows_in_apply_order(cx: &mut TestAppContext) {
        let cx = shell(cx);
        assert!(cx.debug_bounds("enhancement-list").is_none(), "an empty list is drawn");
        add("/photos/a.jpg", Family::Upscale, cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/b.jpg", Family::Sharpen, cx);

        let (denoise, upscale) = (row(Family::Denoise, cx).unwrap(), row(Family::Upscale, cx).unwrap());
        assert!(denoise.bottom() <= upscale.top(), "the rows are not in apply order");
        assert!(row(Family::Sharpen, cx).is_none(), "another image's row is drawn");
        // The two lines (19.5 + 1 + 16) and `py-2` fill `min-h-13` to half a pixel past, and the 1px rule is under it.
        let height = denoise.size.height;
        assert!(height == gpui_kit::px(53.5), "a row is {height:?} high");
        let add_button = cx.debug_bounds("add-enhancement").unwrap();
        assert!(add_button.bottom() < denoise.top(), "the list is not under the Add block");

        set_current(1, cx);
        assert!(row(Family::Sharpen, cx).is_some());
        assert!(row(Family::Denoise, cx).is_none() && row(Family::Upscale, cx).is_none());
    }

    #[gpui::test]
    fn the_remove_control_is_revealed_by_hover_and_removes_only_its_row(cx: &mut TestAppContext) {
        let cx = shell(cx);
        for family in [Family::Denoise, Family::Sharpen, Family::Upscale] {
            add("/photos/a.jpg", family, cx);
        }
        assert!(cx.debug_bounds(selector("remove", Family::Sharpen)).is_none(), "the control shows unhovered");

        let sharpen = row(Family::Sharpen, cx).unwrap();
        cx.simulate_mouse_move(sharpen.center(), None, Modifiers::default());
        cx.run_until_parked();
        let remove = cx.debug_bounds(selector("remove", Family::Sharpen)).expect("hovering did not reveal it");
        assert!(cx.debug_bounds(selector("remove", Family::Denoise)).is_none(), "another row's control shows");
        assert_eq!(remove.size.width, gpui_kit::px(26.0));
        assert!((sharpen.right() - remove.right() - gpui_kit::px(8.0)).abs() <= gpui_kit::px(0.5));

        cx.simulate_click(remove.center(), Modifiers::default());
        cx.run_until_parked();

        assert_eq!(families("/photos/a.jpg", cx), [Family::Denoise, Family::Upscale]);
    }

    /// Tabs until the remove control of `family`'s row is revealed, which is focus reaching it.
    fn tab_to_remove(family: Family, cx: &mut VisualTestContext) {
        for _ in 0..40 {
            cx.simulate_keystrokes("tab");
            cx.run_until_parked();
            if cx.debug_bounds(selector("remove", family)).is_some() {
                return;
            }
        }
        panic!("Tab never reached the remove control of {family:?}");
    }

    #[gpui::test]
    fn tabbing_to_the_remove_control_reveals_it_and_enter_or_space_removes_the_row(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Colorization, cx);
        add("/photos/a.jpg", Family::Sharpen, cx);

        tab_to_remove(Family::Colorization, cx);
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();
        assert_eq!(families("/photos/a.jpg", cx), [Family::Sharpen], "Enter did not remove only its row");

        tab_to_remove(Family::Sharpen, cx);
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert!(families("/photos/a.jpg", cx).is_empty(), "Space did not remove the row");
        assert!(cx.debug_bounds("enhancement-list").is_none());
    }

    #[gpui::test]
    fn the_rows_info_line_is_drawn(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Colorization, cx);
        assert!(cx.debug_bounds(selector("info", Family::Colorization)).is_some());
    }
}
