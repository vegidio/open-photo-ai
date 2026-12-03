//! The Select faces dialog (screen 14b): `gui_tauri`'s `features/faces/SelectFacesDialog.tsx`, `FaceBoxes.tsx` and
//! `useFaceSelection.ts`, re-derived.
//!
//! The current photograph with one box over each face found in it, a chosen face's box `warning` yellow and a skipped
//! one's `foreground-dim` grey, and an Apply that says how many faces the run will restore.
//!
//! **Apply commits, every other way out discards.** The dialog edits a working copy, the faces left unchosen, seeded
//! from the stored choice each time it opens, so a dismissed edit is gone rather than waiting in a set nobody reset.
//! Toggling a box never touches the store, which is what keeps several toggles to one run. Apply writes only a choice
//! that differs, so opening and applying without a change leaves the run in flight alone. The faces shown are copied
//! when it opens, so a detection that lands while it is up does not reset what is being edited.
//!
//! **The photograph fits the window.** The card stands 32px from the window's top and bottom, centred, and the picture
//! is the photograph's shape at whichever of the window's edges binds first: the reference's `pictureFit`, worked out in
//! pixels from the viewport on every frame, where the reference writes it in viewport units. Its width is never less
//! than the footer's own, which the reference takes as a `min-content` width; GPUI has none, so the footer's text is
//! measured with the text system.
//!
//! **Which GPUI-Kit layer.** The surface is [`ui::modal`](crate::ui::modal), Kit's base `Dialog` controlled by the
//! shell, dismissed by any press outside the card. Each box is Kit's base `Button`, which owns its focus, Enter and Space
//! activation and its accessible name, and exposes Radix's `aria-pressed` through `aria_toggled`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::accesskit::Toggled;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::{Face, Rect};
use rust_i18n::t;

use crate::i18n::t_plural_with;
use crate::images::backend::{self, Keep};
use crate::images::{Rendition, files, framings};
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::{Button, focus_handle, focus_ring, keyboard_focused, modal};

/// The longest edge of the photograph the dialog draws: `FACES_DIALOG_BOUND`. Enough for the card at any window size a
/// desktop has, without decoding a large scan's full resolution into the atlas for a chooser.
pub const FACES_DIALOG_BOUND: u32 = 2048;

/// The card's `top-8 bottom-8`.
const INSET: Pixels = px(32.0);

/// What the dialog's chrome takes out of the window's height: the 32px insets, the card's two 1px borders, the 48px title
/// bar and its rule, the 52px footer and its rule, and the picture's 2px pad above and below.
const VERTICAL_CHROME: f32 = 64.0 + 2.0 + 49.0 + 53.0 + 4.0;

/// What the picture's own frame takes out of the width: the card's two borders and the two 2px pads.
const PICTURE_FRAME: f32 = 2.0 + 4.0;

/// What the chrome takes out of the window's width: the 32px insets and the picture's frame.
const HORIZONTAL_CHROME: f32 = 64.0 + PICTURE_FRAME;

/// The footer's `h-13`.
const FOOTER_HEIGHT: Pixels = px(52.0);

/// The footer's `gap-4`, its `px-3`, and the Apply button's `px-3.5`.
const FOOTER_GAP: f32 = 16.0;
const FOOTER_PADDING: f32 = 12.0;
const APPLY_PADDING: f32 = 14.0;

/// The hint's `text-xs`.
const HINT_SIZE: Pixels = px(12.0);

/// The boxes' `border-[3px]` and `rounded`.
const BOX_BORDER: Pixels = px(3.0);
const BOX_RADIUS: Pixels = px(4.0);

/// The dialog is done with, whichever way it was left.
pub struct Closed;

/// The open Select faces dialog: the faces it shows and its working copy of the choice.
pub struct SelectFaces {
    path: PathBuf,
    /// The faces found when it opened, in detector order, which numbers them.
    shown: Vec<Face>,
    /// The working copy: the boxes of the faces left unchosen.
    off: HashSet<Rect>,
    /// The framed photograph's dimensions: its framing's, or its record's where it has none.
    dimensions: Option<(u32, u32)>,
    /// The photograph, once its rendition lands.
    image: Option<Arc<RenderImage>>,
    _rendering: Task<()>,
}

