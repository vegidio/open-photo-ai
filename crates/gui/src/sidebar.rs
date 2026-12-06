//! The panel on the right: the miniature, Autopilot, the enhancement list and Export.
//!
//! With no image open it reports that there is no preview, offers Autopilot - the one control that works with nothing
//! open - and shows Add enhancement and Export, unavailable. With one open, the miniature draws it, Add enhancement
//! offers its menu, and the current image's enhancement list is drawn under it.

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use crate::assets::icon;
use crate::autopilot;
use crate::enhancements::{self, menu::AddEnhancement, row};
use crate::export::OpenExport;
use crate::i18n::t_plural;
use crate::images::showing::{Showing, fit_inside};
use crate::images::views::{self, Viewport};
use crate::images::{Files, files, framings};
use crate::settings;
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, ButtonSize, ButtonVariant, Switch};

/// The panel's width.
pub const WIDTH: Pixels = px(256.0);

/// The panel's place at the window's right: [`WIDTH`] wide, the full height of the row it ends. The shell draws
/// [`Sidebar`] as a cached view in this place.
pub fn place() -> StyleRefinement {
    StyleRefinement::default().flex_none().w(WIDTH)
}

/// The miniature area's height.
const MINIATURE_HEIGHT: Pixels = px(144.0);

/// The Export button's opacity while disabled.
const EXPORT_DISABLED_OPACITY: f32 = 0.35;

/// Which of the sidebar's controls are disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Availability {
    /// Unavailable until an image is open.
    add_enhancement: bool,
    /// Unavailable until an image is picked, which it asks of the drawer, not of whether one is open.
    export: bool,
}

impl Availability {
    fn new(has_image: bool, picked: usize) -> Self {
        Self { add_enhancement: !has_image, export: picked == 0 }
    }
}

/// The sidebar. An entity because it observes the settings, which any writer may change, and the open images, and holds
/// the miniature it draws.
pub struct Sidebar {
    files: Entity<Files>,
    miniature: Entity<Miniature>,
    /// How many times it was drawn, for the test that the particle field redraws nothing around it.
    #[cfg(test)]
    pub(crate) renders: usize,
    _settings: Subscription,
    _files: Subscription,
    _enhancements: Subscription,
    /// Faces found or chosen change a face recovery's info line and its panel's button.
    _faces: Subscription,
    /// The Object Removal row follows the image's mask.
    _masks: Subscription,
    /// An analysis starting or ending swaps the analysing row and the list.
    _autopilot: Subscription,
    /// A result landing or let go changes which rows are marked skipped.
    _run: Option<Subscription>,
    /// The held result the rows were last drawn against: its identity and its tile report. The run notifies on every
    /// progress report, and only a change of this redraws the list.
    held_seen: Option<(String, Vec<Option<opai::TileCount>>)>,
}

impl EventEmitter<OpenExport> for Sidebar {}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe(&files, |_, _, cx| cx.notify());
        // Every list edit redraws the rows; only this view draws them.
        let enhancements_changed = cx.observe(&enhancements::enhancements(cx), |_, _, cx| cx.notify());
        let faces_changed = cx.observe(&crate::faces::faces(cx), |_, _, cx| cx.notify());
        // A mask applied or discarded adds or takes away the Object Removal row.
        let masks_changed = cx.observe(&crate::removal::store::masks(cx), |_, _, cx| cx.notify());
        let autopilot_changed = cx.observe(&autopilot::autopilot(cx), |_, _, cx| cx.notify());
        let run_changed = enhancements::run::try_run(cx).map(|run| {
            cx.observe(&run, |this: &mut Self, run, cx| {
                let held = run.read(cx).held().map(|held| (held.picture.identity().to_string(), held.tiles.clone()));
                if held != this.held_seen {
                    this.held_seen = held;
                    cx.notify();
                }
            })
        });
        Self {
            files,
            miniature: cx.new(|cx| Miniature::new(window, cx)),
            #[cfg(test)]
            renders: 0,
            _settings: settings::observe(cx),
            _files: subscription,
            _enhancements: enhancements_changed,
            _faces: faces_changed,
            _masks: masks_changed,
            _autopilot: autopilot_changed,
            _run: run_changed,
            held_seen: None,
        }
    }
}

