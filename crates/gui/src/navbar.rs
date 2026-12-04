//! The strip across the top of the window, and on macOS the window's title bar.
//!
//! `gui_tauri`'s `Navbar.tsx`: 48px on `card` with a `border` bottom rule, 12px side padding and 86px on the left on
//! macOS, where the system's window controls are drawn over it. It moves the window, as the `data-tauri-drag-region` on
//! the Tauri header does. With no image open it holds the application's name, Settings, About and the version; with one
//! open it also reports which (`Navbar.tsx` and `NavbarDimensions.tsx`): its file name and the file options control
//! beside the application's name, and its dimensions on the right.

use std::time::Duration;

use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::{ActiveTheme, Icon, InteractiveElementExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::enhancements::{self, upscale_factor};
use crate::file_menu::{MenuAnchor, file_menu};
use crate::images::crop::Crop;
use crate::images::{Files, ImageRecord, files, framings};
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, ButtonSize, ButtonVariant, vertical_separator};

/// The strip's height: `h-12`.
pub const HEIGHT: Pixels = px(48.0);

/// The left padding that keeps the name clear of the window controls drawn over the strip on macOS: `pl-[86px]`, the
/// Wails app's value. Elsewhere the system keeps its own title bar and the strip has the ordinary `px-3`.
const LEFT_PADDING: Pixels = if cfg!(target_os = "macos") { px(86.0) } else { px(12.0) };

/// The gap between the dimensions block and the comparison under it: `sideOffset={20.5}`.
const CARD_GAP: Pixels = px(20.5);

/// The strip's place at the top of the window: the full width, [`HEIGHT`] tall. The shell draws [`Navbar`] as a cached
/// view in this place.
pub fn place() -> StyleRefinement {
    StyleRefinement::default().flex_none().w_full().h(HEIGHT)
}

/// What the Settings button asks of the shell, which owns the dialogs.
pub struct OpenSettings;

impl EventEmitter<OpenSettings> for Navbar {}

/// The navbar, which remembers whether a press on it may still become a window move.
pub struct Navbar {
    files: Entity<Files>,
    /// Set by a press that no child control took, and cleared by the release or by the move it starts. The pattern
    /// Kit's `TitleBar` uses, so a click on a control inside the strip never drags the window.
    should_move: bool,
    /// How many times it was drawn, for the test that the particle field redraws nothing around it.
    #[cfg(test)]
    pub(crate) renders: usize,
    _files: Subscription,
    /// An image's list decides the output size its dimensions report.
    _enhancements: Subscription,
    /// An image's framing decides the size its dimensions report.
    _framings: Subscription,
}

impl Navbar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe(&files, |_, _, cx| cx.notify());
        let enhancements_changed = cx.observe(&enhancements::enhancements(cx), |_, _, cx| cx.notify());
        let framings_changed = cx.observe(&framings::framings(cx), |_, _, cx| cx.notify());
        Self {
            files,
            should_move: false,
            #[cfg(test)]
            renders: 0,
            _files: subscription,
            _enhancements: enhancements_changed,
            _framings: framings_changed,
        }
    }
}

