//! The Crop/Rotate dialog (screen 19): `gui_tauri`'s `features/crop/CropRotate.tsx`, `RotateControls.tsx`,
//! `AspectRatios.tsx`, `CropDimensions.tsx` and `useCropController.ts`, re-derived.
//!
//! **Layout.** The card stands 32px in from every edge of the window, a title bar with its close control over a row on
//! the dotted surface, which is drawn whatever the canvas is set to: a static grid is a ruler to judge an edge against,
//! and a moving field would compete with it. On the left the cropper, then the row of the quarter turn, the two mirrors,
//! the fine rotation and Reset; on the right, a 256px column of the ratio grid, the width and height with the swap
//! between them, the zoom hint, and Cancel and Apply.
//!
//! **Every rule about the rectangle is the model's** ([`super::geometry`]): the dialog only turns controls into
//! [`Cropper`] operations and the cropper's state back into controls. The marked ratio is the one piece of state of
//! its own, kept beside the model's number and changed with it on the three paths that touch a ratio: choosing one,
//! swapping and Reset.
//!
//! **No way out but Apply writes anything.** Escape, the close control and Cancel close it as it was; a press on the
//! backdrop does nothing, as the Settings dialog ignores one, because a stray click is not an answer to a framing being
//! worked on. Apply hands the cropper's framing to [`framings::set`], which records nothing for one that changes nothing
//! and tells the readers only of a real change, so opening and applying untouched re-runs nothing.
//!
//! **Which GPUI-Kit layer.** The surface is [`ui::modal`](crate::ui::modal), Kit's base `Dialog` controlled by the
//! shell. The buttons are [`ui::Button`] (Kit's styled button), the fine rotation [`ui::Slider`] (Kit's base slider),
//! the fields Kit's styled `Input` with the `w`/`h` as its prefix, and each ratio option Kit's base `Button`, which owns
//! its focus, Enter and Space and its name, and exposes `aria-pressed` through `aria_toggled`. The cropper is raw GPUI;
//! [`super`] says why.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::accesskit::Toggled;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::input::{Input as KitInput, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::cropper::{Cropper, CropperChanged};
use super::ratios::{self, FREE, RATIOS, RatioOption};
use crate::assets::icon;
use crate::images::crop::Crop;
use crate::images::{ImageRecord, framings};
use crate::surface;
use crate::theme::{ActiveAppTheme, RADIUS_MD, TEXT_13};
use crate::ui::{Button, ButtonSize, ButtonVariant, Slider, focus_handle, keyboard_focused, modal};

/// The card's `inset-8`.
pub const INSET: Pixels = px(32.0);

/// The right column's `w-64`.
pub const COLUMN: Pixels = px(256.0);

/// The fine rotation's range, in degrees: a quarter turn either way; past that is the quarter-turn action.
const FINE_LIMIT: f32 = 90.0;

/// How far apart the slider's marks are: the design's 15 degrees, so 13 marks with both ends.
const MARK_STEP: f32 = 15.0;

/// How far in from each end of the slider's row its first and last marks are. The reference's ruler spans the whole
/// track (`inset-x-0`), while the thumb's centre stops half its width inside each end, as Radix keeps it.
const MARK_INSET: Pixels = px(0.0);

/// The marks' `h-1.5`, which is also the track's height.
const MARK_HEIGHT: Pixels = px(6.0);

/// Where the `0°` label's box starts, from the top of the slider's 16px row: the reference's `top-full` of a slider root
/// only the 6px track tall (Radix's thumb is out of flow), so 3px under the track's centre line.
const ZERO_TOP: Pixels = px(8.0 + 3.0);

/// The icons in the dialog's buttons: `size-4.5`.
const ICON: Pixels = px(18.0);

/// `RATIO_BOX_SCALE`: how large the grid draws, as a multiple of the shapes the table declares.
const RATIO_BOX_SCALE: f32 = 1.25;

/// The ratio well's diameter at a scale of 1, and its ring, which is a constant 2px.
const WELL_SIZE: f32 = 36.0;
const WELL_BORDER: Pixels = px(2.0);

/// The ratio shape's stroke, `border-[1.5px]`, and its `rounded-[2px]`.
const SHAPE_BORDER: Pixels = px(1.5);
const SHAPE_RADIUS: Pixels = px(2.0);

/// The dimension fields' `h-8.5`.
const FIELD_HEIGHT: Pixels = px(34.0);

/// The dialog is done with, whichever way it was left.
pub struct Closed;

/// Which edge of the rectangle a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Width,
    Height,
}

