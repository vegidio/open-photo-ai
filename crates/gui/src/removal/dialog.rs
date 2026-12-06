//! The Object Removal dialog (screen 20a): the canvas, and a column of the mode, the tool and the brush, the mask's
//! colour and opacity, Clear mask, the zoom hint, and Cancel and Apply.
//!
//! **Layout.** The card stands 32px in from every edge of the window, a title bar with its close control over a row:
//! on the left the canvas on the dotted surface, drawn whatever the preview canvas is set to, as Crop/Rotate does; on
//! the right a 256px column, its groups 18px apart.
//!
//! **No way out but Apply writes the mask.** The dialog edits a copy (the canvas's), so Cancel, the close control and
//! Escape simply drop it, and a press on the backdrop does nothing. Apply records the copy through [`store::set`] and
//! closes; it is unavailable while the mask is empty, as Clear mask is. The tool settings are remembered when the
//! dialog goes, by any route, and only if one changed.
//!
//! **Keys.** The dialog's body holds its own focus, taken when it opens, under the `ObjectRemoval` key context: ⌘Z and
//! ⇧⌘Z on macOS, Ctrl+Z and Ctrl+Y or Ctrl+Shift+Z elsewhere, undo and redo a step; neither runs in the middle of a
//! stroke. Escape still reaches Kit's dialog above it. A text field keeps its own: its `Input` context is nearer the
//! focus, so ⌘Z there undoes the typing, and Space types rather than pans.
//!
//! **Which GPUI-Kit layer.** The surface is [`ui::modal`](crate::ui::modal). Mode and Tool are
//! [`ui::SegmentedControl`](crate::ui::SegmentedControl) (Kit's base `ToggleGroup`), labelled, with Auto disabled on its
//! own once automatic selection could not be prepared. The brush is [`ui::Slider`] (Kit's base slider). The colour is
//! Kit's styled `ColorPicker`, its swatch sized to the design's 34px through `Sizable` with the five 20-series colours
//! featured; the opacity Kit's styled `Input` with a `%` suffix. The buttons are [`ui::Button`] (Kit's styled button).
//! The canvas is raw GPUI; [`super::canvas`] says why.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input as KitInput, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, Size as KitSize};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rust_i18n::t;

use super::canvas::{AutoEvent, MaskChanged, RemovalCanvas};
use super::prefs::{BRUSH_MAX, BRUSH_MIN, Colour, RemovalPrefs, parse_opacity};
use super::{Mode, Tool, store};
use crate::assets::icon;
use crate::images::ImageRecord;
use crate::images::crop::Crop;
use crate::settings;
use crate::surface;
use crate::theme::{ActiveAppTheme, RADIUS_MD, TEXT_13};
use crate::ui::{Button, ButtonVariant, Segment, SegmentedControl, Slider, modal};

/// How far the card stands in from every edge of the window.
pub const INSET: Pixels = px(32.0);

/// The right column's width.
pub const COLUMN: Pixels = px(256.0);

/// The colour swatch's side.
const SWATCH: Pixels = px(34.0);

/// The opacity field's width.
const OPACITY_WIDTH: Pixels = px(76.0);

/// The dialog's key context, where Undo and Redo are bound.
pub const CONTEXT: &str = "ObjectRemoval";

/// The five colours the picker features, screen 20a's: red, magenta, blue, green and yellow.
const FEATURED: [u32; 5] = [0xef4444, 0xd946ef, 0x3b82f6, 0x22c55e, 0xfacc15];

actions!(object_removal, [Undo, Redo]);

/// Which keystrokes undo and redo on `target_os`, as [`init`] binds them.
pub fn bindings(target_os: &str) -> Vec<(&'static str, bool)> {
    match target_os {
        "macos" => vec![("cmd-z", false), ("cmd-shift-z", true)],
        _ => vec![("ctrl-z", false), ("ctrl-y", true), ("ctrl-shift-z", true)],
    }
}

/// Binds Undo and Redo in the dialog's key context, as this platform spells them.
pub fn init(cx: &mut App) {
    let os = if cfg!(target_os = "macos") { "macos" } else { "other" };
    cx.bind_keys(bindings(os).into_iter().map(|(keys, redo)| match redo {
        false => KeyBinding::new(keys, Undo, Some(CONTEXT)),
        true => KeyBinding::new(keys, Redo, Some(CONTEXT)),
    }));
}

/// The dialog is done with, whichever way it was left.
pub struct Closed;