impl Render for Navbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let current = self.files.read(cx).current().cloned();
        // The dimensions trigger's width as last laid out, which places the comparison under its centre.
        let trigger_width = window.use_keyed_state("navbar-dimensions-width", cx, |_, _| px(0.0));
        let theme = cx.theme();
        let app = cx.app_theme();

        // Fills the place [`place`] gives it.
        div()
            .id("navbar")
            .size_full()
            .flex()
            .items_center()
            .gap_3()
            .pl(LEFT_PADDING)
            .pr_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(app.card)
            .text_color(theme.foreground)
            // Windows' hit test: the strip is a caption, so the system moves and maximizes the window by it.
            .window_control_area(WindowControlArea::Drag)
            // The system's title-bar double-click action (zoom, minimise or nothing, per System Settings).
            .when(cfg!(target_os = "macos"), |this| {
                this.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| this.should_move = !window.default_prevented()),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.should_move = false))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.should_move = false))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.should_move = false;
                } else if this.should_move {
                    this.should_move = false;
                    window.start_window_move();
                }
            }))
            // `font-medium text-base`.
            .child(div().font_weight(FontWeight::MEDIUM).text_base().line_height(rems(1.5)).child(crate::TITLE))
            .children(current.as_ref().map(|file| current_file(file, cx)))
            .child(div().flex_1())
            .children(current.as_ref().and_then(|file| {
                let scale = upscale_factor(enhancements::enhancements(cx).read(cx).get(&file.path));
                let crop = framings::get(&file.path, cx);
                dimensions(file, crop, scale, &trigger_width, cx)
            }))
            // Kit's button prevents the default on press, so pressing one never starts a window move. About is inert
            // until its dialog lands.
            .child(
                div().debug_selector(|| "navbar-settings".into()).child(
                    Button::new("navbar-settings")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("settings.title").to_string())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenSettings))),
                ),
            )
            .child(
                Button::new("navbar-about")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .label(t!("navbar.about").to_string()),
            )
            // `mr-2 font-mono text-xs text-foreground-faint`.
            .child(
                div()
                    .mr_2()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .line_height(rems(1.0))
                    .text_color(app.foreground_faint)
                    .child(t!("navbar.version", version = opai::version()).to_string()),
            )
    }
}

/// The current image's name and its file options control: `ml-2 flex h-6 items-center gap-1.5`, after a separator.
///
/// The name only, with no folders: the navbar answers "which photograph am I looking at", and a deep path would push
/// Settings off the window. The control opens the file options menu on the current image.
fn current_file(file: &ImageRecord, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let name = file.name();

    div()
        .debug_selector(|| "navbar-file".into())
        .ml_2()
        .flex()
        .h_6()
        .items_center()
        .gap(px(6.0))
        .child(vertical_separator(px(20.0), cx).mr_2())
        .child(
            div()
                .debug_selector(|| "navbar-file-name".into())
                .text_xs()
                .line_height(rems(1.0))
                .text_color(theme.muted_foreground)
                .child(name.clone()),
        )
        // `ml-2` on top of the row's gap, which sets the control further off the name than the name is off the rule.
        .child(
            div()
                .debug_selector(|| "navbar-file-options".into())
                .ml_2()
                .child(file_menu("navbar-file-options", file, MenuAnchor::Navbar).color(theme.muted_foreground)),
        )
}

/// A dimension as the block draws it: `font-mono text-[12px]/[16px] text-muted-foreground`.
fn mono_value(text: String, font: SharedString, color: Hsla) -> Div {
    div().font_family(font).text_size(px(12.0)).line_height(px(16.0)).text_color(color).child(text)
}

/// `width x height`, as `gui_tauri`'s `formatDimensions` spells it.
fn format_dimensions((width, height): (u32, u32)) -> String {
    format!("{width} x {height}")
}

/// The size `dimensions` comes out at once its list enlarges it by `scale`: each edge rounded, as `gui_tauri` rounds
/// it.
fn output_dimensions((width, height): (u32, u32), scale: f64) -> (u32, u32) {
    let enlarge = |edge: u32| (f64::from(edge) * scale).round() as u32;
    (enlarge(width), enlarge(height))
}

/// The size what is worked on starts at: the framing's where the photograph has one, the `file`'s own otherwise.
fn framed_size(file: (u32, u32), crop: Option<Crop>) -> (u32, u32) {
    crop.map_or(file, |crop| (crop.width(), crop.height()))
}

/// What the block reports: the size the user is working towards, so the output's where the list enlarges the
/// photograph, and otherwise the framing's, falling back to the `file`'s own.
fn reported_dimensions(file: (u32, u32), crop: Option<Crop>, scale: f64) -> (u32, u32) {
    let framed = framed_size(file, crop);
    if scale > 1.0 { output_dimensions(framed, scale) } else { framed }
}

/// The sizes the comparison lists, in order, as (label key, dimensions): the file's own, the framing's only where one
/// is set (with none the two are one number), and the output's, which the list's upscale enlarges the framing by.
fn compared_dimensions(file: (u32, u32), crop: Option<Crop>, scale: f64) -> Vec<(&'static str, (u32, u32))> {
    let framed = framed_size(file, crop);
    let mut rows = vec![("navbar.dimensions.original", file)];
    if crop.is_some() {
        rows.push(("navbar.dimensions.cropped", framed));
    }
    rows.push(("navbar.dimensions.output", output_dimensions(framed, scale)));
    rows
}