/// The open Crop/Rotate dialog.
pub struct CropDialog {
    /// The image it frames.
    path: PathBuf,
    cropper: Entity<Cropper>,
    /// The key of the marked ratio option.
    ratio: &'static str,
    /// The fine rotation, in degrees.
    rotation: Entity<SliderState>,
    rotation_focus: FocusHandle,
    width: Entity<InputState>,
    height: Entity<InputState>,
    /// Where Enter in a field sends focus: the dialog's own, so the field is left and Escape still reaches the dialog.
    dialog_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for CropDialog {}

impl CropDialog {
    /// The dialog over `record`'s photograph, opened on `framing` where one is recorded and at the defaults otherwise.
    /// `dialog_focus` is the shell's focus scope for the dialog that is up.
    pub fn new(
        record: &ImageRecord,
        framing: Option<Crop>,
        dialog_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cropper = cx.new(|cx| {
            let mut cropper = Cropper::new(record, cx);
            if let Some(framing) = framing {
                cropper.seed(framing, cx);
            }
            cropper
        });
        let (fine, (width, height)) =
            cropper.read_with(cx, |cropper, _| (cropper.fine_rotation(), cropper.rectangle()));

        let rotation =
            cx.new(|_| SliderState::new().min(-FINE_LIMIT).max(FINE_LIMIT).step(1.0).default_value(fine as f32));
        let width = cx.new(|cx| InputState::new(window, cx).default_value(width.to_string()));
        let height = cx.new(|cx| InputState::new(window, cx).default_value(height.to_string()));

        let mut subscriptions = vec![
            cx.subscribe_in(&cropper, window, |this, _, _: &CropperChanged, window, cx| this.follow(window, cx)),
            // The dialog is drawn as a cached view, which only what it observes redraws.
            cx.observe(&cropper, |_, _, cx| cx.notify()),
            cx.observe(&rotation, |_, _, cx| cx.notify()),
            // A drag, or an arrow key, turns the photograph as it goes. A value the dialog sets emits nothing.
            cx.subscribe(&rotation, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let degrees = f64::from(value.end());
                    this.cropper.update(cx, |cropper, cx| cropper.set_fine_rotation(degrees, cx));
                }
            }),
        ];
        for (input, axis) in [(&width, Axis::Width), (&height, Axis::Height)] {
            subscriptions.push(cx.observe(input, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe_in(input, window, move |this, input, event: &InputEvent, window, cx| {
                this.field_event(axis, input, event, window, cx);
            }));
        }

        Self {
            path: record.path.clone(),
            cropper,
            ratio: FREE,
            rotation,
            rotation_focus: cx.focus_handle().tab_stop(true),
            width,
            height,
            dialog_focus,
            _subscriptions: subscriptions,
        }
    }

    /// The image the dialog frames.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The cropper the dialog mounts.
    #[cfg(test)]
    pub fn cropper(&self) -> &Entity<Cropper> {
        &self.cropper
    }

    /// The fine rotation the slider shows, in degrees.
    #[cfg(test)]
    pub fn shown_rotation(&self, cx: &App) -> f32 {
        self.rotation.read(cx).value().end()
    }

    // ── Controls ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Marks the ratio option keyed `key` and locks the cropper to it, which reshapes the rectangle to the largest of it.
    pub fn choose_ratio(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(option) = ratios::by_key(key) else { return };
        self.ratio = option.key;
        self.cropper.update(cx, |cropper, cx| cropper.set_ratio(option.value, cx));
        cx.notify();
    }

    /// Swaps the width and height, and marks the inverse of the marked ratio, which the cropper locks.
    pub fn swap(&mut self, cx: &mut Context<Self>) {
        let inverse = ratios::by_key(self.ratio).and_then(|option| ratios::by_key(option.inverse));
        let inverse = inverse.unwrap_or(&RATIOS[0]);
        self.ratio = inverse.key;
        self.cropper.update(cx, |cropper, cx| cropper.swap(inverse.value, cx));
        cx.notify();
    }