impl EventEmitter<Closed> for SelectFaces {}

impl SelectFaces {
    /// The dialog over the image at `path`: its faces as they are known now, the working copy seeded from its stored
    /// choice, and its rendition asked for, which the picture fills in with once it lands.
    pub fn new(path: &Path, cx: &mut Context<Self>) -> Self {
        let record = files::files(cx).read(cx).record(path).cloned();
        let store = super::faces(cx);
        let (shown, choice) = match store.read(cx).get(path) {
            Some(image) => (image.found.clone().unwrap_or_default(), image.choice.clone()),
            None => (Vec::new(), super::FaceChoice::default()),
        };
        let off = shown.iter().filter(|face| !choice.keeps(face)).map(Face::bounding_box).collect();

        // The faces' boxes are in the framed photograph, so the picture they are drawn over is the framed one, at the
        // framing's shape.
        let crop = framings::get(path, cx);
        let rendering = match record.as_ref().and_then(|record| record.identity.clone()) {
            Some(identity) => {
                let rendition = Rendition { identity, bound: FACES_DIALOG_BOUND, crop };
                // The canvas's decode, shared rather than made again.
                let rendering = backend::backend(cx).render(path.to_path_buf(), rendition, Keep::Decoded, cx);
                cx.spawn(async move |this, cx| {
                    let image = rendering.await;
                    let _ = this.update(cx, |this, cx| {
                        this.image = image;
                        cx.notify();
                    });
                })
            }
            None => Task::ready(()),
        };

        Self {
            path: path.to_path_buf(),
            shown,
            off,
            dimensions: record.and_then(|record| framings::dimensions(&record, cx)),
            image: None,
            _rendering: rendering,
        }
    }

    /// Turns the face whose box is `key` from chosen to skipped, or back, in the working copy only.
    fn toggle(&mut self, key: Rect, cx: &mut Context<Self>) {
        if !self.off.remove(&key) {
            self.off.insert(key);
        }
        cx.notify();
    }

    /// How many of the faces shown the working copy chooses.
    fn chosen(&self) -> usize {
        self.shown.iter().filter(|face| !self.off.contains(&face.bounding_box())).count()
    }

    /// Apply: writes the working copy as the image's choice where it differs from the stored one, and closes.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let next = super::faces(cx).read(cx).choice(&path).after(&self.shown, &self.off);
        if let Some(next) = next {
            tracing::debug!(path = %path.display(), chosen = self.chosen(), "a choice of faces was applied");
            super::update(cx, |faces| faces.set_choice(&path, next));
        }
        cx.emit(Closed);
    }

    /// Escape, the close control or a press outside: the working copy is dropped and nothing is written.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }

    /// The photograph's `(width, height)`: its record's, or the rendition's decoded size for one the application could
    /// not measure.
    fn size(&self) -> Option<(f32, f32)> {
        let decoded = || {
            let size = self.image.as_ref()?.size(0);
            Some((size.width.0 as u32, size.height.0 as u32))
        };
        self.dimensions
            .or_else(decoded)
            .filter(|(width, height)| *width > 0 && *height > 0)
            .map(|(width, height)| (width as f32, height as f32))
    }
}

/// The picture's `(width, height)` for a photograph of `size` in a window of `viewport`: the reference's `pictureFit`.
/// Both edges are the same `min`, so whichever edge binds, binds in both, and the picture keeps the photograph's shape.
pub fn picture_fit(viewport: Size<Pixels>, (width, height): (f32, f32)) -> Size<Pixels> {
    let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
    let picture_height = (vh - VERTICAL_CHROME).min((vw - HORIZONTAL_CHROME) * height / width).max(0.0);
    size(px(picture_height * width / height), px(picture_height))
}

