//! The model tray of a row's options (screens 11, 13 and 20a).
//!
//! Every model the family publishes, at every precision it is published at, in catalogue order, as a two-column grid:
//! a model published at two precisions contributes two consecutive options, so each model's HD and SD share a row. The
//! model in use is drawn as chosen. Choosing another option switches the row's [`Subject`] to it: an enhancement keeps
//! its amount, and an image's removal keeps its mask. Choosing the option already chosen writes nothing: an option
//! cannot be deselected.
//!
//! The first option of each model carries a yellow ⓘ marker, and hovering the marker (not the whole option) shows the
//! model's description in a tooltip to its left, at most 288px wide. A model the catalogues have no sentence for gets
//! no marker.
//!
//! **Which GPUI-Kit layer, and why.** Kit's styled `ToggleGroup` paints the chosen item in `accent` and lays its items
//! out in a row, so the tray is Kit's base [`ToggleGroup`] of base [`Toggle`]s, styled here. The base group is an
//! unstyled container that takes any children and any layout, so it lays the toggles out as a grid directly, with
//! no per-row wrappers. It brings no roving focus of its own, though: each base `Toggle` is a separate tab stop. So the
//! tray adds roving focus itself: only the chosen option is a tab stop, the arrows move focus between the
//! options (wrapping at either end), and Space or Enter chooses the focused one, which the toggle already does.
//! `SegmentedControl` is not reused: it draws fixed-width icon segments in a flex row.

use std::path::{Path, PathBuf};

use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::base::{Placement, Toggle, ToggleGroup};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::Family;
use rust_i18n::t;

use super::Enhancement;
use crate::assets::icon;
use crate::settings::enhancements::{ModelChoice, model_options, presented};
use crate::theme::{RADIUS_LG, RADIUS_MD, TEXT_13};
use crate::ui::roving::rover;
use crate::ui::tooltip::{self, HoverOptions};
use crate::ui::{focus_handle, focus_ring, keyboard_focused};

/// The tray's key context, where the arrows move between its options.
pub const CONTEXT: &str = "ModelTray";

/// An option's minimum height.
const OPTION_MIN_HEIGHT: Pixels = px(34.0);

/// The marker's size, and its inset from the option's top-left corner.
const MARKER: Pixels = px(13.0);
const MARKER_INSET: Pixels = px(5.0);

/// The left padding of an option that carries a marker, which keeps its label clear of the marker.
const MARKER_PADDING: Pixels = px(18.0);

/// The description's tooltip: to the left, 16px away, at most 288px wide.
const DESCRIPTION: HoverOptions = HoverOptions {
    placement: Placement::Left,
    offset: px(16.0),
    max_width: Some(px(288.0)),
    ..HoverOptions::DEFAULT
};

/// Where the description of `family`'s model `codename` lives in the catalogues: the family's name key with its
/// `.name` replaced, `enhancements.upscale.models.kyoto`, so the family's segment is spelled
/// once, in [`ENHANCEMENTS`]. `None` for a family with no entry there.
pub fn description_key(family: Family, codename: &str) -> Option<String> {
    let name = presented(family)?.name;
    Some(format!("{}.models.{codename}", name.strip_suffix(".name")?))
}

/// The description of `family`'s model `codename` in the window's language, or `None` where the catalogues have none.
fn description(family: Family, codename: &str) -> Option<String> {
    let key = description_key(family, codename)?;
    let text = t!(key.as_str()).to_string();
    // A key that does not resolve comes back as itself.
    (!text.is_empty() && !text.ends_with(key.as_str())).then_some(text)
}

/// What a row's options edit: an entry of the image's enhancement list, or the image's removal, which the mask store
/// keeps apart from the list. It gives the family, the model chosen, and where a choice is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Subject {
    /// The image's list entry.
    Enhancement(Enhancement),
    /// The image's removal, at the model it runs.
    Removal(ModelChoice),
}

impl Subject {
    pub fn family(self) -> Family {
        match self {
            Self::Enhancement(enhancement) => enhancement.family,
            Self::Removal(_) => Family::ObjectRemoval,
        }
    }

    /// The model and precision it runs.
    pub fn model(self) -> ModelChoice {
        match self {
            Self::Enhancement(enhancement) => enhancement.model,
            Self::Removal(model) => model,
        }
    }

    /// Switches it, on the image at `path`, to `model`: an enhancement through the list, keeping its amount; a removal
    /// through the mask store, keeping its mask.
    fn choose(self, path: &Path, model: ModelChoice, cx: &mut App) {
        match self {
            Self::Enhancement(enhancement) => super::replace(path, enhancement.with_model(model), cx),
            Self::Removal(_) => crate::removal::store::set_model(path, model, cx),
        }
    }
}