    /// Every control back at its default: Free, no turn, no mirror, the whole photograph.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.ratio = FREE;
        self.cropper.update(cx, |cropper, cx| cropper.reset(cx));
        cx.notify();
    }

    /// Apply: records the cropper's framing, which records nothing for one that changes nothing, and closes.
    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A field left empty commits the minimum when it is left; GPUI reports that only after this press has run.
        for (input, axis) in [(self.width.clone(), Axis::Width), (self.height.clone(), Axis::Height)] {
            if input.read(cx).focus_handle(cx).is_focused(window) && parse(&input.read(cx).value()).is_none() {
                self.commit(axis, self.minimum(cx), cx);
            }
        }
        let crop = self.cropper.read(cx).crop();
        let before = framings::get(&self.path, cx);
        framings::set(&self.path, crop, cx);
        // `gui_tauri` tracks `crop_applied` here, only when the framing changed, with `rotated` (the recorded turn is
        // not zero), `flipped` (either mirror) and `has_ratio` (a ratio is locked). The `gui-analytics` port sends it;
        // the GPUI `gui` has no analytics yet, so the same properties are only logged.
        if framings::get(&self.path, cx) != before {
            let cropper = self.cropper.read(cx);
            let (horizontal, vertical) = cropper.flips();
            tracing::debug!(
                path = %self.path.display(),
                rotated = crop.is_some_and(|crop| crop.millidegrees() != 0),
                flipped = horizontal || vertical,
                has_ratio = cropper.ratio().is_some(),
                "a framing was applied"
            );
        }
        cx.emit(Closed);
    }

    /// Escape, the close control or Cancel: nothing is written.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }

    /// The cropper changed: the slider and every field the user is not typing in follow it.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (fine, (width, height)) =
            self.cropper.read_with(cx, |cropper, _| (cropper.fine_rotation(), cropper.rectangle()));
        let fine = fine as f32;
        if self.rotation.read(cx).value().end() != fine {
            self.rotation.update(cx, |rotation, cx| rotation.set_value(fine, window, cx));
        }
        for (input, value) in [(self.width.clone(), width), (self.height.clone(), height)] {
            if !input.read(cx).focus_handle(cx).is_focused(window) {
                show(&input, value, window, cx);
            }
        }
        cx.notify();
    }

    /// A field is authoritative while it has focus, as the reference's `DimensionField` is:
    ///
    /// - every keystroke that leaves a whole number commits it, so the rectangle tracks the typing, and anything else is
    ///   skipped, so the field can be emptied on the way to another number;
    /// - Enter leaves the field;
    /// - leaving an empty field commits the minimum, and the field then shows what the rectangle is.
    fn field_event(
        &mut self,
        axis: Axis,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // Only while focused: text the dialog writes into a field it is not in is not typing.
            InputEvent::Change => {
                if input.read(cx).focus_handle(cx).is_focused(window)
                    && let Some(pixels) = parse(&input.read(cx).value())
                {
                    self.commit(axis, pixels, cx);
                }
            }
            InputEvent::PressEnter { .. } => self.dialog_focus.focus(window, cx),
            InputEvent::Blur => {
                if parse(&input.read(cx).value()).is_none() {
                    self.commit(axis, self.minimum(cx), cx);
                }
                let (width, height) = self.cropper.read(cx).rectangle();
                show(input, if axis == Axis::Width { width } else { height }, window, cx);
            }
            InputEvent::Focus => {}
        }
    }

    fn commit(&mut self, axis: Axis, pixels: u32, cx: &mut Context<Self>) {
        self.cropper.update(cx, |cropper, cx| match axis {
            Axis::Width => cropper.set_width(pixels, cx),
            Axis::Height => cropper.set_height(pixels, cx),
        });
    }

    /// The shortest edge, in whole pixels: what an emptied field commits.
    fn minimum(&self, cx: &App) -> u32 {
        self.cropper.read(cx).min_edge().ceil() as u32
    }
}

/// A field's text as a whole number of pixels, or `None` for anything else, an emptied field included.
fn parse(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// Writes `value` into `input`, unless it already reads so.
fn show(input: &Entity<InputState>, value: u32, window: &mut Window, cx: &mut App) {
    let text = value.to_string();
    if input.read(cx).value() != text {
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

/// The dialog over the frame, for the shell to draw last while it is up.
pub fn overlay(dialog: &Entity<CropDialog>, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("crop.title").to_string());
    let dismiss: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |_, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.dismiss(cx));
        }
    });
    let viewport = window.viewport_size();

    let card = modal::surface("crop", (viewport.width - INSET * 2.0).max(px(0.0)), cx)
        .absolute()
        .top(INSET)
        .bottom(INSET)
        .left(INSET)
        .child(modal::closable_title_bar("crop", title.clone(), dismiss.clone(), cx))
        // Not cached: the dialog is drawn inside the overlay's deferred draw, and GPUI 0.3.14 lays out a deferred
        // draw after a re-rendering parent has stopped forcing its cached children to redraw. A cached view there
        // replays a range saved in an older frame, which draws the wrong output or panics in `Scene`. The modal
        // layer around it is cached, which is what keeps the particle field's frames from redrawing the dialog.
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    modal::overlay("crop", focus, Some(title), card, modal::Dismiss::Escape(dismiss), cx)
}