/// The open Object Removal dialog.
pub struct RemovalDialog {
    /// The image it masks.
    path: PathBuf,
    canvas: Entity<RemovalCanvas>,
    /// The tool settings as they are now, written back when the dialog goes. Its tool is the one remembered.
    prefs: RemovalPrefs,
    /// The tool in use: the one remembered, but Brush on an opening where automatic selection could not be prepared.
    tool: Tool,
    brush: Entity<SliderState>,
    brush_focus: FocusHandle,
    colour: Entity<ColorPickerState>,
    opacity: Entity<InputState>,
    /// The body's own focus, under [`CONTEXT`].
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for RemovalDialog {}

impl RemovalDialog {
    /// The dialog over `record`'s photograph framed by `crop`, opened on the image's mask where it has one, with the
    /// remembered tool settings.
    pub fn new(record: &ImageRecord, crop: Option<Crop>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = settings::get(cx).object_removal;
        let kept = store::get(&record.path, cx);
        let canvas = cx.new(|cx| RemovalCanvas::new(record, crop, kept.as_ref().map(|kept| &*kept.mask), prefs, cx));

        let brush = cx.new(|_| {
            SliderState::new()
                .min(f32::from(BRUSH_MIN))
                .max(f32::from(BRUSH_MAX))
                .step(1.0)
                .default_value(f32::from(prefs.brush))
        });
        let colour = cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla_of(prefs.colour)));
        let opacity = cx.new(|cx| InputState::new(window, cx).default_value(prefs.opacity.to_string()));

        let subscriptions = vec![
            // The dialog is drawn as a cached view, which only what it observes redraws.
            cx.observe(&brush, |_, _, cx| cx.notify()),
            cx.observe(&colour, |_, _, cx| cx.notify()),
            cx.observe(&opacity, |_, _, cx| cx.notify()),
            cx.subscribe(&canvas, |_, _, _: &MaskChanged, cx| cx.notify()),
            // A failure makes Auto unavailable, and Brush the tool in use; what is remembered stays as it was.
            cx.subscribe(&canvas, |this, _, event: &AutoEvent, cx| {
                if *event == AutoEvent::Failed {
                    this.tool = Tool::Brush;
                }
                cx.notify();
            }),
            cx.subscribe(&brush, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    this.set_brush(value.end().round() as u16, cx);
                }
            }),
            cx.subscribe(&colour, |this, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(hsla)) = event {
                    this.set_colour(colour_of(*hsla), cx);
                }
            }),
            cx.subscribe_in(&opacity, window, |this, input, event: &InputEvent, window, cx| {
                this.opacity_event(input, event, window, cx);
            }),
        ];
        let tool = canvas.read(cx).tool();
        Self {
            path: record.path.clone(),
            canvas,
            prefs,
            tool,
            brush,
            brush_focus: cx.focus_handle().tab_stop(true),
            colour,
            opacity,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// The image the dialog masks.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The body's focus, which the shell gives the dialog when it opens.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The canvas the dialog mounts.
    #[cfg(test)]
    pub fn canvas(&self) -> &Entity<RemovalCanvas> {
        &self.canvas
    }

    // ── Controls ────────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.prefs.mode = mode;
        self.canvas.update(cx, |canvas, cx| canvas.set_mode(mode, cx));
        cx.notify();
    }

    /// Chooses the tool. Auto is refused, and changes nothing, once automatic selection could not be prepared.
    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if tool == Tool::Auto && self.canvas.read(cx).auto_failed() {
            return;
        }
        self.prefs.tool = tool;
        self.tool = tool;
        self.canvas.update(cx, |canvas, cx| canvas.set_tool(tool, cx));
        cx.notify();
    }

    fn set_brush(&mut self, brush: u16, cx: &mut Context<Self>) {
        let brush = brush.clamp(BRUSH_MIN, BRUSH_MAX);
        self.prefs.brush = brush;
        self.canvas.update(cx, |canvas, cx| canvas.set_brush(f32::from(brush), cx));
        cx.notify();
    }

    fn set_colour(&mut self, colour: Colour, cx: &mut Context<Self>) {
        self.prefs.colour = colour;
        self.canvas.update(cx, |canvas, cx| canvas.set_colour(colour, cx));
        cx.notify();
    }

    /// Sets the opacity, brought inside 0 to 100, and shows it in the field.
    pub fn set_opacity(&mut self, opacity: u8, window: &mut Window, cx: &mut Context<Self>) {
        let opacity = opacity.min(super::prefs::OPACITY_MAX);
        self.prefs.opacity = opacity;
        self.canvas.update(cx, |canvas, cx| canvas.set_opacity(opacity, cx));
        let text = opacity.to_string();
        if self.opacity.read(cx).value() != text {
            self.opacity.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        cx.notify();
    }

    /// The opacity field commits on Enter or when it is left: a number is brought inside the range, anything else
    /// puts back what was there.
    fn opacity_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.focus.focus(window, cx),
            InputEvent::Blur => {
                let typed = parse_opacity(&input.read(cx).value()).unwrap_or(self.prefs.opacity);
                self.set_opacity(typed, window, cx);
            }
            InputEvent::Change | InputEvent::Focus => {}
        }
    }

    /// Empties the mask, as one step.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.clear(cx));
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.undo(cx));
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.redo(cx));
    }

    /// Remembers the tool settings, if one changed. Every way the dialog closes calls this: Apply, Cancel, Escape and
    /// the close control here, and the shell when the image closes behind the dialog.
    pub fn remember(&self, cx: &mut App) {
        remember(self.prefs, cx);
    }

    /// The tool settings as they stand, for [`remember`] when the dialog is read rather than updated.
    pub fn current_prefs(&self) -> RemovalPrefs {
        self.prefs
    }

    /// Apply: records the mask as the image's and closes. Nothing while the mask is empty. The image's first mask is an
    /// Object Removal the user added, for analytics; an edited mask applied again is not.
    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An opacity typed but not yet committed is kept, as leaving its field would keep it.
        if self.opacity.read(cx).focus_handle(cx).is_focused(window)
            && let Some(opacity) = parse_opacity(&self.opacity.read(cx).value())
        {
            self.set_opacity(opacity, window, cx);
        }
        let canvas = self.canvas.read(cx);
        if canvas.is_empty() || canvas.is_busy() {
            return;
        }
        let mask = canvas.mask().clone();
        let had_one = store::contains(&self.path, cx);
        store::set(&self.path, mask, cx);
        if !had_one && store::contains(&self.path, cx) {
            crate::events::enhancement_added(opai::Family::ObjectRemoval, crate::events::EnhancementSource::Manual);
        }
        self.remember(cx);
        cx.emit(Closed);
    }

    /// Escape, the close control or Cancel: the mask is left as it was.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.remember(cx);
        cx.emit(Closed);
    }
}