/// What the current image measures, and on hover the file's own size against the framing's and the output's, which its
/// list's upscale enlarges by `scale`. Absent for a file whose header could not be read: a block reading nothing is a
/// worse answer than none, and such a file cannot be framed.
fn dimensions(
    file: &ImageRecord,
    crop: Option<Crop>,
    scale: f64,
    trigger_width: &Entity<Pixels>,
    cx: &App,
) -> Option<impl IntoElement> {
    let dimensions = file.dimensions?;
    // Each row's value is findable by its key's last word (`navbar-dimensions-cropped`), for the tests.
    let compared: Vec<(String, String, String)> = compared_dimensions(dimensions, crop, scale)
        .into_iter()
        .map(|(key, size)| {
            let selector = format!("navbar-dimensions-{}", key.rsplit('.').next().unwrap_or(key));
            (t!(key).to_string(), format_dimensions(size), selector)
        })
        .collect();
    let reported = format_dimensions(reported_dimensions(dimensions, crop, scale));
    let theme = cx.theme();
    let (muted, mono) = (theme.muted_foreground, theme.mono_font_family.clone());
    let hover = theme.accent.opacity(0.5);

    let row = {
        let mono = mono.clone();
        move |label: String, text: String, selector: String| {
            let (cell_selector, text_selector) = (format!("{selector}-label"), format!("{selector}-label-text"));
            [
                // `minmax(56px,auto)`: the label column is as wide as its widest label, never under 56px. The text is
                // its own element so the tests can measure it apart from the cell, which stretches to the column.
                div()
                    .min_w(px(56.0))
                    .flex()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .child(div().child(label).debug_selector(move || text_selector))
                    .debug_selector(move || cell_selector)
                    .into_any_element(),
                mono_value(text, mono.clone(), muted).debug_selector(move || selector).into_any_element(),
            ]
        }
    };

    let trigger = div()
        .id("navbar-dimensions-trigger")
        .debug_selector(|| "navbar-dimensions".into())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .rounded_md()
        .px_3()
        .py(px(2.0))
        .hover(move |style| style.bg(hover))
        .child(div().text_size(TEXT_13).line_height(px(16.0)).child(t!("navbar.dimensions.title").to_string()))
        .child(mono_value(reported, mono, muted))
        // Measures the trigger, whose width follows the language and the numbers.
        .child({
            let trigger_width = trigger_width.clone();
            canvas(
                move |bounds, _, cx| {
                    if *trigger_width.read(cx) != bounds.size.width {
                        trigger_width.update(cx, |width, cx| {
                            *width = bounds.size.width;
                            cx.notify();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        });

    // `gui_tauri` anchors the panel's top-right corner to a point at the middle of the trigger's bottom edge, 20.5px
    // clear of it. Kit anchors the card's top-right corner to the trigger's bottom-right and sets it 4px down with a
    // relative `top`, so the card is moved there: left by half the trigger's width, down to the 20.5px gap.
    let card = HoverCard::new("navbar-dimensions-card")
        .anchor(Anchor::TopRight)
        .open_delay(Duration::ZERO)
        .close_delay(Duration::ZERO)
        .top(CARD_GAP)
        .right(*trigger_width.read(cx) / 2.0)
        .p_4()
        .trigger(trigger)
        .content(move |_, _, _| {
            div()
                .debug_selector(|| "navbar-dimensions-card".into())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(Icon::default().path(icon::MAXIMIZE_2).size(px(16.0)))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(TEXT_13)
                                .line_height(px(16.0))
                                .child(t!("navbar.dimensions.title").to_string()),
                        ),
                )
                // `grid-cols-[minmax(56px,auto)_auto] gap-x-3 gap-y-2`. Content-sized columns: `grid_cols(2)` is
                // `repeat(2, minmax(0, 1fr))`, which makes the label column as wide as the widest value.
                .child(
                    div().mt_2().ml_7().grid().grid_cols_max_content(2).gap_x_3().gap_y_2().children(
                        compared
                            .iter()
                            .flat_map(|(label, size, selector)| row(label.clone(), size.clone(), selector.clone())),
                    ),
                )
        });

    // The separator is inside, so the whole block is absent together.
    Some(div().flex().h_8().items_center().gap_3().child(card).child(vertical_separator(px(20.0), cx)))
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{TestAppContext, VisualTestContext, px};

    use super::{compared_dimensions, format_dimensions, output_dimensions, reported_dimensions};
    use crate::app::test_frame;
    use crate::images::{ImageRecord, test_admit, test_record};

    fn drawn(cx: &mut VisualTestContext) -> [bool; 2] {
        [cx.debug_bounds("navbar-file").is_some(), cx.debug_bounds("navbar-dimensions").is_some()]
    }

    #[gpui::test]
    fn nothing_about_an_image_is_drawn_with_none_open(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);

        assert_eq!(drawn(cx), [false, false]);
    }

    #[gpui::test]
    fn an_open_image_is_reported_by_name_and_dimensions(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/Users/someone/Pictures/2026/Holidays/Lisbon/IMG_0042.HEIC", 4032, 3024)], cx);

        assert_eq!(drawn(cx), [true, true]);
        // The name only: the folders would push Settings off the window.
        let name = cx.debug_bounds("navbar-file-name").expect("the name is drawn");
        let gap = cx.debug_bounds("navbar-dimensions").unwrap().left() - name.right();
        assert!(gap > gpui_kit::px(0.0), "the name runs into the dimensions");
        assert_eq!(test_record("/a/b/c/IMG_0042.HEIC", 1, 1).name(), "IMG_0042.HEIC");
    }

    #[gpui::test]
    fn an_image_with_no_readable_header_has_a_name_and_no_dimensions(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(vec![ImageRecord { dimensions: None, ..test_record("/photos/broken.jpg", 1, 1) }], cx);

        assert_eq!(drawn(cx), [true, false]);
    }

    #[gpui::test]
    fn the_comparison_hangs_from_the_middle_of_the_dimensions_block(cx: &mut TestAppContext) {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 640, 640)], cx);
        let trigger = cx.debug_bounds("navbar-dimensions").expect("the block is drawn");

        cx.simulate_mouse_move(trigger.center(), None, Default::default());
        cx.run_until_parked();
        let card = cx.debug_bounds("navbar-dimensions-card").expect("resting on the block opens the comparison");

        // The content sits inside the card's 16px padding (Kit draws the card's edge as a shadow ring, not a border).
        let (right, top) = (card.right() + px(16.0), card.top() - px(16.0));
        assert!(
            (right - trigger.center().x).abs() <= px(0.5),
            "the card's right edge is not under the block's middle"
        );
        assert!((top - trigger.bottom() - px(20.5)).abs() <= px(0.5), "the card is not 20.5px under the block");
    }

    #[test]
    fn an_upscale_reports_the_enlarged_size_and_nothing_else_does() {
        assert_eq!(reported_dimensions((640, 640), None, 4.0), (2560, 2560));
        assert_eq!(reported_dimensions((1001, 667), None, 1.5), (1502, 1001), "each edge is rounded");
        assert_eq!(reported_dimensions((640, 640), None, 1.0), (640, 640));
        // The comparison's output row follows the scale even at 1x.
        assert_eq!(output_dimensions((640, 480), 1.0), (640, 480));
    }

    #[test]
    fn a_framing_reports_its_own_size_and_an_upscale_enlarges_it() {
        use crate::images::crop::tests::crop;

        let framing = Some(crop(100, 50, 1200, 800, 3_000, true, false));

        assert_eq!(reported_dimensions((4000, 3000), framing, 1.0), (1200, 800), "a framed image reported the file");
        assert_eq!(reported_dimensions((4000, 3000), framing, 2.0), (2400, 1600), "the upscale did not enlarge it");
        assert_eq!(
            reported_dimensions((4000, 3000), framing, 0.5),
            (1200, 800),
            "a reduction is not what is reported"
        );
    }

    #[test]
    fn the_comparison_lists_the_framing_only_where_one_is_set() {
        use crate::images::crop::tests::crop;

        assert_eq!(
            compared_dimensions((4000, 3000), None, 2.0),
            [("navbar.dimensions.original", (4000, 3000)), ("navbar.dimensions.output", (8000, 6000))]
        );
        assert_eq!(
            compared_dimensions((4000, 3000), Some(crop(0, 0, 1200, 800, 0, true, false)), 2.0),
            [
                ("navbar.dimensions.original", (4000, 3000)),
                ("navbar.dimensions.cropped", (1200, 800)),
                ("navbar.dimensions.output", (2400, 1600)),
            ]
        );
    }

    /// Rests the pointer on the dimensions block and answers which of the comparison's rows are drawn.
    fn compared_rows(cx: &mut VisualTestContext) -> [bool; 3] {
        let trigger = cx.debug_bounds("navbar-dimensions").expect("the block is drawn");
        cx.simulate_mouse_move(trigger.center(), None, Default::default());
        cx.run_until_parked();
        ["navbar-dimensions-original", "navbar-dimensions-cropped", "navbar-dimensions-output"]
            .map(|selector| cx.debug_bounds(selector).is_some())
    }

    #[gpui::test]
    fn a_framed_image_reports_the_framing_and_compares_three_sizes(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;
        use crate::images::framings;

        let (_, cx) = test_frame(cx);
        let record = test_record("/photos/a.jpg", 4000, 3000);
        test_admit(vec![record.clone()], cx);
        assert_eq!(compared_rows(cx), [true, false, true], "an unframed image compared other than two sizes");
        cx.simulate_mouse_move(gpui_kit::point(px(1.0), px(400.0)), None, Default::default());
        cx.run_until_parked();

        cx.update(|_, cx| framings::set(&record.path, Some(crop(0, 0, 1200, 800, 0, true, false)), cx));
        cx.run_until_parked();

        assert_eq!(compared_rows(cx), [true, true, true], "a framed image did not compare three sizes");
    }

    #[gpui::test]
    fn each_label_sits_12px_from_its_value(cx: &mut TestAppContext) {
        use crate::images::crop::tests::crop;
        use crate::images::framings;

        let (_, cx) = test_frame(cx);
        let record = test_record("/photos/a.jpg", 4000, 3000);
        test_admit(vec![record.clone()], cx);
        cx.update(|_, cx| framings::set(&record.path, Some(crop(0, 0, 1200, 800, 0, true, false)), cx));
        cx.run_until_parked();
        assert_eq!(compared_rows(cx), [true, true, true]);

        // (label cell, label text, value) selectors, per row.
        let rows = [
            (
                "navbar-dimensions-original-label",
                "navbar-dimensions-original-label-text",
                "navbar-dimensions-original",
            ),
            (
                "navbar-dimensions-cropped-label",
                "navbar-dimensions-cropped-label-text",
                "navbar-dimensions-cropped",
            ),
            (
                "navbar-dimensions-output-label",
                "navbar-dimensions-output-label-text",
                "navbar-dimensions-output",
            ),
        ]
        .map(|(cell, text, value)| {
            let mut found = |selector| cx.debug_bounds(selector).expect("a label or value is not drawn");
            (found(cell), found(text), found(value))
        });
        // The label column is as wide as its widest label and never under 56px, not as wide as the values.
        let widest = rows
            .iter()
            .map(|(_, text, _)| text.size.width)
            .fold(px(56.0), |widest, width| widest.max(width));
        for (cell, _, value) in rows {
            assert!(
                (cell.size.width - widest).abs() <= px(0.5),
                "the label column is {:?}, not {widest:?}",
                cell.size.width
            );
            let gap = value.left() - cell.right();
            assert!((gap - px(12.0)).abs() <= px(0.5), "a label is {gap:?} from its value, not 12px");
        }
    }

    #[test]
    fn dimensions_are_spelled_as_gui_tauri_spells_them() {
        assert_eq!(format_dimensions((4032, 3024)), "4032 x 3024");
    }
}