impl Render for CropDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();

        let pane = div()
            .debug_selector(|| "crop-pane".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_4()
            .overflow_hidden()
            .p_8()
            // The pane is empty until the rendition lands, rather than captioned: the dotted surface shows through.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(div().absolute().inset_0().child(self.cropper.clone())),
            )
            .child(self.rotate_row(&this, cx));

        div()
            .debug_selector(|| "crop-body".into())
            .relative()
            .flex()
            .size_full()
            .child(
                div()
                    .debug_selector(|| "crop-dotted".into())
                    .absolute()
                    .inset_0()
                    .child(surface::dotted(surface::CANVAS_PITCH, cx)),
            )
            .child(pane)
            .child(self.column(&this, window, cx))
    }
}

impl CropDialog {
    /// The row under the photograph: the quarter turn, the two mirrors, the fine rotation and Reset.
    fn rotate_row(&self, this: &WeakEntity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let app = cx.app_theme();
        let (input, transparent, background) = (theme.input, theme.transparent, theme.background);
        let mono = theme.mono_font_family.clone();
        let faint = app.foreground_faint;

        let action =
            |id: &'static str, label: String, path: &'static str, act: fn(&mut Cropper, &mut Context<Cropper>)| {
                let cropper = self.cropper.downgrade();
                div().flex_none().debug_selector(move || id.into()).child(
                    Button::new(id)
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::IconSm)
                        .accessibility_label(label)
                        .icon(Icon::default().path(path).size(ICON))
                        .border_color(input)
                        .bg(transparent)
                        .on_click(move |_, _, cx| {
                            let _ = cropper.update(cx, act);
                        }),
                )
            };