/// The tray of `subject`, on the image at `path`.
#[derive(IntoElement)]
pub struct ModelTray {
    id: ElementId,
    path: PathBuf,
    subject: Subject,
}

impl ModelTray {
    pub fn new(id: impl Into<ElementId>, path: &Path, subject: Subject) -> Self {
        Self { id: id.into(), path: path.to_path_buf(), subject }
    }
}

impl RenderOnce for ModelTray {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let family = self.subject.family();
        let options = model_options(family);
        let chosen = options.iter().position(|option| option.choice == self.subject.model());
        // The option a Tab lands on: the chosen one, or the first while none is (a model the catalogue no longer
        // publishes).
        let entry = chosen.unwrap_or(0);
        let focus: Vec<FocusHandle> = (0..options.len())
            .map(|index| {
                focus_handle(&ElementId::NamedChild(self.id.clone().into(), index.to_string().into()), window, cx)
            })
            .collect();
        // The bubble the markers' tooltips share.
        let overlay = tooltip::overlay(ElementId::NamedChild(self.id.clone().into(), "tooltip".into()), window, cx);
        let theme = cx.theme();

        let items = options.into_iter().enumerate().map(|(index, option)| {
            let is_chosen = chosen == Some(index);
            let ring = keyboard_focused(&focus[index], window);
            let description = option.first.then(|| description(family, option.choice.codename)).flatten();
            let label = option.label();

            let item = Toggle::new(ElementId::NamedChild(self.id.clone().into(), format!("option-{index}").into()))
                // The chosen option says so in its selector, so a test can read which one is drawn as chosen.
                .debug_selector(move || {
                    if is_chosen { format!("model-option-{index}-chosen") } else { format!("model-option-{index}") }
                })
                .pressed(is_chosen)
                .track_focus(&focus[index])
                .tab_stop(index == entry)
                .accessibility_label(label.clone())
                .on_change({
                    let (path, subject, choice) = (self.path.clone(), self.subject, option.choice);
                    move |_, _, _, cx| {
                        // The option already chosen is pressed again: a row always runs some model.
                        if !is_chosen {
                            subject.choose(&path, choice, cx);
                        }
                    }
                })
                .relative()
                .min_h(OPTION_MIN_HEIGHT)
                .px_1p5()
                .py_1()
                .rounded(RADIUS_MD)
                .text_size(TEXT_13)
                .line_height(px(19.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .styles(|styles| styles.pressed(|style| style.bg(theme.input).text_color(theme.foreground)))
                // The chosen colour at 40%: a clear step up from the tray, and unmistakably below the chosen option.
                .when(!is_chosen, |this| {
                    this.hover(|style| style.bg(theme.input.opacity(0.4)).text_color(theme.foreground))
                })
                .when(description.is_some(), |this| this.pl(MARKER_PADDING))
                .child(label)
                .when_some(description, |this, text| {
                    let marker = div()
                        .id(ElementId::NamedChild(self.id.clone().into(), format!("marker-{index}").into()))
                        .debug_selector(move || format!("model-marker-{index}"))
                        .absolute()
                        .top(MARKER_INSET)
                        .left(MARKER_INSET)
                        .size(MARKER)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::default().path(icon::INFO).size(MARKER).text_color(theme.warning));
                    this.child(tooltip::hover_with(marker, text.into(), &overlay, DESCRIPTION))
                });

            focus_ring(item, ring, theme.transparent, window, cx)
        });

        let group = ToggleGroup::new(self.id.clone())
            .debug_selector(|| "model-tray".into())
            .key_context(CONTEXT)
            .on_action(rover::<SelectLeft>(-1, &focus))
            .on_action(rover::<SelectRight>(1, &focus))
            .on_action(rover::<SelectUp>(-1, &focus))
            .on_action(rover::<SelectDown>(1, &focus))
            .grid()
            .grid_cols(2)
            .gap_1()
            .w_full()
            .p_1()
            .rounded(RADIUS_LG)
            .bg(theme.background)
            .children(items);

        // The overlay sits outside the column: an empty item in it would add a gap under the grid.
        div()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(TEXT_13)
                            .line_height(px(19.5))
                            .text_color(theme.foreground)
                            .child(t!("enhancements.modelSelector").to_string()),
                    )
                    .child(group),
            )
            .child(overlay)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px};
    use opai::{Family, Precision};

    use super::description;
    use crate::enhancements::options::testing::{A, add, entry, open, panel, row, shell};
    use crate::settings::enhancements::{ModelChoice, model_options};

    /// The options of `family`'s tray, as drawn: each one's bounds, and which is chosen.
    fn drawn(count: usize, cx: &mut VisualTestContext) -> (Vec<Bounds<Pixels>>, Vec<usize>) {
        let mut bounds = Vec::new();
        let mut chosen = Vec::new();
        for index in 0..count {
            let plain: &'static str = Box::leak(format!("model-option-{index}").into_boxed_str());
            let marked: &'static str = Box::leak(format!("model-option-{index}-chosen").into_boxed_str());
            match (cx.debug_bounds(plain), cx.debug_bounds(marked)) {
                (Some(at), None) => bounds.push(at),
                (None, Some(at)) => {
                    bounds.push(at);
                    chosen.push(index);
                }
                other => panic!("option {index} is drawn as {other:?}"),
            }
        }
        (bounds, chosen)
    }

    fn choice(codename: &str, precision: Precision) -> ModelChoice {
        model_options(Family::Upscale)
            .into_iter()
            .map(|option| option.choice)
            .find(|choice| choice.codename == codename && choice.precision == precision)
            .unwrap()
    }

    /// The upscale's tray open, with the entry switched to Kyoto HD first.
    fn kyoto(cx: &mut TestAppContext) -> (crate::images::backend::scripted::Scripted, &mut VisualTestContext) {
        let (scripted, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(Family::Upscale, cx);
        let kyoto = entry(Family::Upscale, cx).with_model(choice("kyoto", Precision::Fp32));
        cx.update(|_, cx| crate::enhancements::replace(std::path::Path::new(A), kyoto, cx));
        cx.run_until_parked();
        open(Family::Upscale, cx);
        (scripted, cx)
    }

    fn option_index(codename: &str, precision: Precision) -> usize {
        let wanted = choice(codename, precision);
        model_options(Family::Upscale).iter().position(|option| option.choice == wanted).unwrap()
    }

    #[gpui::test]
    fn an_upscales_tray_offers_every_option_in_catalogue_order_two_to_a_row(cx: &mut TestAppContext) {
        let (_, cx) = kyoto(cx);
        let count = model_options(Family::Upscale).len();
        assert_eq!(count, 8);

        let (bounds, chosen) = drawn(count, cx);

        assert_eq!(chosen, [option_index("kyoto", Precision::Fp32)], "Kyoto HD is not the one chosen");
        for (index, option) in bounds.iter().enumerate() {
            assert!(option.size.height >= px(34.0), "option {index} is {option:?}");
            if index % 2 == 1 {
                let left = bounds[index - 1];
                assert_eq!(option.top(), left.top(), "option {index} is not beside {}", index - 1);
                assert!(option.left() > left.right(), "option {index} is not right of {}", index - 1);
            } else if index > 0 {
                assert!(option.top() >= bounds[index - 2].bottom(), "option {index} is not on the next row");
            }
        }
    }

    #[gpui::test]
    fn choosing_another_option_switches_the_model_and_keeps_the_panel_open(cx: &mut TestAppContext) {
        let (scripted, cx) = kyoto(cx);
        let runs = scripted.run_count();
        let before = entry(Family::Upscale, cx);
        let tokyo_sd = option_index("tokyo", Precision::Fp16);
        let (bounds, _) = drawn(8, cx);

        // Away from the marker, which only the first option of each model carries.
        cx.simulate_click(bounds[tokyo_sd].center(), Modifiers::default());
        cx.run_until_parked();

        let after = entry(Family::Upscale, cx);
        assert_eq!(after.model, choice("tokyo", Precision::Fp16));
        assert_eq!(after.amount, before.amount, "switching the model changed the scale");
        assert_eq!(after.info_in("en", None), "Tokyo, 2x, SD");
        assert_eq!(scripted.run_count(), runs + 1, "the switch did not start exactly one run");
        let (_, chosen) = drawn(8, cx);
        assert_eq!(chosen, [tokyo_sd]);
        let (panel, upscale) = (panel(cx).expect("the switch closed the panel"), row(Family::Upscale, cx));
        assert!((panel.right() - (upscale.left() - px(16.0))).abs() <= px(0.5), "{panel:?} beside {upscale:?}");
        assert!((panel.top() - (upscale.top() + px(26.0))).abs() <= px(0.5), "{panel:?} beside {upscale:?}");

        // Again, with the panel still open.
        let kyoto_sd = option_index("kyoto", Precision::Fp16);
        cx.simulate_click(bounds[kyoto_sd].center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(entry(Family::Upscale, cx).model, choice("kyoto", Precision::Fp16));
        assert!(cx.debug_bounds("row-options").is_some(), "the second switch closed the panel");
    }

    #[gpui::test]
    fn pressing_the_chosen_option_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = kyoto(cx);
        let runs = scripted.run_count();
        let (bounds, chosen) = drawn(8, cx);

        let at = bounds[chosen[0]];
        cx.simulate_click(point(at.right() - px(8.0), at.center().y), Modifiers::default());
        cx.run_until_parked();

        assert_eq!(scripted.run_count(), runs, "pressing the chosen option started a run");
        assert_eq!(entry(Family::Upscale, cx).model, choice("kyoto", Precision::Fp32));
    }

    #[gpui::test]
    fn the_arrows_move_between_options_and_space_chooses(cx: &mut TestAppContext) {
        let (_, cx) = kyoto(cx);
        // Focus is on the panel: Tab passes the close control, then lands on the tray's one stop, the chosen option.
        crate::ui::test_tab(cx);
        crate::ui::test_tab(cx);
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(entry(Family::Upscale, cx).model, choice("kyoto", Precision::Fp32), "Space moved off the chosen");
        assert!(cx.debug_bounds("row-options").is_some(), "Tab did not reach the tray");

        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(entry(Family::Upscale, cx).model, choice("kyoto", Precision::Fp16), "right then Space");

        // Up from the second option, Kyoto SD, goes back to Kyoto HD.
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        crate::ui::test_press("enter", cx);
        cx.run_until_parked();
        assert_eq!(entry(Family::Upscale, cx).model, choice("kyoto", Precision::Fp32), "up then Enter");

        // Left wraps from the first option to the last.
        cx.simulate_keystrokes("left left left");
        cx.run_until_parked();
        crate::ui::test_press("space", cx);
        cx.run_until_parked();
        assert_eq!(entry(Family::Upscale, cx).model, choice("osaka", Precision::Int8), "left did not wrap");
    }

    // ── The description marker ──────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn only_the_first_option_of_each_model_carries_a_marker(cx: &mut TestAppContext) {
        let (_, cx) = kyoto(cx);
        for (index, option) in model_options(Family::Upscale).iter().enumerate() {
            let selector: &'static str = Box::leak(format!("model-marker-{index}").into_boxed_str());
            assert_eq!(cx.debug_bounds(selector).is_some(), option.first, "option {index}'s marker");
        }
        let (bounds, _) = drawn(8, cx);
        let marker = cx.debug_bounds("model-marker-0").unwrap();
        assert_eq!(marker.size.width, px(13.0));
        assert!((marker.left() - bounds[0].left() - px(5.0)).abs() <= px(0.5));
        assert!((marker.top() - bounds[0].top() - px(5.0)).abs() <= px(0.5));
    }

    #[gpui::test]
    fn hovering_the_marker_shows_the_models_description_and_the_option_does_not(cx: &mut TestAppContext) {
        let (_, cx) = kyoto(cx);
        let kyoto = option_index("kyoto", Precision::Fp32);
        let text = description(Family::Upscale, "kyoto").expect("Kyoto has a description");
        let selector: &'static str = Box::leak(format!("tooltip:{text}").into_boxed_str());
        let (bounds, _) = drawn(8, cx);

        let option = bounds[kyoto];
        cx.simulate_mouse_move(point(option.right() - px(8.0), option.center().y), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_none(), "hovering the option showed a tooltip");

        let marker: &'static str = Box::leak(format!("model-marker-{kyoto}").into_boxed_str());
        let marker = cx.debug_bounds(marker).unwrap();
        cx.simulate_mouse_move(marker.center(), None, Modifiers::default());
        cx.run_until_parked();
        let tooltip = cx.debug_bounds("tooltip").expect("hovering the marker showed nothing");
        assert!(cx.debug_bounds(selector).is_some(), "the tooltip is not Kyoto's description");
        assert!((tooltip.right() - (marker.left() - px(16.0))).abs() <= px(0.5), "{tooltip:?} beside {marker:?}");
    }

    #[gpui::test]
    fn a_removals_tray_offers_both_models_at_both_qualities_with_the_kept_one_chosen(cx: &mut TestAppContext) {
        use crate::enhancements::options::testing::{apply_mask, open_removal};

        let (_, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        apply_mask(A, cx);
        open_removal(cx);

        let offered: Vec<_> = model_options(Family::ObjectRemoval)
            .into_iter()
            .map(|option| (option.choice.codename, option.choice.precision, option.label()))
            .collect();
        assert_eq!(
            offered,
            [
                ("dubai", Precision::Fp32, "Dubai HD".to_string()),
                ("dubai", Precision::Fp16, "Dubai SD".to_string()),
                ("abudhabi", Precision::Fp32, "Abu Dhabi HD".to_string()),
                ("abudhabi", Precision::Fp16, "Abu Dhabi SD".to_string()),
            ]
        );
        let (bounds, chosen) = drawn(4, cx);
        assert_eq!(chosen, [0], "Dubai HD, the image's model, is not the one chosen");
        assert_eq!(bounds[1].top(), bounds[0].top(), "Dubai's HD and SD do not share a row");
        assert!(cx.debug_bounds("model-option-4").is_none(), "the tray offers a fifth option");
    }

    #[test]
    fn a_model_with_no_description_gets_none() {
        assert!(description(Family::Upscale, "kyoto").is_some());
        assert_eq!(description(Family::Upscale, "abacus"), None);
    }
}