/// Writes `prefs` to the settings, if they differ from what is stored.
pub fn remember(prefs: RemovalPrefs, cx: &mut App) {
    if settings::get(cx).object_removal != prefs {
        settings::update(cx, |settings| settings.object_removal = prefs);
    }
}

/// `colour` as GPUI's colour.
fn hsla_of(colour: Colour) -> Hsla {
    let [red, green, blue] = colour.0;
    rgb((u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)).into()
}

/// GPUI's colour as an opaque [`Colour`], its alpha dropped.
fn colour_of(hsla: Hsla) -> Colour {
    let rgba = Rgba::from(hsla);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Colour([channel(rgba.r), channel(rgba.g), channel(rgba.b)])
}

/// The dialog over the frame, for the shell to draw last while it is up.
pub fn overlay(dialog: &Entity<RemovalDialog>, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    let title = SharedString::from(t!("removal.title").to_string());
    let dismiss: modal::OnDismiss = Rc::new({
        let dialog = dialog.downgrade();
        move |_, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.dismiss(cx));
        }
    });
    let viewport = window.viewport_size();

    let card = modal::surface("removal", (viewport.width - INSET * 2.0).max(px(0.0)), cx)
        .absolute()
        .top(INSET)
        .bottom(INSET)
        .left(INSET)
        .child(modal::closable_title_bar("removal", title.clone(), dismiss.clone(), cx))
        // Not cached, for the reason the Crop/Rotate dialog records.
        .child(div().flex().flex_1().min_h_0().child(dialog.clone()));

    modal::overlay("removal", focus, Some(title), card, modal::Dismiss::Escape(dismiss), cx)
}

impl Render for RemovalDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();

        div()
            .debug_selector(|| "removal-body".into())
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            // Space held pans the canvas. Here, on the focused body every control of the dialog sits inside, because a
            // key reaches only the focused element's path; not while a text field has the keyboard, which types it.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "space" && !typing(window) {
                    this.canvas.update(cx, |canvas, cx| canvas.set_space(true, cx));
                }
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" {
                    this.canvas.update(cx, |canvas, cx| canvas.set_space(false, cx));
                }
            }))
            .relative()
            .flex()
            .size_full()
            .child(
                div()
                    .debug_selector(|| "removal-dotted".into())
                    .absolute()
                    .inset_0()
                    .child(surface::dotted(surface::CANVAS_PITCH, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "removal-pane".into())
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().absolute().inset_0().child(self.canvas.clone())),
            )
            .child(self.column(&this, window, cx))
    }
}