        let marks = div()
            .debug_selector(|| "crop-marks".into())
            .absolute()
            .top_0()
            .bottom_0()
            .left(MARK_INSET)
            .right(MARK_INSET)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let colour = background.opacity(0.6);
                        let top = bounds.center().y - MARK_HEIGHT / 2.0;
                        for x in mark_positions(bounds.left(), bounds.size.width) {
                            let mark = Bounds::new(point(x - px(0.5), top), size(px(1.0), MARK_HEIGHT));
                            window.paint_quad(fill(mark, colour));
                        }
                    },
                )
                .size_full(),
            );

        // Out of flow, so the track stays on the buttons' centreline: in flow it would stack under the track and make the
        // column the thing the row centres.
        let zero = div().absolute().top(ZERO_TOP).left_0().right_0().flex().justify_center().child(
            div()
                .pt_2()
                .pl_1()
                .font_family(mono)
                .text_size(px(11.0))
                .line_height(px(16.5))
                .text_color(faint)
                .child("0°"),
        );

        let reset = this.clone();
        div()
            .debug_selector(|| "crop-rotate-row".into())
            .flex()
            .flex_none()
            .w_full()
            .max_w(px(720.0))
            .self_center()
            .items_center()
            .gap_4()
            .px_4()
            .py_2()
            .child(action("crop-rotate", t!("crop.rotate").to_string(), icon::ROTATE_CW, Cropper::quarter_turn))
            .child(action(
                "crop-flip-horizontal",
                t!("crop.flipHorizontal").to_string(),
                icon::FLIP_HORIZONTAL,
                Cropper::flip_horizontal,
            ))
            .child(action(
                "crop-flip-vertical",
                t!("crop.flipVertical").to_string(),
                icon::FLIP_VERTICAL,
                Cropper::flip_vertical,
            ))
            .child(
                div()
                    .debug_selector(|| "crop-rotation".into())
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w(px(200.0))
                    .items_center()
                    .child(
                        Slider::new(&self.rotation)
                            .fill(false)
                            .focus(&self.rotation_focus)
                            .value_label(|value| format!("{}°", value.round() as i32).into()),
                    )
                    .child(marks)
                    .child(zero),
            )
            .child(
                div().flex_none().debug_selector(|| "crop-reset".into()).child(
                    Button::new("crop-reset")
                        .variant(ButtonVariant::Outline)
                        .label(t!("common.reset").to_string())
                        .h_9()
                        .min_w(px(112.0))
                        .border_color(input)
                        .bg(transparent)
                        .font_weight(FontWeight::NORMAL)
                        .on_click(move |_, _, cx| {
                            let _ = reset.update(cx, |dialog, cx| dialog.reset(cx));
                        }),
                ),
            )
    }

    /// The right-hand column: the ratio grid, the dimensions, the zoom hint, and Cancel and Apply.
    fn column(&self, this: &WeakEntity<Self>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (border, foreground, muted) = (theme.border, theme.foreground, theme.muted_foreground);
        let card = cx.app_theme().card;
        let heading = |text: String| {
            div().flex_none().text_size(TEXT_13).line_height(px(19.5)).text_color(foreground).child(text)
        };

        let rows: Vec<AnyElement> = RATIOS
            .chunks(2)
            .map(|pair| {
                div()
                    .flex()
                    .gap(px(10.0))
                    .children(
                        pair.iter().map(|option| ratio_option(this, option, option.key == self.ratio, window, cx)),
                    )
                    .into_any_element()
            })
            .collect();

        let swap = this.clone();
        let dimensions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(self.field(Axis::Width, cx))
            .child(
                div().flex_none().debug_selector(|| "crop-swap".into()).child(
                    Button::new("crop-swap")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::IconSm)
                        .accessibility_label(t!("crop.swap").to_string())
                        .icon(Icon::default().path(icon::ARROW_LEFT_RIGHT).size(ICON))
                        .on_click(move |_, _, cx| {
                            let _ = swap.update(cx, |dialog, cx| dialog.swap(cx));
                        }),
                ),
            )
            .child(self.field(Axis::Height, cx));

        let (cancel, apply) = (this.clone(), this.clone());
        let footer = div()
            .flex()
            .flex_none()
            .gap_3()
            .child(
                div().flex_1().debug_selector(|| "crop-cancel".into()).child(
                    Button::new("crop-cancel")
                        .variant(ButtonVariant::Secondary)
                        .label(t!("common.cancel").to_string())
                        .w_full()
                        .h_9()
                        .font_weight(FontWeight::NORMAL)
                        .on_click(move |_, _, cx| {
                            let _ = cancel.update(cx, |dialog, cx| dialog.dismiss(cx));
                        }),
                ),
            )
            .child(
                div().flex_1().debug_selector(|| "crop-apply".into()).child(
                    Button::new("crop-apply")
                        .label(t!("common.apply").to_string())
                        .w_full()
                        .h_9()
                        .font_weight(FontWeight::NORMAL)
                        .on_click(move |_, window, cx| {
                            let _ = apply.update(cx, |dialog, cx| dialog.apply(window, cx));
                        }),
                ),
            );

        div()
            .debug_selector(|| "crop-column".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(COLUMN)
            .gap_2()
            .overflow_hidden()
            .border_l_1()
            .border_color(border)
            .bg(card)
            .p_4()
            .child(heading(t!("crop.aspectRatio").to_string()))
            .child(
                div()
                    .debug_selector(|| "crop-ratios".into())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_2()
                    .children(rows),
            )
            .child(div().flex_none().my_2().h(px(1.0)).bg(border))
            .child(heading(t!("navbar.dimensions.title").to_string()))
            .child(dimensions)
            .child(
                div()
                    .debug_selector(|| "crop-zoom-hint".into())
                    .flex_none()
                    .mt_6()
                    .text_center()
                    .text_size(TEXT_13)
                    .line_height(px(21.125))
                    .text_color(muted)
                    .child(t!("crop.zoomHint").to_string()),
            )
            .child(div().flex_1())
            .child(footer)
    }

    /// One dimension field: a well holding the `w` or `h` and the number, in the photograph's own pixels.
    fn field(&self, axis: Axis, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let (state, label, id) = match axis {
            Axis::Width => (&self.width, t!("crop.width").to_string(), "crop-width"),
            Axis::Height => (&self.height, t!("crop.height").to_string(), "crop-height"),
        };
        let prefix = div()
            .flex_none()
            .font_family(theme.font_family.clone())
            .text_size(px(12.0))
            .text_color(cx.app_theme().foreground_dim)
            .child(label.clone());

        let input = KitInput::new(state).id(id).aria_label(label).prefix(prefix).focus_bordered(false);
        // `Styled::h` by name: Kit's own `h` sets only a multi-line input's height.
        let input = Styled::h(input, FIELD_HEIGHT)
            .w_full()
            .gap(px(6.0))
            .px_2()
            .py_0()
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(theme.input)
            .bg(theme.background)
            .text_size(TEXT_13)
            .font_weight(FontWeight::NORMAL)
            .font_family(theme.mono_font_family.clone());

        div().debug_selector(move || id.into()).flex_1().min_w_0().child(input)
    }
}