/// The width of `text` at `font_size` and `weight` in the theme's typeface, as it would be laid out on one line.
fn text_width(text: &str, font_size: Pixels, weight: FontWeight, window: &Window, cx: &App) -> f32 {
    let mut font = font(cx.theme().font_family.clone());
    font.weight = weight;
    let run = TextRun {
        len: text.len(),
        font,
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text.to_string().into(), font_size, &[run], None).width)
}

/// The narrowest the card may be: its footer's own width, the hint and the Apply button side by side, rounded up. The
/// reference's `min-w-min`, measured in the language being spoken.
fn footer_floor(hint: &str, apply: &str, window: &Window, cx: &App) -> Pixels {
    let hint = text_width(hint, HINT_SIZE, FontWeight::NORMAL, window, cx);
    let apply = text_width(apply, TEXT_13, FontWeight::SEMIBOLD, window, cx) + 2.0 * APPLY_PADDING;
    px((2.0 + 2.0 * FOOTER_PADDING + hint + FOOTER_GAP + apply).ceil())
}

/// The dialog over the frame, for the shell to draw last while it is up.
pub fn overlay(dialog: &Entity<SelectFaces>, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("faces.selectFaces").to_string());
    let dismiss: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |_, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.dismiss(cx));
        }
    });

    let state = dialog.read(cx);
    let found = state.shown.len();
    let chosen = state.chosen();
    let viewport = window.viewport_size();
    let fit = state.size().map(|size| (size, picture_fit(viewport, size)));
    let image = state.image.clone();
    let faces: Vec<(usize, Face, bool)> = state
        .shown
        .iter()
        .enumerate()
        .map(|(index, face)| (index, *face, !state.off.contains(&face.bounding_box())))
        .collect();

    let hint = t!("faces.hint").to_string();
    let apply_label = t_plural_with("faces.apply", found, &[("enabled", &chosen.to_string())]);
    let floor = footer_floor(&hint, &apply_label, window, cx);
    let width = fit.map_or(floor, |(_, picture)| (picture.width + px(PICTURE_FRAME)).max(floor));

    let boxes: Vec<AnyElement> = match fit {
        Some(((width, height), _)) => faces
            .into_iter()
            .map(|(index, face, chosen)| face_box(dialog, index, face, chosen, (width, height), window, cx))
            .collect(),
        // Nothing is drawn without a scale, the reference's own answer.
        None => Vec::new(),
    };

    let picture = div()
        .debug_selector(|| "faces-picture".into())
        .relative()
        .map(|picture| match fit {
            Some((_, fitted)) => picture.w(fitted.width).h(fitted.height),
            None => picture.size_full(),
        })
        // The dialog opens at once and the photograph fills in; the boxes are shares, so they do not wait for it.
        .when_some(image, |picture, image| {
            picture.child(img(ImageSource::Render(image)).size_full().object_fit(ObjectFit::Contain))
        })
        .children(boxes);

    let theme = cx.theme();
    let app = cx.app_theme();
    let footer = div()
        .debug_selector(|| "faces-footer".into())
        .flex()
        .flex_none()
        .h(FOOTER_HEIGHT)
        .items_center()
        .justify_between()
        .gap_4()
        .border_t_1()
        .border_color(theme.border)
        .px_3()
        .child(
            div()
                .flex_none()
                .text_size(HINT_SIZE)
                .line_height(px(16.0))
                .text_color(app.foreground_dim)
                .child(hint),
        )
        .child({
            let label = apply_label.clone();
            div().flex_none().debug_selector(move || format!("faces-apply:{label}")).child(
                Button::new("faces-apply")
                    .label(apply_label)
                    .h_8()
                    .px(px(APPLY_PADDING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .label_size(TEXT_13)
                    .on_click({
                        let dialog = dialog.downgrade();
                        move |_, _, cx| {
                            let _ = dialog.update(cx, |dialog, cx| dialog.apply(cx));
                        }
                    }),
            )
        });

    let card = modal::surface("select-faces", width, cx)
        .absolute()
        .top(INSET)
        .bottom(INSET)
        .left((viewport.width - width) / 2.0)
        .child(modal::closable_title_bar("select-faces", title.clone(), dismiss.clone(), cx))
        .child(
            // The canvas's own black under a 2px pad, so the photograph sits on a surface rather than on the chrome.
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .bg(theme.background)
                .p(px(2.0))
                .child(picture),
        )
        .child(footer);

    modal::overlay("select-faces", focus, Some(title), card, modal::Dismiss::Anywhere(dismiss), cx)
}

/// The box over face `index` (detector order) of a photograph of `size`: a button positioned as shares of the
/// photograph's dimensions, so it lands on its face whatever size the picture is drawn at.
fn face_box(
    dialog: &Entity<SelectFaces>,
    index: usize,
    face: Face,
    chosen: bool,
    (width, height): (f32, f32),
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Rect { min, max } = face.bounding_box();
    let id = ElementId::NamedInteger("face-box".into(), index as u64);
    let focus = focus_handle(&id, window, cx);
    let border = if chosen { cx.theme().warning } else { cx.app_theme().foreground_dim };
    let state = if chosen { "chosen" } else { "skipped" };

    let button = BaseButton::new(id)
        .debug_selector(move || format!("face-box-{index}:{state}"))
        .accessibility_label(t!("faces.toggleFace", number = index + 1).to_string())
        .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
        .track_focus(&focus)
        .absolute()
        .left(relative(min.x / width))
        .top(relative(min.y / height))
        .w(relative((max.x - min.x) / width))
        .h(relative((max.y - min.y) / height))
        .border(BOX_BORDER)
        .rounded(BOX_RADIUS)
        .border_color(border)
        .cursor_pointer()
        .on_click({
            let dialog = dialog.downgrade();
            let key = face.bounding_box();
            move |_, _, cx| {
                let _ = dialog.update(cx, |dialog, cx| dialog.toggle(key, cx));
            }
        });
    focus_ring(button, keyboard_focused(&focus, window), border, window, cx).into_any_element()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
    use opai::{Face, Family};

    use super::super::FaceChoice;
    use super::super::choice::tests::face;
    use crate::enhancements::options::testing::{A, add, click, open, panel};
    use crate::images::backend::scripted::Scripted;
    use crate::images::{test_admit, test_record};

    /// The shell at 1280×720 with `/photos/a.jpg` (`width` × `height`) open, a face recovery on it, and `found` recorded
    /// as its faces.
    fn shell(
        (width, height): (u32, u32),
        found: Vec<Face>,
        cx: &mut TestAppContext,
    ) -> (Scripted, &mut VisualTestContext) {
        let (scripted, cx) = crate::app::test_frame(cx);
        cx.update(|window, _| window.activate_window());
        test_admit(vec![test_record(A, width, height)], cx);
        add(Family::FaceRecovery, cx);
        record(found, (width, height), cx);
        (scripted, cx)
    }

    fn record(found: Vec<Face>, (width, height): (u32, u32), cx: &mut VisualTestContext) {
        let identity = test_record(A, width, height).identity.unwrap();
        cx.update(|_, cx| super::super::record(Path::new(A), &identity, found, cx));
        cx.run_until_parked();
    }

    fn choice(cx: &mut VisualTestContext) -> FaceChoice {
        cx.update(|_, cx| super::super::faces(cx).read(cx).choice(Path::new(A)))
    }

    fn selector(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    fn bounds(text: String, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let selector = selector(text);
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    /// Opens the face recovery's panel and presses its Select faces button, which reads `chosen`.
    fn open_dialog(chosen: usize, cx: &mut VisualTestContext) {
        open(Family::FaceRecovery, cx);
        click(&format!("select-faces:enabled:Select faces ({chosen})"), cx);
    }

    fn dialog_up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("select-faces-overlay").is_some()
    }

    fn toggle(index: usize, state: &str, cx: &mut VisualTestContext) {
        click(&format!("face-box-{index}:{state}"), cx);
    }

    fn is_drawn(text: String, cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds(selector(text)).is_some()
    }

    fn apply(label: &str, cx: &mut VisualTestContext) {
        click(&format!("faces-apply:{label}"), cx);
    }

    fn three() -> Vec<Face> {
        vec![face(100.0, 100.0, 200.0), face(500.0, 100.0, 200.0), face(900.0, 100.0, 200.0)]
    }

    /// One way out of the dialog, for a test of all of them.
    type Dismissal = fn(&mut VisualTestContext);

    // ── Opening, applying and dismissing ────────────────────────────────────────────────────────────────────────────

    #[gpui::test]
    fn pressing_the_button_closes_the_panel_and_opens_the_dialog(cx: &mut TestAppContext) {
        let (_, cx) = shell((1600, 1200), three(), cx);

        open_dialog(3, cx);

        assert!(panel(cx).is_none(), "the panel stayed open under the dialog");
        assert!(dialog_up(cx), "the dialog did not open");
        assert!(is_drawn("faces-apply:Apply to 3 of 3 faces".into(), cx));
    }

    #[gpui::test]
    fn toggling_a_box_and_applying_writes_the_choice_and_starts_one_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1600, 1200), three(), cx);
        let runs = scripted.run_count();
        open_dialog(3, cx);

        toggle(1, "chosen", cx);
        assert_eq!(scripted.run_count(), runs, "a toggle started a run before Apply");
        assert_eq!(choice(cx), FaceChoice::default(), "a toggle wrote the store before Apply");
        apply("Apply to 2 of 3 faces", cx);

        assert!(!dialog_up(cx), "Apply did not close the dialog");
        assert_eq!(scripted.run_count(), runs + 1);
        let faces = three();
        let applied = choice(cx);
        assert!(applied.keeps(&faces[0]) && !applied.keeps(&faces[1]) && applied.keeps(&faces[2]));
        scripted.last_run(|run| assert_eq!(run.request.choice, applied));
    }

    #[gpui::test]
    fn toggling_three_boxes_and_applying_starts_one_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1600, 1200), three(), cx);
        let runs = scripted.run_count();
        open_dialog(3, cx);

        for index in 0..3 {
            toggle(index, "chosen", cx);
        }
        apply("Apply to 0 of 3 faces", cx);

        assert_eq!(scripted.run_count(), runs + 1);
        assert_eq!(choice(cx).chosen(&three()), 0);
    }

    #[gpui::test]
    fn opening_and_applying_without_a_change_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1600, 1200), three(), cx);
        let runs = scripted.run_count();
        open_dialog(3, cx);

        // Turned off and back on: the same choice.
        toggle(0, "chosen", cx);
        toggle(0, "skipped", cx);
        apply("Apply to 3 of 3 faces", cx);

        assert!(!dialog_up(cx));
        assert_eq!(scripted.run_count(), runs);
        assert_eq!(choice(cx), FaceChoice::default());
    }

    #[gpui::test]
    fn every_way_of_dismissing_leaves_the_choice_and_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1600, 1200), three(), cx);
        let runs = scripted.run_count();
        let dismissals: [(&str, Dismissal); 3] = [
            ("Escape", |cx| {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }),
            ("the close control", |cx| click("select-faces-close", cx)),
            ("a press outside", |cx| {
                cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
                cx.run_until_parked();
            }),
        ];

        for (way, dismiss) in dismissals {
            open_dialog(3, cx);
            toggle(0, "chosen", cx);
            dismiss(cx);

            assert!(!dialog_up(cx), "{way} did not close the dialog");
            assert_eq!(choice(cx), FaceChoice::default(), "{way} wrote the choice");
            assert_eq!(scripted.run_count(), runs, "{way} started a run");
        }

        // The dismissed toggle is gone: the working copy is seeded afresh.
        open_dialog(3, cx);
        assert!(is_drawn("face-box-0:chosen".into(), cx), "a dismissed edit was kept");
    }

    #[gpui::test]
    fn the_working_copy_is_seeded_from_the_stored_choice(cx: &mut TestAppContext) {
        let faces = vec![face(100.0, 100.0, 200.0), face(500.0, 100.0, 600.0)];
        let (_, cx) = shell((1600, 1200), faces, cx);

        // The large face starts skipped, as its default leaves it.
        open_dialog(1, cx);

        assert!(is_drawn("face-box-0:chosen".into(), cx));
        assert!(is_drawn("face-box-1:skipped".into(), cx));
        assert!(is_drawn("faces-apply:Apply to 1 of 2 faces".into(), cx));
    }

    #[gpui::test]
    fn a_detection_recorded_while_the_dialog_is_open_does_not_reset_the_working_copy(cx: &mut TestAppContext) {
        let (_, cx) = shell((1600, 1200), three(), cx);
        open_dialog(3, cx);
        toggle(0, "chosen", cx);

        let mut more = three();
        more.push(face(1300.0, 100.0, 100.0));
        record(more, (1600, 1200), cx);

        assert!(is_drawn("face-box-0:skipped".into(), cx), "the working copy was reset");
        assert!(!is_drawn("face-box-3:chosen".into(), cx), "the faces shown changed under the dialog");
        assert!(is_drawn("faces-apply:Apply to 2 of 3 faces".into(), cx));
    }

    // ── Drawing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Opens the dialog over a `width` × `height` photograph and checks the picture keeps its aspect and the card fits
    /// inside the window, 32px from its top and bottom and centred.
    fn fits(dimensions: (u32, u32), viewport: (f32, f32), cx: &mut TestAppContext) {
        let (_, cx) = shell(dimensions, vec![face(10.0, 10.0, 50.0)], cx);
        cx.simulate_resize(size(px(viewport.0), px(viewport.1)));
        cx.run_until_parked();
        open_dialog(1, cx);

        let (card, picture) = (bounds("select-faces-card".into(), cx), bounds("faces-picture".into(), cx));
        let window = cx.update(|window, _| window.viewport_size());
        assert!((card.top() - px(32.0)).abs() <= px(0.5), "{card:?}");
        assert!((window.height - card.bottom() - px(32.0)).abs() <= px(0.5), "{card:?} in {window:?}");
        assert!(card.left() >= px(0.0) && card.right() <= window.width, "{card:?} in {window:?}");
        assert!(
            ((card.left() + card.right()) / 2.0 - window.width / 2.0).abs() <= px(0.5),
            "{card:?} is off centre"
        );

        let aspect = dimensions.0 as f32 / dimensions.1 as f32;
        let drawn = f32::from(picture.size.width) / f32::from(picture.size.height);
        assert!((drawn - aspect).abs() < 0.01, "the picture is {picture:?}, not {aspect}");
        assert!(
            picture.size.width + px(super::PICTURE_FRAME) <= card.size.width + px(0.5),
            "{picture:?} in {card:?}"
        );
        // The picture fills the height between the title bar and the footer.
        let footer = bounds("faces-footer".into(), cx);
        assert!(
            picture.bottom() <= footer.top() && picture.top() >= card.top() + px(49.0),
            "{picture:?} in {card:?}"
        );
    }

    #[gpui::test]
    fn a_landscape_photograph_keeps_its_shape_and_the_card_fits_the_window(cx: &mut TestAppContext) {
        fits((1500, 1000), (1280.0, 720.0), cx);
    }

    #[gpui::test]
    fn a_portrait_photograph_keeps_its_shape_and_the_card_fits_the_window(cx: &mut TestAppContext) {
        fits((1000, 1500), (1280.0, 720.0), cx);
    }

    #[gpui::test]
    fn a_tall_narrow_photograph_in_a_short_window_is_never_narrower_than_its_footer(cx: &mut TestAppContext) {
        let (_, cx) = shell((400, 2000), vec![face(10.0, 10.0, 50.0)], cx);
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();
        open_dialog(1, cx);

        let (card, picture) = (bounds("select-faces-card".into(), cx), bounds("faces-picture".into(), cx));
        let apply = bounds("faces-apply:Apply to 1 of 1 face".into(), cx);
        assert!(
            card.size.width > picture.size.width + px(super::PICTURE_FRAME),
            "the footer's floor did not bind"
        );
        assert!(apply.right() <= card.right() - px(12.0) + px(0.5), "the footer overflows the card: {apply:?}");
        let aspect = f32::from(picture.size.width) / f32::from(picture.size.height);
        assert!((aspect - 0.2).abs() < 0.01, "the picture stretched to the floor: {picture:?}");
    }

    #[gpui::test]
    fn a_box_lands_at_its_faces_share_of_the_picture(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1500, 1000), vec![face(150.0, 100.0, 300.0)], cx);
        open_dialog(1, cx);
        // Drawn before the photograph's pixels arrive, and still there after.
        let identity = test_record(A, 1500, 1000).identity.unwrap();
        assert!(scripted.waiting().contains(&identity), "the photograph was not asked for");
        scripted.land(&identity, Some((1500, 1000)));
        cx.run_until_parked();

        let (picture, face) = (bounds("faces-picture".into(), cx), bounds("face-box-0:chosen".into(), cx));
        let share = |at: Pixels, from: Pixels, over: Pixels| f32::from(at - from) / f32::from(over);
        assert!((share(face.left(), picture.left(), picture.size.width) - 0.1).abs() < 0.005, "{face:?}");
        assert!((share(face.top(), picture.top(), picture.size.height) - 0.1).abs() < 0.005, "{face:?}");
        assert!((f32::from(face.size.width) / f32::from(picture.size.width) - 0.2).abs() < 0.005, "{face:?}");
        assert!((f32::from(face.size.height) / f32::from(picture.size.height) - 0.3).abs() < 0.005, "{face:?}");
    }

    #[gpui::test]
    fn the_rendition_is_bounded_and_shares_the_canvas_decode(cx: &mut TestAppContext) {
        let (scripted, cx) = shell((1600, 1200), three(), cx);
        open_dialog(3, cx);

        let asked = scripted.state().asked.borrow().last().cloned().expect("a rendition was asked for");
        assert_eq!(asked.0.bound, super::FACES_DIALOG_BOUND);
        assert_eq!(asked.1, crate::images::backend::Keep::Decoded);
    }

    #[gpui::test]
    fn tab_reaches_each_box_in_detector_order_and_space_toggles_it(cx: &mut TestAppContext) {
        let (_, cx) = shell((1600, 1200), three(), cx);
        open_dialog(3, cx);

        // The title bar's close control first, then each box in turn.
        crate::ui::test_tab(cx);
        for index in 0..3 {
            crate::ui::test_tab(cx);
            crate::ui::test_press("space", cx);
            cx.run_until_parked();
            assert!(is_drawn(format!("face-box-{index}:skipped"), cx), "Space did not toggle face {}", index + 1);
            for later in index + 1..3 {
                assert!(is_drawn(format!("face-box-{later}:chosen"), cx), "face {} was toggled early", later + 1);
            }
        }
        assert!(is_drawn("faces-apply:Apply to 0 of 3 faces".into(), cx), "the Apply label did not follow");
    }

    #[gpui::test]
    fn the_apply_label_follows_the_toggles(cx: &mut TestAppContext) {
        let (_, cx) = shell((1600, 1200), three(), cx);
        open_dialog(3, cx);

        toggle(2, "chosen", cx);
        assert!(is_drawn("faces-apply:Apply to 2 of 3 faces".into(), cx));
        toggle(2, "skipped", cx);
        assert!(is_drawn("faces-apply:Apply to 3 of 3 faces".into(), cx));
    }

    #[gpui::test]
    fn no_box_is_drawn_anywhere_but_the_dialog(cx: &mut TestAppContext) {
        let (_, cx) = shell((1600, 1200), three(), cx);
        assert!(!is_drawn("face-box-0:chosen".into(), cx), "a box is drawn on the canvas");
        open(Family::FaceRecovery, cx);
        assert!(!is_drawn("face-box-0:chosen".into(), cx), "a box is drawn beside the panel");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();

        open_dialog(3, cx);
        assert!(is_drawn("face-box-0:chosen".into(), cx));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!is_drawn("face-box-0:chosen".into(), cx), "a box outlived the dialog");
    }
}