/// The sidebar's miniature: the current image whole and in proportion, or the words saying there is nothing to show,
/// and the outline of the part the canvas shows. A view of its own, so a pan or a zoom, which moves the outline every
/// frame, redraws only this.
pub struct Miniature {
    files: Entity<Files>,
    showing: Showing,
    /// What the canvas last reported it shows, which the miniature outlines.
    viewport: Option<Viewport>,
    /// The window's scale factor when the miniature was last asked for, which its bound is in.
    scale: f32,
    _files: Subscription,
    _views: Subscription,
    _framings: Subscription,
}

impl Miniature {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = files::files(cx);
        let subscription = cx.observe_in(&files, window, |this, _, window, cx| {
            this.follow(window.scale_factor(), cx);
            cx.notify();
        });
        let views = views::views(cx);
        // Only the reported viewport is drawn here, so a change of anything else in the views draws nothing.
        let views_changed = cx.observe(&views, |this: &mut Self, views, cx| {
            let viewport = views.read(cx).viewport();
            if this.viewport.as_ref() != viewport {
                this.viewport = viewport.cloned();
                cx.notify();
            }
        });
        // The miniature draws the framed photograph, so a new framing is a new rendition at its shape.
        let framings_changed = cx.observe_in(&framings::framings(cx), window, |this, _, window, cx| {
            this.follow(window.scale_factor(), cx);
            cx.notify();
        });
        Self {
            files,
            showing: Showing::default(),
            viewport: views.read(cx).viewport().cloned(),
            scale: window.scale_factor(),
            _files: subscription,
            _views: views_changed,
            _framings: framings_changed,
        }
    }

    /// Asks for the current image at the miniature's size: the area's longest edge in device pixels.
    fn follow(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.scale = scale;
        let record = self.files.read(cx).current().cloned();
        let bound = (f32::from(WIDTH.max(MINIATURE_HEIGHT)) * scale).ceil() as u32;
        let crop = record.as_ref().and_then(|record| framings::get(&record.path, cx));
        self.showing.follow(record.as_ref(), crop, bound, |this: &mut Self| &mut this.showing, cx);
    }
}

impl Render for Miniature {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A window moved to a display of another density asks for the miniature again, at the new one's pixels.
        if window.scale_factor() != self.scale {
            self.follow(window.scale_factor(), cx);
        }
        let has_image = self.files.read(cx).has_images();
        let theme = cx.theme();
        let app = cx.app_theme();

        // A file whose pixels cannot be drawn shows neither.
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(MINIATURE_HEIGHT)
            .border_b_1()
            .border_color(theme.border)
            .map(|this| match (has_image, self.showing.shown()) {
                (true, Some(shown)) => {
                    // At most the area less its rules, and a photograph smaller
                    // than that drawn at its own size rather than enlarged.
                    let area = (f32::from(WIDTH) - 1.0, f32::from(MINIATURE_HEIGHT) - 1.0);
                    let (width, height) = fit_inside(area, shown.dimensions, false);
                    // The part the canvas is showing, a 2px white box: the whole
                    // miniature when fitted. Only while the canvas reports the photograph drawn here, not one
                    // it still shows while this one decodes.
                    let outline = self
                        .viewport
                        .as_ref()
                        .filter(|viewport| viewport.path == shown.path)
                        .map(|viewport| viewport.bounds);
                    this.child(
                        div()
                            .relative()
                            .w(px(width))
                            .h(px(height))
                            .child(
                                img(ImageSource::Render(shown.image.clone()))
                                    .debug_selector(|| "sidebar-miniature".into())
                                    .size_full(),
                            )
                            // Box-sized, as GPUI's borders are, and taking no presses.
                            .children(outline.map(|bounds| {
                                div()
                                    .debug_selector(|| "sidebar-viewport".into())
                                    .absolute()
                                    .left(px(width * bounds.origin.x))
                                    .top(px(height * bounds.origin.y))
                                    .w(px(width * bounds.size.width))
                                    .h(px(height * bounds.size.height))
                                    .border_2()
                                    .border_color(white())
                            })),
                    )
                    .child(crop_button(shown.path.clone(), cx))
                }
                (true, None) => this,
                (false, _) => this.child(
                    div()
                        .debug_selector(|| "sidebar-no-preview".into())
                        .px_6()
                        .text_center()
                        .text_size(TEXT_13)
                        .text_color(app.foreground_faint)
                        .child(t!("sidebar.noPreview").to_string()),
                ),
            })
    }
}