/// Free's dashed outline as the browser draws a `1.5px dashed` border on its 23px box: two 6px dashes to a side, 3.5px
/// apart and centred on it, the corners left open. GPUI's own `border_dashed` lays five short dashes to a side, which
/// reads as another shape beside the reference's (gui-crop-3 task 5.1).
fn paint_dashes(bounds: Bounds<Pixels>, colour: Hsla, window: &mut Window) {
    const DASH: f32 = 6.0;
    const GAP: f32 = 3.5;
    let stroke = SHAPE_BORDER;
    // The two dashes along a side of `length`, as offsets from its start.
    let along = |length: Pixels| {
        let middle = length / 2.0;
        [middle - px(GAP / 2.0 + DASH), middle + px(GAP / 2.0)]
    };
    for start in along(bounds.size.width) {
        let x = bounds.left() + start;
        window.paint_quad(fill(Bounds::new(point(x, bounds.top()), size(px(DASH), stroke)), colour));
        window.paint_quad(fill(Bounds::new(point(x, bounds.bottom() - stroke), size(px(DASH), stroke)), colour));
    }
    for start in along(bounds.size.height) {
        let y = bounds.top() + start;
        window.paint_quad(fill(Bounds::new(point(bounds.left(), y), size(stroke, px(DASH))), colour));
        window.paint_quad(fill(Bounds::new(point(bounds.right() - stroke, y), size(stroke, px(DASH))), colour));
    }
}

/// Where the 13 marks of a ruler `width` wide starting at `left` fall: one every [`MARK_STEP`] of the range, both ends
/// included.
fn mark_positions(left: Pixels, width: Pixels) -> impl Iterator<Item = Pixels> {
    let count = (2.0 * FINE_LIMIT / MARK_STEP) as usize;
    (0..=count).map(move |index| left + width * (index as f32 / count as f32))
}