impl RemovalDialog {
    /// The right-hand column.
    fn column(&self, this: &WeakEntity<Self>, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (border, foreground, muted) = (theme.border, theme.foreground, theme.muted_foreground);
        let card = cx.app_theme().card;
        let mono = theme.mono_font_family.clone();
        let empty = self.canvas.read(cx).is_empty();
        let heading = |text: String| div().text_size(TEXT_13).line_height(px(19.5)).text_color(foreground).child(text);
        let group = || div().flex().flex_col().flex_none().gap_2();
        let divider = || div().flex_none().h(px(1.0)).bg(border);

        let mode = {
            let this = this.clone();
            SegmentedControl::new(
                "removal-mode",
                vec![
                    Segment::new(Mode::Paint, icon::REMOVAL_PAINT, t!("removal.paint").to_string(), None),
                    Segment::new(Mode::Erase, icon::REMOVAL_ERASE, t!("removal.erase").to_string(), None),
                ],
            )
            .labelled()
            .selected(Some(self.prefs.mode))
            .on_change(move |mode, _, cx| {
                let _ = this.update(cx, |dialog, cx| dialog.set_mode(*mode, cx));
            })
        };
        let tool = {
            let this = this.clone();
            let failed = self.canvas.read(cx).auto_failed();
            let tooltip = failed.then(|| t!("removal.autoFailed").to_string().into());
            let mut auto = Segment::new(Tool::Auto, icon::REMOVAL_AUTO, t!("removal.auto").to_string(), tooltip);
            auto.disabled = failed;
            SegmentedControl::new(
                "removal-tool",
                vec![Segment::new(Tool::Brush, icon::REMOVAL_BRUSH, t!("removal.brush").to_string(), None), auto],
            )
            .labelled()
            .selected(Some(self.tool))
            .on_change(move |tool, _, cx| {
                let _ = this.update(cx, |dialog, cx| dialog.set_tool(*tool, cx));
            })
        };

        let brush = div()
            .debug_selector(|| "removal-brush".into())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .mt_1()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(t!("removal.brushSize").to_string())
                    .child({
                        let size = format!("{} px", self.prefs.brush);
                        div()
                            .debug_selector({
                                let size = size.clone();
                                move || format!("removal-brush-size:{size}")
                            })
                            .font_family(mono.clone())
                            .text_color(foreground)
                            .child(size)
                    }),
            )
            .child(Slider::new(&self.brush).focus(&self.brush_focus).label(t!("removal.brushSize").to_string()));

        let hint = match (self.prefs.mode, self.tool) {
            (Mode::Paint, Tool::Brush) => t!("removal.hintPaintBrush"),
            (Mode::Erase, Tool::Brush) => t!("removal.hintEraseBrush"),
            (Mode::Paint, Tool::Auto) => t!("removal.hintPaintAuto"),
            (Mode::Erase, Tool::Auto) => t!("removal.hintEraseAuto"),
        };
        let hint = hint.to_string();
        let hint = div()
            .debug_selector({
                let hint = hint.clone();
                move || format!("removal-hint:{hint}")
            })
            .mt(px(2.0))
            .text_size(px(12.0))
            .line_height(px(12.0 * 1.55))
            .text_color(muted)
            .child(hint);

