//! The frame a row's options open in (screens 11, 13 and 20a), and the choice of controls by family.
//!
//! A titled panel anchored to its row: 296px wide, opening to the left of the sidebar with a 16px gap, its top edge
//! level with the row's vertical centre, kept inside the window. A 40px header holds the row's name and a close
//! control, and the body below it holds the family's controls. An enhancement's row and an image's Object Removal row
//! open the same panel, each with its [`Subject`]. Escape, the close control, or a press outside closes
//! it, and focus returns to the row.
//!
//! **Which GPUI-Kit layer, and why.** As `menu.rs` records for the add menu: Kit's styled popover places itself only by
//! a corner of the trigger plus one offset, which cannot hang the panel to the *left* of a full-width row and walk it
//! down to the row's centre. So it is built one step down: the row keeps a Kit base [`PopoverState`], which owns the
//! open state, focus capture and restoration, and dismissal; Kit's [`Positioner`] places the panel and keeps it inside
//! the window; the surface, header and body are drawn here.
//!
//! **Nothing is written on open or close.** Only the controls inside write, and only when operated, so opening the
//! panel to see what an enhancement is set to never stops the run in flight.

use std::path::Path;

use gpui_kit::base::PopoverState;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::separator::Separator;
use gpui_kit::*;
use opai::Family;
use rust_i18n::t;

use super::intensity::{IntensityControl, IntensityField};
pub use super::model_tray::Subject;
use super::model_tray::{self, ModelTray};
use super::scale::{self, ScaleControl, ScaleField};
use crate::settings::enhancements::presented;
use crate::theme::TEXT_13;
use crate::ui::{Button, ButtonVariant, focus_handle, focus_ring, keyboard_focused, modal, popup, roving};

/// The panel's key context, where Escape closes it.
const CONTEXT: &str = "EnhancementOptions";

/// How far the panel sits from the row: `PANEL_GAP`, the add menu's `ADD_MENU_GAP`. A row spans the sidebar's full
/// width, so its box is the sidebar's edge and the gap needs no correction for the sidebar's padding.
pub const PANEL_GAP: Pixels = px(16.0);

/// How far down the row the panel's top edge starts: half of the row's 52px minimum height.
pub const PANEL_ALIGN: Pixels = px(26.0);

/// The panel's width.
pub const PANEL_WIDTH: Pixels = px(296.0);

/// The panel's corner radius.
const PANEL_RADIUS: Pixels = px(10.0);

/// The header's height.
const HEADER_HEIGHT: Pixels = px(40.0);

/// The body's vertical padding.
const BODY_PADDING_Y: Pixels = px(14.0);

/// Installs the panel's keys: Escape closes it, and the arrows move between the model tray's options and between the
/// Scale shortcuts.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Cancel, Some(CONTEXT))]);
    roving::bind_keys(model_tray::CONTEXT, cx);
    roving::bind_keys(scale::CONTEXT, cx);
}

/// The fields a row keeps for its panel's controls, each only where its entry has the control.
pub(super) struct Fields<'a> {
    /// The Scale field, which only an upscale's row keeps.
    pub scale: Option<&'a Entity<ScaleField>>,
    /// The amount field, which the row of a bias or a strength keeps.
    pub intensity: Option<&'a Entity<IntensityField>>,
}