/// One option of the ratio grid: a 45px round well holding a rectangle in the ratio's own proportions (dashed for Free),
/// then its name. The marked option's well is ringed `primary` over `secondary` and its text `foreground`; the others'
/// are ringed `input`, turning `ring` under the pointer, with `muted-foreground` text.
fn ratio_option(
    dialog: &WeakEntity<CropDialog>,
    option: &'static RatioOption,
    marked: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = ElementId::Name(format!("crop-ratio-{}", option.key).into());
    let focus = focus_handle(&id, window, cx);
    let focused = keyboard_focused(&focus, window);
    let theme = cx.theme();
    let (primary, secondary, input, ring) = (theme.primary, theme.secondary, theme.input, theme.ring);
    let text = if marked { theme.foreground } else { theme.muted_foreground };
    let key = option.key;
    let state = if marked { "marked" } else { "unmarked" };
    let name = option.text().to_string();

    let well = WELL_SIZE * RATIO_BOX_SCALE;
    let (box_width, box_height) = option.boxed;
    let shape = div()
        .flex_none()
        .w(px((box_width * RATIO_BOX_SCALE).round()))
        .h(px((box_height * RATIO_BOX_SCALE).round()));
    let shape = match key {
        FREE => shape
            .child(canvas(|_, _, _| {}, move |bounds, _, window, _| paint_dashes(bounds, text, window)).size_full()),
        _ => shape.rounded(SHAPE_RADIUS).border(SHAPE_BORDER).border_color(text),
    };

    let dialog = dialog.clone();
    BaseButton::new(id)
        .debug_selector(move || format!("crop-ratio-{key}:{state}"))
        .accessibility_label(name.clone())
        .aria_toggled(if marked { Toggled::True } else { Toggled::False })
        .track_focus(&focus)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        // Kit's base button centres what it holds; the reference's is `text-left`.
        .justify_start()
        .gap_2()
        .rounded(RADIUS_MD)
        .text_size(px(12.0))
        .line_height(px(12.0))
        .cursor_pointer()
        .when(focused, |button| {
            button.shadow(vec![BoxShadow::new(px(0.0), px(0.0), ring).spread_radius(px(2.0))])
        })
        .on_click(move |_, _, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.choose_ratio(key, cx));
        })
        .child(
            div()
                .flex()
                .flex_none()
                .size(px(well))
                .items_center()
                .justify_center()
                .rounded_full()
                .border(WELL_BORDER)
                .map(|well| match marked {
                    true => well.border_color(primary).bg(secondary),
                    false => well.border_color(input).hover(move |style| style.border_color(ring)),
                })
                .child(shape),
        )
        .child(div().min_w_0().truncate().text_color(text).child(name))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::component::input::InputState;
    use gpui_kit::{Bounds, Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px, size};

    use super::{CropDialog, INSET, mark_positions};
    use crate::images::{test_admit, test_record};

    const A: &str = "/photos/a.jpg";

    /// The window at 1280×720 with a `width` × `height` photograph open and the dialog up over it.
    fn open(width: u32, height: u32, cx: &mut TestAppContext) -> (Entity<CropDialog>, &mut VisualTestContext) {
        let (_, cx) = crate::app::test_frame(cx);
        // Focus and blur are reported only in an active window.
        cx.update(|window, _| window.activate_window());
        test_admit(vec![test_record(A, width, height)], cx);
        cx.update(|_, cx| crate::crop::open(Path::new(A), cx));
        cx.run_until_parked();
        let dialog = crate::app::test_crop_dialog(cx).expect("the dialog opened");
        (dialog, cx)
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn rectangle(dialog: &Entity<CropDialog>, cx: &mut VisualTestContext) -> (u32, u32) {
        cx.update(|_, cx| dialog.read(cx).cropper().read(cx).rectangle())
    }

    fn field(dialog: &Entity<CropDialog>, width: bool, cx: &mut VisualTestContext) -> Entity<InputState> {
        cx.update(|_, cx| {
            let dialog = dialog.read(cx);
            if width { dialog.width.clone() } else { dialog.height.clone() }
        })
    }

    fn text(input: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
        cx.update(|_, cx| input.read(cx).value().to_string())
    }

    /// Focuses `input`, selects what it holds and types `typed` over it: an empty `typed` deletes it.
    fn type_into(input: &Entity<InputState>, typed: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
            window.draw(cx).clear(cx);
        });
        if typed.is_empty() {
            cx.simulate_keystrokes("backspace");
        } else {
            cx.simulate_input(typed);
        }
        cx.run_until_parked();
    }

    /// Moves focus out of the field, and draws the frame that reports it.
    fn leave(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.blur(cx);
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    fn slider(dialog: &Entity<CropDialog>, cx: &mut VisualTestContext) -> f32 {
        cx.update(|_, cx| dialog.read(cx).rotation.read(cx).value().end())
    }

    // 3.2

    #[gpui::test]
    fn the_card_is_the_window_inset_by_thirty_two(cx: &mut TestAppContext) {
        let (_, cx) = open(4000, 3000, cx);
        let card = cx.debug_bounds("crop-card").expect("the card is drawn");
        assert_eq!(card, Bounds::new(point(INSET, INSET), size(px(1280.0) - INSET * 2.0, px(720.0) - INSET * 2.0)));

        let column = cx.debug_bounds("crop-column").expect("the column is drawn");
        assert_eq!(column.size.width, super::COLUMN);
        assert_eq!(column.right(), card.right() - px(1.0), "the column is not at the card's right");
    }

    #[gpui::test]
    fn the_pane_is_dotted_whatever_the_canvas_draws(cx: &mut TestAppContext) {
        let (_, cx) = open(4000, 3000, cx);
        assert!(cx.debug_bounds("preview-particles").is_some(), "the canvas is not on the particle field");

        let dotted = cx.debug_bounds("crop-dotted").expect("the dotted surface is not drawn");
        let pane = cx.debug_bounds("crop-pane").expect("the pane is drawn");
        assert!(
            dotted.contains(&pane.origin) && dotted.contains(&point(pane.right() - px(1.0), pane.bottom() - px(1.0)))
        );
    }

    #[gpui::test]
    fn typing_a_width_resizes_the_rectangle_and_keeps_the_typing(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        let width = field(&dialog, true, cx);

        type_into(&width, "2560", cx);

        assert_eq!(rectangle(&dialog, cx), (2560, 4000));
        assert_eq!(text(&width, cx), "2560", "the field was rewritten under the typing");
        assert_eq!(text(&field(&dialog, false, cx), cx), "4000");
    }

    #[gpui::test]
    fn an_emptied_field_that_is_left_commits_the_minimum(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        let width = field(&dialog, true, cx);

        type_into(&width, "", cx);
        assert_eq!(rectangle(&dialog, cx), (6000, 4000), "an emptied field committed before it was left");
        leave(cx);

        // 16 rendition pixels at 6000 / 3072 photograph pixels each, rounded up.
        let minimum = (16.0 * 6000.0 / 3072.0_f64).ceil() as u32;
        assert_eq!(rectangle(&dialog, cx).0, minimum);
        assert_eq!(text(&width, cx), minimum.to_string(), "the field does not show what the rectangle is");
    }

    #[gpui::test]
    fn enter_leaves_the_field(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        let width = field(&dialog, true, cx);
        type_into(&width, "1000", cx);

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        assert!(
            !cx.update(|window, cx| width.read(cx).focus_handle(cx).is_focused(window)),
            "Enter kept the field"
        );
        assert!(cx.debug_bounds("crop-overlay").is_some(), "Enter closed the dialog");
        assert_eq!(rectangle(&dialog, cx), (1000, 4000));
    }

    #[gpui::test]
    fn the_swap_button_transposes_the_fields(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        type_into(&field(&dialog, true, cx), "3000", cx);
        leave(cx);

        click("crop-swap", cx);

        assert_eq!(rectangle(&dialog, cx), (4000, 3000));
        assert_eq!(
            (text(&field(&dialog, true, cx), cx), text(&field(&dialog, false, cx), cx)),
            ("4000".into(), "3000".into())
        );
    }

    // 3.3

    #[gpui::test]
    fn choosing_sixteen_nine_marks_it_and_fits_the_largest_and_swapping_marks_nine_sixteen(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        assert!(cx.debug_bounds("crop-ratio-free:marked").is_some(), "the dialog did not open on Free");

        click("crop-ratio-16:9:unmarked", cx);
        assert!(cx.debug_bounds("crop-ratio-16:9:marked").is_some());
        assert!(cx.debug_bounds("crop-ratio-free:unmarked").is_some(), "two options are marked");
        assert_eq!(rectangle(&dialog, cx), (6000, 3375));

        click("crop-swap", cx);
        assert!(cx.debug_bounds("crop-ratio-9:16:marked").is_some(), "the swap did not mark the inverse");
        let (width, height) = rectangle(&dialog, cx);
        assert!(
            (f64::from(width) * 16.0 - f64::from(height) * 9.0).abs() <= 16.0,
            "{width}x{height} is not 9:16"
        );
    }

    #[gpui::test]
    fn the_quarter_turn_after_a_fine_rotation_puts_the_slider_at_zero(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        let cropper = cx.update(|_, cx| dialog.read(cx).cropper().clone());
        cx.update(|_, cx| cropper.update(cx, |cropper, cx| cropper.set_fine_rotation(7.0, cx)));
        cx.run_until_parked();
        assert_eq!(slider(&dialog, cx), 7.0, "the slider does not follow the cropper");

        click("crop-rotate", cx);
        assert_eq!(slider(&dialog, cx), 0.0);
        assert_eq!(cx.update(|_, cx| cropper.read(cx).crop().map(|crop| crop.millidegrees())), Some(90_000));
    }

    #[gpui::test]
    fn reset_marks_free_and_puts_the_slider_at_zero(cx: &mut TestAppContext) {
        let (dialog, cx) = open(6000, 4000, cx);
        click("crop-ratio-4:3:unmarked", cx);
        click("crop-flip-horizontal", cx);
        let cropper = cx.update(|_, cx| dialog.read(cx).cropper().clone());
        cx.update(|_, cx| cropper.update(cx, |cropper, cx| cropper.set_fine_rotation(-20.0, cx)));
        cx.run_until_parked();

        click("crop-reset", cx);

        assert!(cx.debug_bounds("crop-ratio-free:marked").is_some(), "Reset did not mark Free");
        assert_eq!(slider(&dialog, cx), 0.0);
        assert_eq!(rectangle(&dialog, cx), (6000, 4000));
        assert_eq!(cx.update(|_, cx| cropper.read(cx).flips()), (false, false));
    }

    #[gpui::test]
    fn the_ruler_spans_the_track_as_the_references_does(cx: &mut TestAppContext) {
        let (_, cx) = open(6000, 4000, cx);
        let ruler = cx.debug_bounds("crop-marks").expect("the marks are drawn");
        let row = cx.debug_bounds("crop-rotation").expect("the slider is drawn");
        assert_eq!((ruler.left(), ruler.right()), (row.left(), row.right()), "the ruler is not the track's width");

        let marks: Vec<_> = mark_positions(ruler.left(), ruler.size.width).collect();
        assert_eq!(marks.len(), 13);
        assert_eq!((marks[0], marks[12]), (row.left(), row.right()));
        assert_eq!(marks[6], row.left() + row.size.width / 2.0, "the middle mark is not at 0°");
    }
}