        let mask = group().child(heading(t!("removal.mask").to_string())).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div().flex_none().debug_selector(|| "removal-colour".into()).child(
                        ColorPicker::new(&self.colour)
                            .featured_colors(FEATURED.iter().map(|hex| rgb(*hex).into()).collect())
                            .accessibility_label(t!("removal.colour").to_string())
                            .with_size(KitSize::Size(SWATCH)),
                    ),
                )
                .child({
                    let hex = self.prefs.colour.hex();
                    div()
                        .debug_selector({
                            let hex = hex.clone();
                            move || format!("removal-hex:{hex}")
                        })
                        .flex_1()
                        .min_w_0()
                        .text_size(TEXT_13)
                        .font_family(mono.clone())
                        .text_color(foreground)
                        .child(hex)
                })
                .child(self.opacity_field(window, cx)),
        );

        let clear = this.clone();
        let (cancel, apply) = (this.clone(), this.clone());
        let footer = div()
            .flex()
            .flex_none()
            .gap_3()
            .child(
                div().flex_1().debug_selector(|| "removal-cancel".into()).child(
                    Button::new("removal-cancel")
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
                div().flex_1().debug_selector(move || format!("removal-apply:{}", availability(!empty))).child(
                    Button::new("removal-apply")
                        .label(t!("common.apply").to_string())
                        .disabled(empty)
                        .w_full()
                        .h_9()
                        .font_weight(FontWeight::NORMAL)
                        .on_click(move |_, window, cx| {
                            let _ = apply.update(cx, |dialog, cx| dialog.apply(window, cx));
                        }),
                ),
            );

        div()
            .debug_selector(|| "removal-column".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(COLUMN)
            .gap(px(18.0))
            .overflow_hidden()
            .border_l_1()
            .border_color(border)
            .bg(card)
            .p_4()
            // The controls scroll, as 20a's column does, and Cancel and Apply stay pinned under them: at the window's
            // smallest height the controls are taller than the card.
            .child(
                div()
                    .id("removal-controls")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(18.0))
                    .overflow_y_scroll()
                    .child(group().child(heading(t!("removal.mode").to_string())).child(mode))
                    .child(
                        group()
                            .child(heading(t!("removal.tool").to_string()))
                            .child(tool)
                            // Screen 20b: Auto has no brush.
                            .when(self.tool == Tool::Brush, |group| group.child(brush))
                            .child(hint),
                    )
                    .child(divider())
                    .child(mask)
                    .child(divider())
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(move || format!("removal-clear:{}", availability(!empty)))
                            .child(
                                Button::new("removal-clear")
                                    .variant(ButtonVariant::Outline)
                                    .icon(Icon::default().path(icon::REMOVAL_CLEAR).size(px(15.0)))
                                    .label(t!("removal.clear").to_string())
                                    .disabled(empty)
                                    .w_full()
                                    .h_9()
                                    .border_color(theme.input)
                                    .bg(theme.transparent)
                                    .font_weight(FontWeight::NORMAL)
                                    .on_click(move |_, _, cx| {
                                        let _ = clear.update(cx, |dialog, cx| dialog.clear(cx));
                                    }),
                            ),
                    )
                    // Screen 20a: the undo keys, then the zoom and the Space pan, 8px apart.
                    .child(
                        div()
                            .debug_selector(|| "removal-hints".into())
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap_2()
                            .text_center()
                            .text_size(TEXT_13)
                            .line_height(px(13.0 * 1.6))
                            .text_color(muted)
                            .child(undo_hint(cfg!(target_os = "macos")))
                            .child(
                                div()
                                    .debug_selector(|| "removal-zoom-hint".into())
                                    .child(t!("removal.zoomHint").to_string()),
                            ),
                    ),
            )
            .child(footer)
    }

    /// The opacity field: 76px wide, the number in mono with a `%` after it.
    fn opacity_field(&self, _: &mut Window, cx: &App) -> impl IntoElement {
        let theme = cx.theme();
        let suffix = div().flex_none().text_size(TEXT_13).text_color(theme.muted_foreground).child("%");
        let input = KitInput::new(&self.opacity)
            .id("removal-opacity")
            .aria_label(t!("removal.opacity").to_string())
            .suffix(suffix)
            .focus_bordered(false);
        // `Styled::h` by name: Kit's own `h` sets only a multi-line input's height.
        let input = Styled::h(input, SWATCH)
            .w_full()
            .gap(px(6.0))
            .px(px(10.0))
            .py_0()
            .rounded(RADIUS_MD)
            .border_1()
            .border_color(theme.input)
            .bg(theme.background)
            .text_size(TEXT_13)
            .font_weight(FontWeight::NORMAL)
            .font_family(theme.mono_font_family.clone());
        div().debug_selector(|| "removal-opacity".into()).flex_none().w(OPACITY_WIDTH).child(input)
    }
}

/// The undo hint, naming the modifier this platform's undo and redo take: Cmd on macOS, and elsewhere Ctrl as the
/// language spells it on a keyboard (Strg in German).
fn undo_hint(macos: bool) -> String {
    let key = if macos { "Cmd".to_string() } else { t!("removal.ctrlKey").to_string() };
    t!("removal.undoHint", key = key).to_string()
}

/// Whether a text field has the keyboard, which Space then types into rather than pans: an input's key context is
/// `Input`.
fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

/// How a control's availability reads in its debug selector.
fn availability(available: bool) -> &'static str {
    if available { "enabled" } else { "disabled" }
}

#[cfg(test)]
mod tests;