/// The way in to Crop/Rotate: an `outline icon-sm` button on `secondary`, over the area's lower right-hand corner rather
/// than the miniature's, so a wide photograph's does not float a third of the way up the panel.
///
/// Drawn only with the miniature: `gui-shell`'s one control acting on an image that is hidden rather than disabled
/// without one, since this area is not a control strip but a sentence saying there is no preview.
fn crop_button(path: std::path::PathBuf, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    div().absolute().right_3().bottom_3().debug_selector(|| "sidebar-crop".into()).child(
        Button::new("sidebar-crop")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::IconSm)
            .accessibility_label(t!("crop.open").to_string())
            .icon(Icon::default().path(icon::CROP).size(px(18.0)))
            .border_color(theme.input)
            .bg(theme.secondary)
            .on_click(move |_, _, cx| crate::crop::open(&path, cx)),
    )
}

/// Turns Autopilot to `on`. Written through the settings, which persist it in the background and re-render this view.
fn set_autopilot(on: bool, cx: &mut App) {
    settings::update(cx, |settings| settings.autopilot = on);
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let (has_image, picked, current) = {
            let files = self.files.read(cx);
            (files.has_images(), files.picked_count(), files.current().map(|record| record.path.clone()))
        };
        // While the current photograph is analysed, the row stands in place of its list, hiding an entry added by hand
        // meanwhile until the analysis ends, as design screen 04 does.
        let list = current.as_deref().and_then(|path| {
            if autopilot::is_analysing(path, cx) {
                Some(autopilot::row(cx).into_any_element())
            } else {
                row::list(path, cx).map(IntoElement::into_any_element)
            }
        });
        let theme = cx.theme();
        let app = cx.app_theme();
        let autopilot = settings::get(cx).autopilot;
        let disabled = Availability::new(has_image, picked);
        let this = cx.entity().downgrade();

        // Fills the place [`place`] gives it.
        div()
            .size_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.border)
            .bg(app.card)
            .child(self.miniature.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .p_6()
                    // The words are part of the switch's hit area.
                    .child(
                        div()
                            .id("autopilot")
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(move |_, _, cx| set_autopilot(!autopilot, cx))
                            .child(
                                div()
                                    .text_size(TEXT_13)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(app.success_bright)
                                    .child(t!("sidebar.autopilot").to_string()),
                            )
                            .child(
                                div().debug_selector(|| "autopilot-switch".into()).child(
                                    Switch::new("autopilot-switch")
                                        .checked(autopilot)
                                        .on_color(theme.success)
                                        .label(t!("sidebar.autopilot").to_string())
                                        .on_change(|on, _, cx| set_autopilot(*on, cx)),
                                ),
                            ),
                    )
                    .child(AddEnhancement::new("add-enhancement").disabled(disabled.add_enhancement)),
            )
            .children(list)
            .child(div().flex_1())
            // The plural form for what is picked, and the singular with nothing picked, as the empty window's design
            // draws it.
            .child(
                div().flex_none().w_full().debug_selector(|| "sidebar-export".into()).child(
                    Button::new("export")
                        .variant(ButtonVariant::Secondary)
                        .h_12()
                        .w_full()
                        .flex_none()
                        .rounded_none()
                        .border_t_1()
                        .border_color(theme.border)
                        .font_weight(FontWeight::NORMAL)
                        .icon(Icon::default().path(icon::UPLOAD).size(px(18.0)).text_color(theme.primary))
                        .label(t_plural("sidebar.exportImage", picked.max(1)))
                        .disabled(disabled.export)
                        .disabled_opacity(EXPORT_DISABLED_OPACITY)
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |_, cx| cx.emit(OpenExport));
                        }),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, px};

    use super::{Availability, Sidebar};
    use crate::images::{test_admit, test_record};
    use crate::settings;

    fn sidebar(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx);
        });
        let (_, cx) = cx.add_window_view(Sidebar::new);
        cx.run_until_parked();
        cx
    }

    fn autopilot(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| settings::get(cx).autopilot)
    }

    fn click_switch(cx: &mut VisualTestContext) {
        let switch = cx.debug_bounds("autopilot-switch").expect("the Autopilot switch is drawn");
        cx.simulate_click(switch.center(), Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_switch_toggles_autopilot(cx: &mut TestAppContext) {
        let cx = sidebar(cx);
        assert!(autopilot(cx), "Autopilot is on by default");

        click_switch(cx);
        assert!(!autopilot(cx));

        click_switch(cx);
        assert!(autopilot(cx));
    }

    #[gpui::test]
    fn the_miniature_replaces_the_words_and_follows_the_current_image(cx: &mut TestAppContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        assert!(cx.debug_bounds("sidebar-no-preview").is_some());
        assert!(cx.debug_bounds("sidebar-miniature").is_none());

        let wide = test_record("/photos/wide.jpg", 3000, 1000);
        test_admit(vec![wide.clone()], cx);
        assert!(cx.debug_bounds("sidebar-no-preview").is_none(), "the words outlived the first image");
        scripted.land(wide.identity.as_deref().unwrap(), Some((512, 171)));
        cx.run_until_parked();
        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        // Whole and in proportion in the 255 x 143 area inside the sidebar's rules.
        assert_eq!((miniature.size.width, miniature.size.height.round()), (px(255.0), px(85.0)));

        let tall = test_record("/photos/tall.jpg", 1000, 3000);
        test_admit(vec![tall.clone()], cx);
        scripted.land(tall.identity.as_deref().unwrap(), Some((171, 512)));
        cx.run_until_parked();
        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        assert_eq!(miniature.size.height, px(143.0), "the miniature did not follow the current image");
    }

    #[gpui::test]
    fn a_small_photograph_is_not_enlarged_in_the_miniature(cx: &mut TestAppContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        let small = test_record("/photos/icon.png", 64, 48);
        test_admit(vec![small.clone()], cx);
        scripted.land(small.identity.as_deref().unwrap(), Some((64, 48)));
        cx.run_until_parked();

        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        assert_eq!((miniature.size.width, miniature.size.height), (px(64.0), px(48.0)));
    }

    #[gpui::test]
    fn the_first_open_picks_a_file_so_export_is_enabled(cx: &mut TestAppContext) {
        let (_, cx) = crate::app::test_frame(cx);
        let export = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let files = crate::images::files::files(cx);
                let files = files.read(cx);
                Availability::new(files.has_images(), files.picked_count())
            })
        };
        assert_eq!(export(cx), Availability { add_enhancement: true, export: true });

        test_admit(vec![test_record("/photos/a.jpg", 4, 3), test_record("/photos/b.jpg", 4, 3)], cx);

        assert_eq!(export(cx), Availability { add_enhancement: false, export: false });
    }

    #[test]
    fn with_no_image_add_enhancement_and_export_are_disabled() {
        assert_eq!(Availability::new(false, 0), Availability { add_enhancement: true, export: true });
        assert_eq!(Availability::new(true, 1), Availability { add_enhancement: false, export: false });
    }

    // ── The outline ─────────────────────────────────────────────────────────────────────────────────────────────────

    use crate::images::views::{self, View};
    use crate::preview::PreviewMode;

    fn set_view(path: &str, scale: f32, x: f32, y: f32, cx: &mut VisualTestContext) {
        let view = View { scale, centre: gpui_kit::point(x, y) };
        cx.update(|_, cx| views::update(cx, |views| views.set(std::path::Path::new(path), view)));
        cx.run_until_parked();
    }

    /// Asserts the outline is at `expected` (left, top, width, height) fractions of the miniature, to the half pixel
    /// layout snaps to.
    #[track_caller]
    fn assert_outline(expected: (f32, f32, f32, f32), cx: &mut VisualTestContext) {
        let miniature = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        let outline = cx.debug_bounds("sidebar-viewport").expect("the outline is drawn");
        let (width, height) = (miniature.size.width, miniature.size.height);
        let expected = (
            miniature.left() + width * expected.0,
            miniature.top() + height * expected.1,
            width * expected.2,
            height * expected.3,
        );
        let actual = (outline.left(), outline.top(), outline.size.width, outline.size.height);
        let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() <= px(0.5);
        assert!(
            near(actual.0, expected.0)
                && near(actual.1, expected.1)
                && near(actual.2, expected.2)
                && near(actual.3, expected.3),
            "the outline is {actual:?}, expected {expected:?}"
        );
    }

    #[gpui::test]
    fn the_outline_surrounds_the_miniature_when_fitted_and_follows_the_view(cx: &mut TestAppContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        let [wide, other] = [test_record("/photos/wide.jpg", 3000, 1000), test_record("/photos/other.jpg", 2000, 2000)];
        test_admit(vec![wide.clone(), other.clone()], cx);
        scripted.land(wide.identity.as_deref().unwrap(), Some((512, 171)));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("sidebar-viewport"),
            cx.debug_bounds("sidebar-miniature"),
            "the fitted outline is not the miniature"
        );

        // Side by side, the 509px pane draws the photograph 1018 wide at 2x: the middle half across, all of it down.
        set_view("/photos/wide.jpg", 2.0, 0.5, 0.5, cx);
        assert_outline((0.25, 0.0, 0.5, 1.0), cx);

        // A pan.
        set_view("/photos/wide.jpg", 2.0, 0.6, 0.5, cx);
        assert_outline((0.35, 0.0, 0.5, 1.0), cx);

        // A change of comparison: Full's 1020 x 620 pane draws it 2040 x 680 at 2x, so it overflows down as well.
        cx.update(|_, cx| crate::settings::update(cx, |settings| settings.preview_mode = PreviewMode::Full));
        cx.run_until_parked();
        let down = 620.0 / 680.0;
        assert_outline((0.35, (1.0 - down) / 2.0, 0.5, down), cx);
        assert_eq!(
            cx.update(|_, cx| views::views(cx).read(cx).get(std::path::Path::new("/photos/wide.jpg")).centre.x),
            0.6
        );

        // A change of image: the other one is fitted.
        cx.update(|_, cx| {
            crate::images::files::files(cx).update(cx, |files, cx| {
                files.set_current(1);
                cx.notify();
            })
        });
        scripted.land(other.identity.as_deref().unwrap(), Some((512, 512)));
        cx.run_until_parked();
        assert_outline((0.0, 0.0, 1.0, 1.0), cx);
    }

    // ── The analysing row ───────────────────────────────────────────────────────────────────────────────────────────

    use std::path::Path;

    use opai::{Family, Suggestion};

    use crate::images::backend::scripted::{Scripted, suggests};

    const A: &str = "/photos/a.jpg";
    const B: &str = "/photos/b.jpg";

    /// The shell with analyses held, and `paths` open, the first current and being analysed.
    fn analysing<'a>(paths: &[&str], cx: &'a mut TestAppContext) -> (Scripted, &'a mut VisualTestContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        scripted.hold_suggestions();
        test_admit(paths.iter().map(|path| test_record(path, 4000, 3000)).collect(), cx);
        (scripted, cx)
    }

    fn drawn(cx: &mut VisualTestContext) -> (bool, bool) {
        (cx.debug_bounds("autopilot-analysing").is_some(), cx.debug_bounds("enhancement-list").is_some())
    }

    fn add_by_hand(path: &str, family: Family, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            let entry = crate::enhancements::new_enhancement(
                family,
                &test_record(path, 4000, 3000),
                &settings::Settings::default(),
            )
            .unwrap();
            crate::enhancements::update(cx, |list| list.add(Path::new(path), entry).unwrap());
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_row_stands_in_place_of_the_list_and_the_answer_replaces_it(cx: &mut TestAppContext) {
        let (scripted, cx) = analysing(&[A], cx);
        assert_eq!(drawn(cx), (true, false), "the row is not drawn alone");
        let row = cx.debug_bounds("autopilot-analysing").expect("the row is drawn");
        let add = cx.debug_bounds("add-enhancement").expect("Add enhancement is drawn");
        assert!(row.top() >= add.bottom(), "the row is not under Add enhancement");

        scripted.answer_suggest(suggests([Suggestion::Denoise]));
        cx.run_until_parked();

        assert_eq!(drawn(cx), (false, true), "the suggested list did not replace the row");
    }

    #[gpui::test]
    fn the_row_belongs_to_its_photograph(cx: &mut TestAppContext) {
        let (_, cx) = analysing(&[A, B], cx);
        add_by_hand(B, Family::Sharpen, cx);

        cx.update(|_, cx| {
            crate::images::files::files(cx).update(cx, |files, cx| {
                files.set_current(1);
                cx.notify();
            })
        });
        cx.run_until_parked();

        assert_eq!(drawn(cx), (false, true), "another photograph showed the analysing row");
    }

    #[gpui::test]
    fn an_entry_added_by_hand_is_hidden_during_the_analysis_and_shown_after(cx: &mut TestAppContext) {
        let (scripted, cx) = analysing(&[A], cx);
        assert!(!add_enhancement_disabled(cx), "Add enhancement is unavailable during the analysis");

        add_by_hand(A, Family::Sharpen, cx);
        assert_eq!(drawn(cx), (true, false), "a hand-added entry showed during the analysis");

        scripted.answer_suggest(suggests([]));
        cx.run_until_parked();
        assert_eq!(drawn(cx), (false, true));
        let list = cx.update(|_, cx| crate::enhancements::enhancements(cx).read(cx).get(Path::new(A)).to_vec());
        assert_eq!(list.iter().map(|entry| entry.family).collect::<Vec<_>>(), [Family::Sharpen]);
    }

    #[gpui::test]
    fn a_face_recovery_suggestions_row_reads_the_faces_the_analysis_found(cx: &mut TestAppContext) {
        use crate::faces::choice::tests::face;

        let (scripted, cx) = analysing(&[A], cx);
        scripted.answer_suggest(suggests([Suggestion::FaceRecovery]));
        cx.run_until_parked();

        scripted.answer_detection(Ok(vec![face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0)]));
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("enhancement-info:Athens, 2 Faces, HD").is_some(),
            "the face recovery's row did not read the faces the analysis found"
        );
    }

    #[gpui::test]
    fn an_analysis_draws_no_progress_chip(cx: &mut TestAppContext) {
        let (_, cx) = analysing(&[A], cx);

        assert!(cx.debug_bounds("autopilot-analysing").is_some());
        assert!(cx.debug_bounds("preview-progress").is_none(), "the chip reported an analysis");
    }

    #[gpui::test]
    fn switching_autopilot_off_clears_the_row(cx: &mut TestAppContext) {
        let (scripted, cx) = analysing(&[A], cx);

        click_switch(cx);

        assert_eq!(drawn(cx), (false, false));
        assert!(scripted.last_suggest(|asked| asked.cancel.is_cancelled()));
    }

    /// Whether Add enhancement is unavailable, as the sidebar decides it.
    fn add_enhancement_disabled(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| {
            let files = crate::images::files::files(cx);
            let files = files.read(cx);
            Availability::new(files.has_images(), files.picked_count()).add_enhancement
        })
    }
}