/// The open panel of `subject` on the image at `path`, beside the row laid out at `row`, its controls editing through
/// the row's `fields`.
pub(super) fn panel(
    path: &Path,
    subject: Subject,
    popover: &Entity<PopoverState>,
    row: Bounds<Pixels>,
    fields: Fields<'_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let Some(presented) = presented(subject.family()) else {
        return div().into_any_element();
    };
    let title = t!(presented.name).to_string();

    // The family's controls: the only place this crate chooses options by family.
    let tray = ModelTray::new("row-options-tray", path, subject).into_any_element();
    // 1px tall: Kit draws the line absolutely inside a box with no height of its own.
    let separator = || Separator::horizontal().color(cx.theme().border).w_full().h(px(1.0)).into_any_element();
    let body: Vec<AnyElement> = match subject {
        Subject::Removal(_) => vec![tray, separator(), mask_block(path, popover, cx)],
        Subject::Enhancement(enhancement) => match (enhancement.family, fields.scale, fields.intensity) {
            (Family::Upscale, Some(scale), _) => {
                vec![tray, separator(), ScaleControl::new(scale, enhancement).into_any_element()]
            }
            // The amount, Bias or Strength: the row makes an intensity field only for an entry whose amount has a kind.
            (_, _, Some(intensity)) => {
                vec![tray, separator(), IntensityControl::new(intensity, enhancement).into_any_element()]
            }
            (Family::FaceRecovery, _, _) => vec![tray, separator(), faces_block(path, popover, cx)],
            _ => vec![tray],
        },
    };

    let close_focus = focus_handle(&ElementId::Name("row-options-close".into()), window, cx);
    let close = modal::close_button(
        "row-options-close",
        {
            let popover = popover.clone();
            move |window, cx| popup::dismiss(&popover, window, cx)
        },
        cx,
    )
    .track_focus(&close_focus);
    let theme = cx.theme();
    let close = focus_ring(close, keyboard_focused(&close_focus, window), theme.transparent, window, cx);

    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .h(HEADER_HEIGHT)
        .pl_3()
        .pr_1p5()
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .text_xs()
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .child(title),
        )
        .child(close);

    // A press anywhere else closes it, the row's included: the row then sees the panel has already closed and leaves it
    // closed. Its top edge sits at the row's centre.
    let surface = popup::surface("row-options", popover, CONTEXT, PANEL_RADIUS, cx)
        .debug_selector(|| "row-options".into())
        .w(PANEL_WIDTH)
        .overflow_hidden()
        .child(header)
        .child(div().flex().flex_col().gap_4().px_3().py(BODY_PADDING_Y).children(body));

    popup::beside_left(row, PANEL_ALIGN, PANEL_GAP, surface).into_any_element()
}

/// The line height of the Faces and Mask blocks' 13px text: 1.5.
const BLOCK_LINE: Pixels = px(19.5);

/// A block under the tray (screens 14 and 20a): the 13px `heading`, the centred two-line `help` in the muted colour,
/// and `button` at full width, its wrapper carrying `button_selector` so a test reads what is drawn.
fn help_block(
    selector: &'static str,
    heading: String,
    help: String,
    button: Button,
    button_selector: String,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    div()
        .debug_selector(move || selector.into())
        .flex()
        .flex_col()
        .gap_2p5()
        .child(div().text_size(TEXT_13).line_height(BLOCK_LINE).child(heading))
        .child(
            div()
                .text_center()
                .text_size(TEXT_13)
                .line_height(BLOCK_LINE)
                .text_color(theme.muted_foreground)
                .child(help),
        )
        .child(div().w_full().debug_selector(move || button_selector.clone()).child(button))
        .into_any_element()
}

/// The full-width outline button the Faces and Mask blocks end in, reading `label`.
fn block_button(id: &'static str, label: String, cx: &App) -> Button {
    Button::new(id)
        .variant(ButtonVariant::Secondary)
        .label(label)
        .w_full()
        .h_9()
        .border_1()
        .border_color(cx.theme().input)
        .font_weight(FontWeight::NORMAL)
        .label_size(TEXT_13)
}

/// Face recovery's Faces block (screen 14): the heading, the centred two-line help, and a
/// full-width button carrying how many faces the run restores, which closes the panel and opens the Select faces
/// dialog. The button is unavailable while no faces are known, before detection and for a photograph with nobody in
/// it alike: there is nothing to choose among. It writes nothing itself, so opening the panel never stops a run.
fn faces_block(path: &Path, popover: &Entity<PopoverState>, cx: &App) -> AnyElement {
    let counts = crate::faces::faces(cx).read(cx).counts(path);
    let chosen = counts.map_or(0, |(_, chosen)| chosen);
    let enabled = counts.is_some_and(|(found, _)| found > 0);
    let label = t!("enhancements.faceSelector.button", count = chosen).to_string();

    let button = block_button("select-faces", label.clone(), cx).disabled(!enabled).on_click({
        let (path, popover) = (path.to_path_buf(), popover.clone());
        // The panel goes first, so only one surface is on screen.
        move |_, window, cx| {
            popup::dismiss(&popover, window, cx);
            crate::faces::open(&path, cx);
        }
    });

    help_block(
        "faces-block",
        t!("enhancements.faceSelector.title").to_string(),
        t!("enhancements.faceSelector.help").to_string(),
        button,
        format!("select-faces:{}:{label}", if enabled { "enabled" } else { "disabled" }),
        cx,
    )
}

/// Object Removal's Mask block (screen 20a): the heading, the centred two-line help, and a full-width Edit mask button,
/// which closes the panel and opens the Object Removal dialog on the image's mask. Always available: the row it opens
/// from exists only while the image carries a mask. It writes nothing itself.
fn mask_block(path: &Path, popover: &Entity<PopoverState>, cx: &App) -> AnyElement {
    let label = t!("removal.editMask").to_string();
    let button = block_button("edit-mask", label.clone(), cx).on_click({
        let (path, popover) = (path.to_path_buf(), popover.clone());
        // The panel goes first, so only one surface is on screen.
        move |_, window, cx| {
            popup::dismiss(&popover, window, cx);
            crate::removal::open(&path, cx);
        }
    });

    help_block(
        "mask-block",
        t!("removal.mask").to_string(),
        t!("removal.maskHelp").to_string(),
        button,
        format!("edit-mask:{label}"),
        cx,
    )
}

/// What the tests of the panel and its controls share: a shell with one image open, and the way to open a row's panel.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::Path;

    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
    use opai::Family;

    use crate::app::test_frame;
    use crate::enhancements::{Enhancement, enhancements, new_enhancement};
    use crate::images::backend::scripted::Scripted;
    use crate::images::{test_admit, test_record};
    use crate::settings::Settings;
    use crate::settings::enhancements::ENHANCEMENTS;

    pub const A: &str = "/photos/a.jpg";

    /// The shell at 1280×720 with `/photos/a.jpg` (1600×1200) open and current, setup ready. The window is active,
    /// as a window the user types in is: GPUI tells a control it lost focus only in an active window, and the Scale
    /// field settles on that.
    pub fn shell(cx: &mut TestAppContext) -> (Scripted, &mut VisualTestContext) {
        let (scripted, cx) = test_frame(cx);
        cx.update(|window, _| window.activate_window());
        test_admit(vec![test_record(A, 1600, 1200)], cx);
        (scripted, cx)
    }

    /// Adds `family` to the image's list, as the menu does.
    pub fn add(family: Family, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let enhancement = new_enhancement(family, &test_record(A, 1600, 1200), &Settings::default()).unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new(A), enhancement).unwrap());
        });
        cx.run_until_parked();
    }

    /// The entry of `family` on the image's list.
    pub fn entry(family: Family, cx: &mut VisualTestContext) -> Enhancement {
        cx.update(|_, cx| {
            *enhancements(cx).read(cx).get(Path::new(A)).iter().find(|entry| entry.family == family).unwrap()
        })
    }

    /// The menu index `family`'s row is selected by.
    fn index(family: Family) -> usize {
        ENHANCEMENTS.iter().position(|entry| entry.family == family).unwrap()
    }

    pub fn bounds(selector: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let selector: &'static str = Box::leak(selector.to_string().into_boxed_str());
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    pub fn row(family: Family, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        bounds(&format!("enhancement-row-{}", index(family)), cx)
    }

    pub fn panel(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("row-options")
    }

    pub fn click(selector: &str, cx: &mut VisualTestContext) {
        let at = bounds(selector, cx).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    /// Opens `family`'s panel with a click on its row.
    pub fn open(family: Family, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let at = row(family, cx).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        panel(cx).unwrap_or_else(|| panic!("a click did not open {family:?}'s options"))
    }

    /// A mask over the 1600×1200 photograph with its top `rows` rows covered: 300 is a quarter.
    pub fn mask_of(rows: u32) -> opai::Mask {
        let mut mask = opai::Mask::new(1600, 1200);
        for y in 0..rows {
            for x in 0..1600 {
                mask.coverage_mut().put_pixel(x, y, image::Luma([255]));
            }
        }
        mask
    }

    /// Records a mask covering a quarter of the image at `path`, as the dialog's Apply does.
    pub fn apply_mask(path: &str, cx: &mut VisualTestContext) {
        cx.update(|_, cx| crate::removal::store::set(Path::new(path), mask_of(300), cx));
        cx.run_until_parked();
    }

    /// Opens the Object Removal row's panel with a click on the row.
    pub fn open_removal(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        click("removal-row-trigger", cx);
        panel(cx).expect("a click did not open the Object Removal row's options")
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, point, px};
    use opai::Family;

    use super::testing::{add, bounds, click, entry, open, panel, row, shell};
    use super::{PANEL_ALIGN, PANEL_GAP, PANEL_WIDTH};
    use crate::enhancements::enhancements;

    #[gpui::test]
    fn the_panel_opens_left_of_the_sidebar_level_with_the_rows_centre(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        // Tall enough that the panel is not held inside the window's bottom edge.
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(Family::Upscale, cx);
        let upscale = row(Family::Upscale, cx);

        let panel = open(Family::Upscale, cx);

        assert_eq!(panel.size.width, PANEL_WIDTH);
        assert!((panel.right() - (upscale.left() - PANEL_GAP)).abs() <= px(0.5), "{panel:?} beside {upscale:?}");
        assert!((panel.top() - (upscale.top() + PANEL_ALIGN)).abs() <= px(0.5), "{panel:?} beside {upscale:?}");
        let close = bounds("row-options-close", cx);
        assert_eq!(close.size.width, px(28.0));
        // The header is 40px, the close control centred in it, 6px in from the panel's right edge (1px border).
        assert!(
            (close.center().y - (panel.top() + px(1.0) + px(20.0))).abs() <= px(0.5),
            "{close:?} in {panel:?}"
        );
        assert!((panel.right() - px(1.0) - px(6.0) - close.right()).abs() <= px(0.5), "{close:?} in {panel:?}");
    }

    #[gpui::test]
    fn the_panel_of_the_last_of_seven_rows_stays_inside_the_window(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        for family in crate::settings::enhancements::ENHANCEMENT_ORDER {
            add(family, cx);
        }

        let panel = open(Family::Upscale, cx);

        let window = cx.update(|window, _| window.viewport_size());
        assert!(panel.bottom() <= window.height && panel.top() >= px(0.0), "{panel:?} outside {window:?}");
        assert!(panel.left() >= px(0.0));
    }

    #[gpui::test]
    fn the_close_control_and_a_press_outside_close_the_panel(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        add(Family::Denoise, cx);

        open(Family::Denoise, cx);
        click("row-options-close", cx);
        assert!(panel(cx).is_none(), "the close control did not close the panel");

        open(Family::Denoise, cx);
        cx.simulate_click(point(px(100.0), px(400.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(panel(cx).is_none(), "a press outside did not close the panel");
    }

    #[gpui::test]
    fn opening_and_closing_writes_nothing_and_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell(cx);
        add(Family::Upscale, cx);
        assert_eq!(scripted.run_count(), 1);
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let written = written.clone();
            cx.observe(&enhancements(cx), move |_, _| written.set(written.get() + 1)).detach();
        });

        open(Family::Upscale, cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        open(Family::Upscale, cx);
        click("row-options-close", cx);

        assert_eq!(written.get(), 0, "opening or closing the panel wrote the list");
        assert_eq!(scripted.run_count(), 1, "opening or closing the panel started a run");
    }

    #[gpui::test]
    fn every_family_opens_the_same_panel_and_only_the_upscale_has_a_scale(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        for family in crate::settings::enhancements::ENHANCEMENT_ORDER {
            add(family, cx);
        }
        for family in crate::settings::enhancements::ENHANCEMENT_ORDER {
            open(family, cx);
            assert!(cx.debug_bounds("model-tray").is_some(), "{family:?}'s panel has no model tray");
            if family == Family::Upscale {
                // The body's 16px gap, from the tray's grid to the separator, and from the separator to the Scale block.
                let (tray, scale) = (bounds("model-tray", cx), bounds("scale-control", cx));
                let between = scale.top() - tray.bottom();
                assert!((between - px(33.0)).abs() <= px(0.5), "the tray and Scale are {between:?} apart");
            }
            let scale = cx.debug_bounds("scale-control").is_some();
            assert_eq!(scale, family == Family::Upscale, "{family:?}'s panel scale control: {scale}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }

    /// The amount's label, and the mark beneath its track, for each family carrying one.
    const AMOUNTS: [(Family, &str, &str); 4] = [
        (Family::LightAdjustment, "intensity-label:Bias", "intensity-mark:0"),
        (Family::ColorBalance, "intensity-label:Bias", "intensity-mark:0"),
        (Family::Denoise, "intensity-label:Strength", "intensity-mark:100"),
        (Family::Sharpen, "intensity-label:Strength", "intensity-mark:100"),
    ];

    #[gpui::test]
    fn the_four_amount_families_show_their_label_and_mark_under_a_separator(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        for (family, _, _) in AMOUNTS {
            add(family, cx);
        }
        for (family, label, mark) in AMOUNTS {
            open(family, cx);
            assert!(cx.debug_bounds(label).is_some(), "{family:?}'s panel is not labelled {label}");
            assert!(cx.debug_bounds(mark).is_some(), "{family:?}'s panel is not marked {mark}");
            // The body's 16px gap either side of the 1px separator, as under the upscale's tray.
            let (tray, control) = (bounds("model-tray", cx), bounds("intensity-control", cx));
            let between = control.top() - tray.bottom();
            assert!(
                (between - px(33.0)).abs() <= px(0.5),
                "{family:?}: the tray and the amount are {between:?} apart"
            );
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn face_recovery_and_colorization_show_no_amount(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        for family in [Family::FaceRecovery, Family::Colorization, Family::Upscale] {
            add(family, cx);
            open(family, cx);
            assert!(cx.debug_bounds("intensity-control").is_none(), "{family:?}'s panel shows an amount");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn opening_and_closing_a_denoise_writes_nothing_and_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell(cx);
        add(Family::Denoise, cx);
        let runs = scripted.run_count();
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let written = written.clone();
            cx.observe(&enhancements(cx), move |_, _| written.set(written.get() + 1)).detach();
        });

        open(Family::Denoise, cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        open(Family::Denoise, cx);
        click("row-options-close", cx);

        assert_eq!(written.get(), 0, "opening or closing the panel wrote the list");
        assert_eq!(scripted.run_count(), runs, "opening or closing the panel started a run");
    }

    // ── Object Removal ──────────────────────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn the_mask_block_sits_under_a_separator_below_the_tray(cx: &mut TestAppContext) {
        use super::testing::{A, apply_mask, open_removal};

        let (_, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        apply_mask(A, cx);
        let panel = open_removal(cx);

        assert_eq!(panel.size.width, PANEL_WIDTH);
        let removal = bounds("removal-row", cx);
        assert!((panel.right() - (removal.left() - PANEL_GAP)).abs() <= px(0.5), "{panel:?} beside {removal:?}");
        assert!((panel.top() - (removal.top() + PANEL_ALIGN)).abs() <= px(0.5), "{panel:?} beside {removal:?}");
        // The body's 16px gap either side of the 1px separator, as the Faces block sits.
        let (tray, block) = (bounds("model-tray", cx), bounds("mask-block", cx));
        let between = block.top() - tray.bottom();
        assert!((between - px(33.0)).abs() <= px(0.5), "the tray and the Mask block are {between:?} apart");
        // Edit mask spans the block, 36px tall, and is always available.
        let button = bounds("edit-mask:Edit mask", cx);
        assert_eq!(button.size.width, block.size.width, "Edit mask is not full width");
        assert!((button.size.height - px(36.0)).abs() <= px(0.5), "Edit mask is {button:?}");
        assert!(cx.debug_bounds("scale-control").is_none() && cx.debug_bounds("intensity-control").is_none());
        assert!(cx.debug_bounds("faces-block").is_none(), "the removal's panel shows the Faces block");
    }

    // ── Face recovery ───────────────────────────────────────────────────────────────────────────────────────────────

    /// Whether the Select faces button is drawn `state` ("enabled" or "disabled") reading `label`.
    fn select_faces(state: &str, label: &str, cx: &mut gpui_kit::VisualTestContext) -> bool {
        cx.debug_bounds(Box::leak(format!("select-faces:{state}:{label}").into_boxed_str())).is_some()
    }

    fn record_faces(found: Vec<opai::Face>, cx: &mut gpui_kit::VisualTestContext) {
        let identity = crate::images::test_record(super::testing::A, 1600, 1200).identity.unwrap();
        cx.update(|_, cx| crate::faces::record(std::path::Path::new(super::testing::A), &identity, found, cx));
        cx.run_until_parked();
    }

    fn close_panel(cx: &mut gpui_kit::VisualTestContext) {
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_faces_block_sits_under_a_separator_and_its_button_reads_the_chosen_count(cx: &mut TestAppContext) {
        use crate::faces::FaceChoice;
        use crate::faces::choice::tests::face;

        let (_, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(Family::FaceRecovery, cx);
        open(Family::FaceRecovery, cx);
        // The body's 16px gap either side of the 1px separator, as under the upscale's tray.
        let between = bounds("faces-block", cx).top() - bounds("model-tray", cx).bottom();
        assert!((between - px(33.0)).abs() <= px(0.5), "the tray and the Faces block are {between:?} apart");
        assert!(select_faces("disabled", "Select faces (0)", cx), "the button was available before detection");

        let (first, second, large) = (face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0), face(300.0, 10.0, 700.0));
        record_faces(vec![first, second, large], cx);
        assert!(
            select_faces("enabled", "Select faces (2)", cx),
            "a large face was counted, or the button stayed off"
        );

        let skipped =
            FaceChoice::default().after(&[first, second, large], &[first, large].map(|f| f.bounding_box()).into());
        cx.update(|_, cx| {
            crate::faces::update(cx, |faces| {
                faces.set_choice(std::path::Path::new(super::testing::A), skipped.unwrap())
            })
        });
        cx.run_until_parked();
        assert!(select_faces("enabled", "Select faces (1)", cx));
    }

    #[gpui::test]
    fn the_button_is_unavailable_for_a_photograph_with_nobody_in_it(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);
        add(Family::FaceRecovery, cx);
        open(Family::FaceRecovery, cx);

        record_faces(Vec::new(), cx);

        assert!(select_faces("disabled", "Select faces (0)", cx));
    }

    #[gpui::test]
    fn opening_and_closing_a_face_recovery_writes_nothing_and_starts_no_run(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, cx) = shell(cx);
        add(Family::FaceRecovery, cx);
        record_faces(vec![face(10.0, 10.0, 50.0)], cx);
        let runs = scripted.run_count();
        let written = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let (list_written, faces_written) = (written.clone(), written.clone());
            cx.observe(&enhancements(cx), move |_, _| list_written.set(list_written.get() + 1)).detach();
            cx.observe(&crate::faces::faces(cx), move |_, _| faces_written.set(faces_written.get() + 1))
                .detach();
        });

        open(Family::FaceRecovery, cx);
        close_panel(cx);
        open(Family::FaceRecovery, cx);
        click("row-options-close", cx);

        assert_eq!(written.get(), 0, "opening or closing the panel wrote the list or the faces");
        assert_eq!(scripted.run_count(), runs, "opening or closing the panel started a run");
    }

    #[gpui::test]
    fn opening_the_panel_asks_for_the_faces_once_and_an_answer_enables_the_button(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, cx) = shell(cx);
        add(Family::FaceRecovery, cx);

        open(Family::FaceRecovery, cx);
        assert_eq!(scripted.detection_count(), 1, "opening the panel did not ask for the faces once");
        scripted.state().detections.borrow()[0]
            .path
            .ends_with("a.jpg")
            .then_some(())
            .expect("asked for the image");
        close_panel(cx);
        open(Family::FaceRecovery, cx);
        assert_eq!(scripted.detection_count(), 1, "a second opening asked while the first was in flight");

        scripted.answer_detection(Ok(vec![face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0)]));
        cx.run_until_parked();

        assert!(panel(cx).is_some(), "the answer closed the panel");
        assert!(select_faces("enabled", "Select faces (2)", cx), "the answer did not enable the button");
        close_panel(cx);
        open(Family::FaceRecovery, cx);
        assert_eq!(scripted.detection_count(), 1, "faces already known were asked for again");
    }

    #[gpui::test]
    fn a_new_framing_with_the_panel_open_asks_for_the_faces_of_the_framing_once(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;
        use crate::images::crop::tests::crop;

        let (scripted, cx) = shell(cx);
        add(Family::FaceRecovery, cx);
        open(Family::FaceRecovery, cx);
        scripted.answer_detection(Ok(vec![face(10.0, 10.0, 50.0)]));
        cx.run_until_parked();
        assert_eq!(scripted.detection_count(), 1);
        let framing = crop(100, 100, 800, 600, 9_000, false, false);

        let path = std::path::Path::new(super::testing::A);
        cx.update(|_, cx| crate::images::framings::set(path, Some(framing), cx));
        cx.run_until_parked();

        assert_eq!(scripted.detection_count(), 2, "a new framing under an open panel did not ask exactly once");
        let asked = scripted.state().detections.borrow().last().map(|asked| (asked.crop, asked.identity.clone()));
        let file = crate::images::test_record(super::testing::A, 1600, 1200).identity;
        assert_eq!(asked, Some((Some(framing), file.unwrap())), "the detection was not asked over the framing");
        assert!(
            select_faces("disabled", "Select faces (0)", cx),
            "the previous framing's faces were still offered"
        );
    }

    #[gpui::test]
    fn the_pickers_detection_of_a_masked_image_carries_its_removal(cx: &mut TestAppContext) {
        let (scripted, cx) = shell(cx);
        let path = std::path::Path::new(super::testing::A);
        let mut mask = opai::Mask::new(1600, 1200);
        for x in 0..1600 {
            mask.coverage_mut().put_pixel(x, 0, image::Luma([255]));
        }
        cx.update(|_, cx| crate::removal::store::set(path, mask, cx));
        cx.run_until_parked();
        let removal = cx.update(|_, cx| crate::removal::store::removal(path, cx)).expect("the mask was recorded");
        add(Family::FaceRecovery, cx);

        open(Family::FaceRecovery, cx);

        assert_eq!(scripted.detection_count(), 1);
        let asked = scripted.state().detections.borrow()[0].removal.clone();
        assert_eq!(asked, Some(removal), "the picker asked for faces in the photograph before its removal");
    }

    #[gpui::test]
    fn a_failed_picker_detection_leaves_the_button_off_and_raises_no_notice(cx: &mut TestAppContext) {
        let (scripted, cx) = shell(cx);
        add(Family::FaceRecovery, cx);
        open(Family::FaceRecovery, cx);

        scripted.answer_detection(Err("boom".into()));
        cx.run_until_parked();

        assert!(select_faces("disabled", "Select faces (0)", cx));
        assert!(cx.debug_bounds("face-detect-failed-notice").is_none(), "the picker's failure raised a notice");
        // Unknown still, so the next opening asks again.
        close_panel(cx);
        open(Family::FaceRecovery, cx);
        assert_eq!(scripted.detection_count(), 2);
    }

    #[gpui::test]
    fn an_answer_after_the_image_was_closed_records_nothing(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, cx) = shell(cx);
        add(Family::FaceRecovery, cx);
        open(Family::FaceRecovery, cx);
        cx.update(|_, cx| {
            crate::images::files::files(cx).update(cx, |files, cx| {
                files.close(std::path::Path::new(super::testing::A));
                cx.notify();
            })
        });
        cx.run_until_parked();

        scripted.answer_detection(Ok(vec![face(10.0, 10.0, 50.0)]));
        cx.run_until_parked();

        let known =
            cx.update(|_, cx| crate::faces::faces(cx).read(cx).get(std::path::Path::new(super::testing::A)).is_some());
        assert!(!known, "an answer for a closed image was recorded");
    }

    #[gpui::test]
    fn a_committed_amount_updates_the_line_with_the_panel_still_open_beside_its_row(cx: &mut TestAppContext) {
        let (scripted, cx) = shell(cx);
        cx.simulate_resize(gpui_kit::size(px(1280.0), px(1200.0)));
        add(Family::LightAdjustment, cx);
        let runs = scripted.run_count();
        open(Family::LightAdjustment, cx);
        // The close control, the tray's stop, the field, then the slider.
        for _ in 0..4 {
            crate::ui::test_tab(cx);
            cx.run_until_parked();
        }

        crate::ui::test_press("left", cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();

        assert_eq!(entry(Family::LightAdjustment, cx).info_in("en", None), "Paris, 45%, HD");
        assert_eq!(scripted.run_count(), runs + 1);
        let row = row(Family::LightAdjustment, cx);
        let panel = panel(cx).expect("committing an amount closed the panel");
        assert!((panel.top() - (row.top() + PANEL_ALIGN)).abs() <= px(0.5), "{panel:?} beside {row:?}");
        assert!((panel.right() - (row.left() - PANEL_GAP)).abs() <= px(0.5), "{panel:?} beside {row:?}");
    }
}
