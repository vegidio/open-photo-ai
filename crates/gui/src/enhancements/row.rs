//! The current image's enhancement list in the sidebar (screen 15).
//!
//! One row per enhancement, in apply order: its glyph, its name, and an italic line saying what it will do. A row's
//! remove control is revealed while the pointer is over the row or the control holds keyboard focus: hover alone
//! keeps a list reading as a list rather than as a column of buttons, and focus is how the keyboard reaches it.
//!
//! **The row is the trigger for its options** ([`options`](super::options)): a click, or Enter or Space with the row
//! focused, opens the panel anchored to it, and while it is open the row keeps the `secondary` background, as it does
//! on hover. The row is a focus stop ahead of its ✕, and the ✕ is revealed while either holds keyboard focus.
//!
//! **A skipped enhancement** (screen 06b, [`skipped`](super::skipped)) is drawn in the warning state: the row tinted
//! yellow, its glyph and its line yellow, the line reading "*{model}* skipped", and a yellow `triangle-alert` at its right
//! edge whose hover tooltip explains the skip. With the pointer on the row the icon moves left of the remove control,
//! which keeps its own place and behaviour, so both stay reachable.
//!
//! **The Object Removal row** of an image that carries a mask is drawn first, and is the trigger for the same panel
//! (screen 20a), which edits the image's removal rather than a list entry: its model, and through Edit mask the mask.
//!
//! The row is Kit's base `Button`, which owns its focus, its role and Enter/Space activation. The panel's open state is
//! a Kit base `PopoverState` the row keeps under its key ([`RowCore`], which both kinds of row share), with the
//! upscale's Scale field or the amount field of a bias or a strength beside it, so both survive the re-render an edit
//! causes and leave with the row.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::{Button as BaseButton, Placement, PopoverState};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use opai::Family;
use rust_i18n::t;

use super::intensity::{IntensityField, Kind};
use super::options::Subject;
use super::scale::ScaleField;
use super::{Enhancement, enhancements, options, run, skipped};
use crate::assets::icon;
use crate::settings::enhancements::ModelChoice;
use crate::settings::enhancements::{ENHANCEMENTS, OBJECT_REMOVAL};
use crate::theme::{ActiveAppTheme, TEXT_13};
use crate::ui::tooltip::{self, Align, HoverOptions};
use crate::ui::{Button, ButtonSize, ButtonVariant, keyboard_focused, popup};

/// A row's minimum height.
const ROW_MIN_HEIGHT: Pixels = px(52.0);

/// A row's glyph.
const ROW_GLYPH: Pixels = px(20.0);

/// The remove control's size.
const REMOVE_SIZE: Pixels = px(26.0);

/// The remove control's glyph.
const REMOVE_GLYPH: Pixels = px(16.0);

/// The remove control's inset from the row's right edge.
const REMOVE_RIGHT: Pixels = px(8.0);

/// The warning icon of a skipped row, screen 06b's 16px `triangle-alert`.
const WARNING_GLYPH: Pixels = px(16.0);

/// The warning icon's inset from the row's right edge while the row is not hovered: screen 06b's `right:12px`.
const WARNING_RIGHT: Pixels = px(12.0);

/// The gap between the warning icon and the remove control on a hovered skipped row.
const WARNING_GAP: Pixels = px(4.0);

/// The tint of a skipped row: the warning colour at 7%, screen 06b's `rgba(250,204,21,.07)`.
const WARNING_TINT: f32 = 0.07;

/// The skipped row's tooltip (screen 06b): below the icon, ending past it with its arrow on the icon, 264px wide, in
/// the application's inverted tone, padded 10px by 8px, its 12px text at a 1.45 line height. Its top sits 8px under
/// the icon, which is Kit's arrow box (10px) less 2.
pub(crate) const WARNING_TOOLTIP: HoverOptions = HoverOptions {
    placement: Placement::Bottom,
    offset: px(-2.0),
    width: Some(px(264.0)),
    line_height: Some(px(12.0 * 1.45)),
    padding: Some((px(10.0), px(8.0))),
    align: Align::End,
    ..HoverOptions::DEFAULT
};

/// The list of the image at `path`, or nothing while it has none: its Object Removal row first, where it carries a
/// mask, then its enhancements.
pub fn list(path: &Path, cx: &App) -> Option<Div> {
    let entries = enhancements(cx).read(cx).get(path).to_vec();
    let kept = crate::removal::store::get(path, cx);
    let removal =
        kept.as_ref()
            .map(|kept| RemovalRow { path: path.to_path_buf(), line: kept.line(), model: kept.model });
    let operation = kept.as_ref().map(|kept| &kept.removal);
    // A row's place on the list, counted from 0, which the digit keys name.
    let first = usize::from(removal.is_some());
    if entries.is_empty() && removal.is_none() {
        return None;
    }
    // Which rows the held result marks skipped, at the framing the image is drawn at now.
    let run = run::try_run(cx);
    let held = run.as_ref().and_then(|run| run.read(cx).held());
    let crop = crate::images::framings::get(path, cx);
    let marks: Vec<bool> = (0..entries.len())
        .map(|index| held.is_some_and(|held| skipped::marked(held, path, operation, crop, &entries, index)))
        .collect();
    Some(
        div()
            .debug_selector(|| "enhancement-list".into())
            .flex()
            .flex_col()
            .py_2()
            .children(removal)
            .children(entries.into_iter().zip(marks).enumerate().map(|(place, (enhancement, skipped))| {
                EnhancementRow { path: path.to_path_buf(), enhancement, skipped, place: first + place }
            })),
    )
}

/// Each drawn row's panel and focus, by its image and its place on the list, for [`open_options`] to reach.
#[derive(Default)]
struct DrawnRows(HashMap<(PathBuf, usize), (WeakEntity<PopoverState>, FocusHandle)>);

impl Global for DrawnRows {}

/// Records the row drawn at `place` on the list of the image at `path`, forgetting rows no longer drawn.
fn register(path: &Path, place: usize, core: &RowCore, cx: &mut App) {
    let rows = &mut cx.default_global::<DrawnRows>().0;
    rows.retain(|_, (popover, _)| popover.upgrade().is_some());
    rows.insert((path.to_path_buf(), place), (core.popover.downgrade(), core.trigger.clone()));
}

/// Opens the options of the row at `place` on the current image's list, counted from 0, as a press on the row would,
/// with the keyboard in them: what the digit keys do. Nothing past the end of the list, nor while they are open.
pub fn open_options(place: usize, window: &mut Window, cx: &mut App) {
    let Some(path) = crate::images::files::files(cx).read(cx).current().map(|record| record.path.clone()) else {
        return;
    };
    let rows = enhancements(cx).read(cx).get(&path).len() + usize::from(crate::removal::store::contains(&path, cx));
    if place >= rows {
        return;
    }
    let Some((popover, focus)) = cx
        .try_global::<DrawnRows>()
        .and_then(|drawn| drawn.0.get(&(path, place)))
        .and_then(|(popover, focus)| Some((popover.upgrade()?, focus.clone())))
    else {
        return;
    };
    if !popover.read(cx).is_open() {
        // As a press does: the row takes focus first, so closing the panel returns it there.
        focus.focus(window, cx);
        toggle(&popover, false, window, cx);
    }
}

/// Closes the options of any row that has them open: what closing an image from the keyboard does first, since they act
/// on its list.
pub fn dismiss_options(window: &mut Window, cx: &mut App) {
    let open: Vec<_> = cx
        .try_global::<DrawnRows>()
        .map(|drawn| drawn.0.values().filter_map(|(popover, _)| popover.upgrade()).collect())
        .unwrap_or_default();
    for popover in open {
        if popover.read(cx).is_open() {
            popup::dismiss(&popover, window, cx);
        }
    }
}

/// The key context of a row, which hears Delete and Backspace itself ([`remove_on_key`]). Declared so the shell, which
/// takes the keyboard back from a pressed control that reads none of its own keys, leaves it with a row that was
/// clicked.
const CONTEXT: &str = "EnhancementRow";

/// What Delete and Backspace do on a row while its trigger or its remove control has the keyboard: what its ✕ does.
/// Only there, so a key typed in its panel's fields stays theirs.
fn remove_on_key(
    core: &RowCore,
    remove: Rc<dyn Fn(&mut App)>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + use<> {
    let (trigger, own) = (core.trigger.clone(), core.remove.clone());
    move |event, window, cx| {
        let key = event.keystroke.key.as_str();
        if matches!(key, "delete" | "backspace")
            && !event.keystroke.modifiers.modified()
            && (trigger.is_focused(window) || own.is_focused(window))
        {
            remove(cx);
            cx.stop_propagation();
        }
    }
}

/// The Object Removal row of an image that carries a mask: the eraser, the name, the model that removes what is masked
/// and the share of the photograph the mask covers. Operating it opens its options (screen 20a): the model tray, and
/// the Mask block whose Edit mask opens the Object Removal dialog on the mask. Its ✕ discards the mask. Drawn with the
/// hover, focus, ✕ reveal and panel of every other row.
#[derive(IntoElement)]
struct RemovalRow {
    path: PathBuf,
    /// The line under the name: the model, the share of the photograph the mask covers, and the model's quality.
    line: String,
    /// The model the image's removal runs, which its options show as chosen.
    model: ModelChoice,
}

/// What the Object Removal row keeps between frames: only what every row keeps.
struct RemovalRowState {
    core: RowCore,
    _popover: Subscription,
}

impl RenderOnce for RemovalRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("removal-row-{}", self.path.display()));
        let state = window.use_keyed_state(ElementId::Name(key.clone()), cx, |_, cx| {
            let core = RowCore::new(cx);
            // The panel opening or closing redraws the view the row is in, which the keyed state notifies.
            let subscription = cx.observe(&core.popover, |_, _, cx| cx.notify());
            RemovalRowState { core, _popover: subscription }
        });
        let core = state.read(cx).core.clone();
        // First on the list whenever it is drawn.
        register(&self.path, 0, &core, cx);
        let RowCore { hovered, trigger: trigger_focus, remove: remove_focus, popover, bounds } = core.clone();
        let open = popover.read(cx).is_open();
        let revealed = hovered || keyboard_focused(&remove_focus, window) || keyboard_focused(&trigger_focus, window);
        let theme = cx.theme();
        let app = cx.app_theme();
        let (border, secondary, input, foreground) = (theme.border, theme.secondary, theme.input, theme.foreground);
        let line = self.line;
        let name = t!(OBJECT_REMOVAL.name).to_string();

        let remove_mask: Rc<dyn Fn(&mut App)> = Rc::new({
            let path = self.path.clone();
            move |cx| {
                if crate::removal::store::remove(&path, cx) {
                    crate::events::enhancement_removed(Family::ObjectRemoval);
                }
            }
        });
        let remove = remove_button(&key, &remove_focus, (secondary, input, foreground), {
            let remove_mask = remove_mask.clone();
            move |cx| remove_mask(cx)
        });
        let trigger =
            trigger_button(&key, || "removal-row-trigger".into(), name.clone(), &popover, &trigger_focus, open);

        let info = div().text_xs().line_height(px(16.0)).italic().text_color(app.foreground_dim).child({
            let drawn = line.clone();
            div().debug_selector(move || format!("removal-info:{drawn}")).child(line)
        });
        let row = row_frame(RowFrame {
            key: &key,
            trigger,
            // An open row is drawn as a hovered one, as every other row is.
            background: (hovered || open).then_some(secondary),
            glyph: (OBJECT_REMOVAL.icon, foreground),
            name,
            info,
            remove,
            remove_selector: revealed.then(|| "removal-remove".to_string()),
        })
        .debug_selector(|| "removal-row".into())
        .border_color(border)
        .key_context(CONTEXT)
        .on_key_down(remove_on_key(&core, remove_mask))
        .on_hover(hover_updater(state.clone(), |state: &mut RemovalRowState| &mut state.core.hovered))
        // Measures the row, which the panel is placed from.
        .child(popup::measure(state, |state| &mut state.core.bounds));

        if !open {
            return row;
        }
        let fields = options::Fields { scale: None, intensity: None };
        row.child(options::panel(&self.path, Subject::Removal(self.model), &popover, bounds, fields, window, cx))
    }
}

/// What both kinds of row draw alike: the trigger with its glyph, name and info line, and the remove control at the
/// right, revealed by the caller.
struct RowFrame<'a> {
    key: &'a SharedString,
    /// The row's trigger, which the layout below is given to.
    trigger: BaseButton,
    background: Option<Hsla>,
    /// The glyph's icon and colour.
    glyph: (&'static str, Hsla),
    name: String,
    /// The line under the name.
    info: Div,
    remove: Button,
    /// The remove slot's selector while it shows; `None` hides it.
    remove_selector: Option<String>,
}

/// A row's frame: everything but its id's selector, its border colour, its hover handler and its extras.
fn row_frame(frame: RowFrame<'_>) -> Stateful<Div> {
    let RowFrame { key, trigger, background, glyph: (glyph, glyph_colour), name, info, remove, remove_selector } =
        frame;
    let revealed = remove_selector.is_some();
    div()
        .id(ElementId::Name(key.clone()))
        .relative()
        .border_b_1()
        .child(
            trigger
                .flex()
                .items_center()
                .justify_start()
                .gap_3()
                .w_full()
                .min_h(ROW_MIN_HEIGHT)
                .py_2()
                .pr(px(40.0))
                .pl_4()
                .text_left()
                .when_some(background, |this, background| this.bg(background))
                .child(Icon::default().path(glyph).size(ROW_GLYPH).flex_none().text_color(glyph_colour))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(px(1.0))
                        .child(div().text_size(TEXT_13).line_height(px(19.5)).child(name))
                        .child(info),
                ),
        )
        // Drawn at zero opacity rather than not drawn while hidden, which keeps it in the tab order. Its selector is
        // given only while it shows, so a test reads "drawn" as "visible". A press on it stops here, so it removes
        // the row without also toggling the row's panel.
        .child(
            div().absolute().top_0().bottom_0().right(REMOVE_RIGHT).flex().items_center().child(
                div()
                    .id(ElementId::Name(format!("{key}-remove-slot").into()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when_some(remove_selector, |this, selector| this.debug_selector(move || selector.clone()))
                    .when(!revealed, |this| this.opacity(0.0))
                    .child(remove),
            ),
        )
}

/// A row's hover handler: records whether the pointer is over it in `state`'s `hovered`, redrawing on a change.
fn hover_updater<S: 'static>(
    state: Entity<S>,
    hovered: fn(&mut S) -> &mut bool,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |now, _, cx| {
        state.update(cx, |state, cx| {
            let flag = hovered(state);
            if *flag != *now {
                *flag = *now;
                cx.notify();
            }
        })
    }
}

/// What every row, of either kind, keeps between frames.
#[derive(Clone)]
struct RowCore {
    hovered: bool,
    /// The row's own focus: the options trigger's.
    trigger: FocusHandle,
    /// The remove control's focus, which reveals it.
    remove: FocusHandle,
    /// Whether the options panel is open, and the focus it returns.
    popover: Entity<PopoverState>,
    /// Where the row was last laid out, which the panel is placed from.
    bounds: Bounds<Pixels>,
}

impl RowCore {
    /// A row's core, made the first time it is drawn, its panel closed. The caller observes [`Self::popover`].
    fn new<S: 'static>(cx: &mut Context<S>) -> Self {
        Self {
            hovered: false,
            trigger: cx.focus_handle(),
            remove: cx.focus_handle(),
            popover: cx.new(|cx| PopoverState::new(false, cx)),
            bounds: Bounds::default(),
        }
    }
}

/// What one enhancement's row keeps between frames.
struct RowState {
    core: RowCore,
    /// The Scale field's text, for an upscale's row.
    scale: Option<Entity<ScaleField>>,
    /// The amount field's text and slider, for a row whose entry carries a bias or a strength.
    intensity: Option<Entity<IntensityField>>,
    _popover: Subscription,
    _intensity: Option<Subscription>,
    /// A face recovery's: a new framing while its panel is open asks for the faces of the new one.
    _framings: Option<Subscription>,
}

/// Opens the panel `popover` holds, or closes it. `was_open` is whether it was open when the row was drawn: a press on
/// the row of an open panel has already closed it as a press outside the panel, and must not reopen it.
fn toggle(popover: &Entity<PopoverState>, was_open: bool, window: &mut Window, cx: &mut App) {
    if popup::toggle(popover, was_open, window, cx) {
        popover.update(cx, |popover, cx| popover.show(window, cx));
    }
}

/// One enhancement on the list.
#[derive(IntoElement)]
struct EnhancementRow {
    path: PathBuf,
    enhancement: Enhancement,
    /// Whether the held result marks it skipped.
    skipped: bool,
    /// Its place on the list, counted from 0.
    place: usize,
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
        let state = window.use_keyed_state(ElementId::Name(key.clone()), cx, |window, cx| {
            RowState::new(&self.path, self.enhancement, window, cx)
        });
        let (core, scale, intensity) = {
            let state = state.read(cx);
            (state.core.clone(), state.scale.clone(), state.intensity.clone())
        };
        register(&self.path, self.place, &core, cx);
        let RowCore { hovered, trigger: trigger_focus, remove: remove_focus, popover, bounds } = core.clone();
        let open = popover.read(cx).is_open();
        // A face recovery counts its image's faces once they are known.
        let faces = (family == Family::FaceRecovery)
            .then(|| crate::faces::faces(cx).read(cx).counts(&self.path))
            .flatten();
        let revealed = hovered || keyboard_focused(&remove_focus, window) || keyboard_focused(&trigger_focus, window);

        let theme = cx.theme();
        let app = cx.app_theme();
        let (border, secondary, input, foreground) = (theme.border, theme.secondary, theme.input, theme.foreground);
        let warning = theme.warning;
        let skipped = self.skipped;
        let (glyph_colour, info_colour) = if skipped { (warning, warning) } else { (foreground, app.foreground_dim) };
        // Screen 06b keeps a skipped row tinted whatever the pointer does; any other row lights on hover or while open.
        let background = if skipped {
            Some(warning.opacity(WARNING_TINT))
        } else {
            (hovered || open).then_some(secondary)
        };
        let line = if skipped { skipped::line(&self.enhancement) } else { self.enhancement.info(faces) };
        let warning_icon = skipped.then(|| {
            let message = skipped::message(&self.enhancement);
            let overlay = tooltip::overlay(ElementId::Name(format!("{key}-tooltip").into()), window, cx);
            (warning_icon(&key, index, message, &overlay, warning, revealed), overlay)
        });

        let remove_entry: Rc<dyn Fn(&mut App)> = Rc::new({
            let path = self.path.clone();
            move |cx| {
                super::update(cx, |list| {
                    let removed = list.remove(&path, family);
                    if removed {
                        crate::events::enhancement_removed(family);
                    }
                    removed
                })
            }
        });
        let remove = remove_button(&key, &remove_focus, (secondary, input, foreground), {
            let remove_entry = remove_entry.clone();
            move |cx| remove_entry(cx)
        });
        let trigger = trigger_button(
            &key,
            move || format!("enhancement-trigger-{index}"),
            t!(presented.name).to_string(),
            &popover,
            &trigger_focus,
            open,
        );

        let info = div()
            .debug_selector(move || format!("enhancement-info-{index}"))
            // 12px text, at a 16px line height rather than GPUI's default.
            .text_xs()
            .line_height(px(16.0))
            .italic()
            .text_color(info_colour)
            .child({
                // Its text in its selector, so a test reads what was drawn.
                let drawn = line.clone();
                div().debug_selector(move || format!("enhancement-info:{drawn}")).child(line)
            });
        let row = row_frame(RowFrame {
            key: &key,
            trigger,
            // An open row is drawn as a hovered one (screen 11): a panel with no visible source reads as lost.
            background,
            glyph: (presented.icon, glyph_colour),
            name: t!(presented.name).to_string(),
            info,
            remove,
            remove_selector: revealed.then(|| format!("enhancement-remove-{index}")),
        })
        .debug_selector(move || format!("enhancement-row-{index}"))
        .border_color(border)
        .key_context(CONTEXT)
        .on_key_down(remove_on_key(&core, remove_entry))
        .on_hover(hover_updater(state.clone(), |state: &mut RowState| &mut state.core.hovered))
        // A skipped row's warning icon, left of the remove control while that shows, and its tooltip's overlay.
        .when_some(warning_icon, |row, (icon, overlay)| row.child(icon).child(overlay))
        // Measures the row, which the panel is placed from.
        .child(popup::measure(state.clone(), |state| &mut state.core.bounds));

        if !open {
            return row.into_any_element();
        }
        let fields = options::Fields { scale: scale.as_ref(), intensity: intensity.as_ref() };
        row.child(options::panel(
            &self.path,
            Subject::Enhancement(self.enhancement),
            &popover,
            bounds,
            fields,
            window,
            cx,
        ))
        .into_any_element()
    }
}

impl RowState {
    /// A row's state, made the first time the row is drawn: its popover, its focus handles, and the fields its panel
    /// edits, which outlive the panel so a typed value survives it closing.
    fn new(path: &Path, enhancement: Enhancement, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let family = enhancement.family;
        let core = RowCore::new(cx);
        let popover = core.popover.clone();
        // The panel opening or closing redraws the view the row is in, which the keyed state notifies. A face
        // recovery's panel opening over an image whose faces are not known asks for them, so its Select faces button
        // does not wait for the chain.
        let detect = (family == Family::FaceRecovery).then(|| path.to_path_buf());
        let subscription = {
            let detect = detect.clone();
            cx.observe(&popover, move |_, popover, cx| {
                if let Some(path) = detect.as_ref().filter(|_| popover.read(cx).is_open()) {
                    crate::faces::detect_unknown(path, cx);
                }
                cx.notify();
            })
        };
        // The faces found at the previous framing were dropped with it, so an open panel asks again, at the new one.
        let framings = detect.map(|path| {
            let popover = popover.clone();
            cx.observe(&crate::images::framings::framings(cx), move |_, _, cx| {
                if popover.read(cx).is_open() {
                    crate::faces::detect_unknown(&path, cx);
                }
            })
        });
        let intensity = Kind::of(enhancement.amount)
            .map(|_| cx.new(|cx| IntensityField::new(path.to_path_buf(), enhancement, window, cx)));
        // A drag shown in the field, or a slider rebuilt for a new range, redraws the view as the popover does.
        let intensity_subscription = intensity.as_ref().map(|field| cx.observe(field, |_, _, cx| cx.notify()));
        Self {
            core,
            scale: (family == Family::Upscale).then(|| cx.new(|cx| ScaleField::new(path.to_path_buf(), window, cx))),
            intensity,
            _popover: subscription,
            _intensity: intensity_subscription,
            _framings: framings,
        }
    }
}

/// A skipped row's warning icon in `colour`, vertically centred at the row's right edge, or left of the remove control
/// while that is `revealed`. Hovering it shows `message` below it in `overlay`. A press on it stops here, so it does
/// not toggle the row's panel.
fn warning_icon(
    key: &str,
    index: usize,
    message: String,
    overlay: &Entity<gpui_kit::base::TooltipOverlay>,
    colour: Hsla,
    revealed: bool,
) -> AnyElement {
    let right = if revealed { REMOVE_RIGHT + REMOVE_SIZE + WARNING_GAP } else { WARNING_RIGHT };
    let icon = div()
        .id(ElementId::Name(format!("{key}-warning").into()))
        .debug_selector(move || format!("enhancement-warning-{index}"))
        .relative()
        .flex()
        .size(WARNING_GLYPH)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(Icon::default().path(icon::TRIANGLE_ALERT_ROW).size(WARNING_GLYPH).text_color(colour));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right(right)
        .flex()
        .items_center()
        .child(tooltip::hover_with(icon, message.into(), overlay, WARNING_TOOLTIP))
        .into_any_element()
}

/// The row's remove control, in the `(rest, hover, foreground)` colours given, which calls `remove`. It rests in the
/// row's own hovered colour, so on a hovered row only its glyph shows, and takes the lighter `hover` only while the
/// pointer is on it: revealing the control is not inviting a press (`gui-enhance`). The colours are this button's own
/// refinements, so no other secondary button changes.
fn remove_button(
    key: &str,
    focus: &FocusHandle,
    (rest, hover, fg): (Hsla, Hsla, Hsla),
    remove: impl Fn(&mut App) + 'static,
) -> Button {
    Button::new(ElementId::Name(format!("{key}-remove").into()))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::IconSm)
        .w(REMOVE_SIZE)
        .h(REMOVE_SIZE)
        .bg(rest)
        .hover_bg(hover)
        .text_color(fg)
        .icon(Icon::default().path(icon::X).size(REMOVE_GLYPH).text_color(fg))
        .accessibility_label(t!("enhancements.remove").to_string())
        .track_focus(focus)
        .on_click(move |_, _, cx| remove(cx))
}

/// The row itself as a button named `name`, drawn with the debug `selector`, which opens and closes its panel: on the
/// press for the pointer, on the click for Enter and Space. `open` is whether the panel is open as the row is drawn.
fn trigger_button(
    key: &str,
    selector: impl Fn() -> String + 'static,
    name: String,
    popover: &Entity<PopoverState>,
    focus: &FocusHandle,
    open: bool,
) -> BaseButton {
    BaseButton::new(ElementId::Name(format!("{key}-trigger").into()))
        .debug_selector(selector)
        .track_focus(focus)
        .accessibility_label(name)
        // The pointer opens and closes the panel on the press, below; Enter and Space reach it as a click.
        .on_click({
            let popover = popover.clone();
            move |event, window, cx| {
                if event.is_keyboard() {
                    let was_open = popover.read(cx).is_open();
                    toggle(&popover, was_open, window, cx);
                }
            }
        })
        .on_mouse_down(MouseButton::Left, {
            let (popover, focus) = (popover.clone(), focus.clone());
            move |_, window, cx| {
                cx.stop_propagation();
                // The press opens the panel before the row would take focus from it, and the popover gives focus back
                // on close to whatever held it on open: so the row takes it first, and Escape, the close control or a
                // press outside returns it to the row, as they do after Enter.
                if !open {
                    focus.focus(window, cx);
                }
                toggle(&popover, open, window, cx);
            }
        })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit as gpui;
    use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
    use opai::Family;

    use crate::app::test_frame;
    use crate::enhancements::options::testing::{apply_mask, click, mask_of};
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
        // The two lines (19.5 + 1 + 16) and 8px of padding above and below fill the 52px minimum to half a pixel past,
        // and the 1px rule is under it.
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
        assert!(cx.debug_bounds("row-options").is_none(), "the press on the control opened the options");
    }

    #[gpui::test]
    fn removing_a_row_sends_its_family(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Sharpen, cx);
        let recording = crate::test_log::Recording::start();

        let sharpen = row(Family::Sharpen, cx).unwrap();
        cx.simulate_mouse_move(sharpen.center(), None, Modifiers::default());
        cx.run_until_parked();
        let remove = cx.debug_bounds(selector("remove", Family::Sharpen)).expect("hovering did not reveal it");
        cx.simulate_click(remove.center(), Modifiers::default());
        cx.run_until_parked();

        let sent = recording.recorded().sent("enhancement_removed");
        let [removed] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!(removed.field("family"), Some("sharpen"));
    }

    /// The fills painted exactly over `bounds` in the last frame, in paint order.
    fn fills_at(bounds: Bounds<Pixels>, cx: &mut VisualTestContext) -> Vec<gpui_kit::Background> {
        cx.update(|window, _| {
            let scaled = bounds.scale(window.scale_factor());
            window
                .painted_quads()
                .into_iter()
                .filter(|quad| (quad.bounds.origin.x - scaled.origin.x).0.abs() <= 0.5)
                .filter(|quad| (quad.bounds.origin.y - scaled.origin.y).0.abs() <= 0.5)
                .filter(|quad| (quad.bounds.size.width - scaled.size.width).0.abs() <= 0.5)
                .filter(|quad| (quad.bounds.size.height - scaled.size.height).0.abs() <= 0.5)
                .map(|quad| quad.background)
                .collect()
        })
    }

    #[gpui::test]
    fn the_remove_control_is_emphasised_only_under_the_pointer(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme;

        let cx = shell(cx);
        add("/photos/a.jpg", Family::Sharpen, cx);
        let (secondary, input) = cx.update(|_, cx| (cx.theme().secondary, cx.theme().input));
        assert_ne!(secondary, input, "the theme draws the two states alike");

        // The pointer on the row, clear of the control: the control is drawn in the row's own colour.
        let sharpen = row(Family::Sharpen, cx).unwrap();
        cx.simulate_mouse_move(
            gpui_kit::point(sharpen.left() + gpui_kit::px(24.0), sharpen.center().y),
            None,
            Modifiers::default(),
        );
        cx.run_until_parked();
        let remove = cx.debug_bounds(selector("remove", Family::Sharpen)).expect("hovering did not reveal it");
        let fills = fills_at(remove, cx);
        assert!(fills.contains(&secondary.into()), "at rest the control is not in the row's colour: {fills:?}");
        assert!(!fills.contains(&input.into()), "at rest the control is already emphasised");

        // The pointer on the control: it takes the lighter fill.
        cx.simulate_mouse_move(remove.center(), None, Modifiers::default());
        cx.run_until_parked();
        let fills = fills_at(remove, cx);
        assert!(fills.contains(&input.into()), "under the pointer the control is not emphasised: {fills:?}");

        // Back on the row: the emphasis goes.
        cx.simulate_mouse_move(
            gpui_kit::point(sharpen.left() + gpui_kit::px(24.0), sharpen.center().y),
            None,
            Modifiers::default(),
        );
        cx.run_until_parked();
        assert!(
            !fills_at(remove, cx).contains(&input.into()),
            "the emphasis stayed after the pointer left the control"
        );
    }

    fn panel(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("row-options")
    }

    /// Tabs until `family`'s row is revealed, which is focus reaching the row: the row is the first of its two stops.
    fn tab_to_row(family: Family, cx: &mut VisualTestContext) {
        for _ in 0..40 {
            cx.simulate_keystrokes("tab");
            cx.run_until_parked();
            if cx.debug_bounds(selector("remove", family)).is_some() {
                return;
            }
        }
        panic!("Tab never reached the row of {family:?}");
    }

    fn press(key: &str, cx: &mut VisualTestContext) {
        crate::ui::test_press(key, cx);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn tab_reaches_the_row_then_its_remove_control_and_enter_opens_the_options(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Colorization, cx);
        add("/photos/a.jpg", Family::Sharpen, cx);

        tab_to_row(Family::Colorization, cx);
        press("enter", cx);
        assert!(panel(cx).is_some(), "Enter on the row did not open its options");
        assert_eq!(families("/photos/a.jpg", cx), [Family::Colorization, Family::Sharpen], "opening wrote the list");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(panel(cx).is_none(), "Escape did not close the options");
        press("enter", cx);
        assert!(panel(cx).is_some(), "Escape did not return focus to the row");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();

        // The second stop is the remove control, still revealed.
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds(selector("remove", Family::Colorization)).is_some(),
            "Tab left the row's control"
        );
        press("enter", cx);
        assert_eq!(families("/photos/a.jpg", cx), [Family::Sharpen], "Enter did not remove only its row");
        assert!(panel(cx).is_none(), "removing opened the options");

        tab_to_row(Family::Sharpen, cx);
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        press("space", cx);
        assert!(families("/photos/a.jpg", cx).is_empty(), "Space did not remove the row");
        assert!(cx.debug_bounds("enhancement-list").is_none());
    }

    #[gpui::test]
    fn a_click_opens_the_options_a_second_closes_them_and_the_open_row_stays_lit(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        let upscale = row(Family::Upscale, cx).unwrap();

        cx.simulate_click(upscale.center(), Modifiers::default());
        cx.run_until_parked();
        assert!(panel(cx).is_some(), "a click did not open the options");
        // Moving away leaves the row lit, as the open row is drawn as a hovered one. Its control hides again.
        cx.simulate_mouse_move(gpui_kit::point(gpui_kit::px(5.0), gpui_kit::px(5.0)), None, Modifiers::default());
        cx.run_until_parked();
        assert!(panel(cx).is_some());

        cx.simulate_click(upscale.center(), Modifiers::default());
        cx.run_until_parked();
        assert!(panel(cx).is_none(), "a second click did not close the options");
    }

    #[gpui::test]
    fn closing_a_panel_opened_by_a_click_returns_focus_to_its_row(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        let at = row(Family::Denoise, cx).unwrap().center();

        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        assert!(panel(cx).is_some(), "a click did not open the options");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(panel(cx).is_none(), "Escape did not close the options");

        // Focus is back on the row, so Enter opens it again.
        press("enter", cx);
        assert!(panel(cx).is_some(), "Escape did not return focus to the row a click opened it from");
    }

    #[gpui::test]
    fn removing_another_row_leaves_the_open_panel_open_beside_its_row(cx: &mut TestAppContext) {
        let cx = shell(cx);
        // Tall enough that the panel is not held inside the window's bottom edge.
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.0), gpui_kit::px(1200.0)));
        cx.run_until_parked();
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        let at = row(Family::Upscale, cx).unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();

        cx.update(|_, cx| {
            crate::enhancements::update(cx, |list| list.remove(Path::new("/photos/a.jpg"), Family::Denoise))
        });
        cx.run_until_parked();
        // Laid out at the row's new place on the frame after it moved.
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();

        let upscale = row(Family::Upscale, cx).unwrap();
        let panel = panel(cx).expect("removing another row closed the panel");
        let centre = upscale.top() + crate::enhancements::options::PANEL_ALIGN;
        assert!((panel.top() - centre).abs() <= gpui_kit::px(0.5), "{panel:?} beside {upscale:?}");
        let gap = crate::enhancements::options::PANEL_GAP;
        assert!(
            (panel.right() - (upscale.left() - gap)).abs() <= gpui_kit::px(0.5),
            "{panel:?} beside {upscale:?}"
        );
    }

    /// Whether `line` is drawn as an info line.
    fn drawn(line: &str, cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds(Box::leak(format!("enhancement-info:{line}").into_boxed_str())).is_some()
    }

    #[gpui::test]
    fn a_face_recoverys_line_counts_its_faces_once_known_and_follows_an_applied_choice(cx: &mut TestAppContext) {
        use crate::faces::FaceChoice;
        use crate::faces::choice::tests::face;

        let cx = shell(cx);
        add("/photos/a.jpg", Family::FaceRecovery, cx);
        assert!(drawn("Athens, HD", cx));

        let (first, second) = (face(10.0, 10.0, 50.0), face(100.0, 10.0, 50.0));
        let identity = test_record("/photos/a.jpg", 1600, 1200).identity.unwrap();
        cx.update(|_, cx| crate::faces::record(Path::new("/photos/a.jpg"), &identity, vec![first, second], cx));
        cx.run_until_parked();
        assert!(drawn("Athens, 2 Faces, HD", cx));

        let skipped = FaceChoice::default().after(&[first, second], &[first.bounding_box()].into()).unwrap();
        cx.update(|_, cx| crate::faces::update(cx, |faces| faces.set_choice(Path::new("/photos/a.jpg"), skipped)));
        cx.run_until_parked();
        assert!(drawn("Athens, 1/2 Faces, HD", cx));
        assert!(!drawn("Athens, 2 Faces, HD", cx), "the line did not follow the applied choice");
    }

    // ── A skipped enhancement (screen 06b) ──────────────────────────────────────────────────────────────────────────

    /// A shell with one image open and current, and the scripted backend its runs reach.
    fn scripted_shell(cx: &mut TestAppContext) -> (crate::images::backend::scripted::Scripted, &mut VisualTestContext) {
        let (scripted, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200)], cx);
        set_current(0, cx);
        (scripted, cx)
    }

    /// Lands the run in flight with `tiles` as its steps' reports.
    fn land(
        scripted: &crate::images::backend::scripted::Scripted,
        tiles: Vec<Option<opai::TileCount>>,
        cx: &mut VisualTestContext,
    ) {
        scripted.answer_last(crate::images::backend::scripted::enhanced_with_tiles("r1", (40, 30), tiles));
        cx.run_until_parked();
    }

    const ALL_KEPT: Option<opai::TileCount> = Some(opai::TileCount { run: 6, kept: 6 });

    fn entry(family: Family, cx: &mut VisualTestContext) -> crate::enhancements::Enhancement {
        cx.update(|_, cx| {
            *enhancements(cx)
                .read(cx)
                .get(Path::new("/photos/a.jpg"))
                .iter()
                .find(|e| e.family == family)
                .unwrap()
        })
    }

    fn hover(at: gpui_kit::Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
    }

    fn tooltip_text(text: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(Box::leak(format!("tooltip:{text}").into_boxed_str()))
    }

    #[gpui::test]
    fn only_a_skipped_row_is_drawn_in_the_warning_state(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme;

        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        let (denoise, upscale) = (entry(Family::Denoise, cx), entry(Family::Upscale, cx));
        assert!(
            cx.debug_bounds(selector("warning", Family::Denoise)).is_none(),
            "a row was marked before any result"
        );

        land(&scripted, vec![ALL_KEPT, None], cx);

        // The denoise reads "{model} skipped", with the icon at the row's right edge.
        let line = crate::enhancements::skipped::line(&denoise);
        assert_eq!(line, format!("{} skipped", denoise.model_name()));
        assert!(drawn(&line, cx), "the skipped line is not drawn");
        assert!(!drawn(&denoise.info(None), cx), "the skipped row still says what it is set to do");
        let row_bounds = row(Family::Denoise, cx).unwrap();
        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).expect("no warning icon");
        assert_eq!(icon.size.width, gpui_kit::px(16.0));
        assert!(
            (row_bounds.right() - icon.right() - gpui_kit::px(12.0)).abs() <= gpui_kit::px(0.5),
            "{icon:?} in {row_bounds:?}"
        );
        assert!((icon.center().y - row_bounds.center().y).abs() <= gpui_kit::px(1.0), "the icon is not centred");

        // Tinted yellow, at 7%.
        let warning = cx.update(|_, cx| cx.theme().warning);
        let trigger = cx.debug_bounds(selector("trigger", Family::Denoise)).unwrap();
        assert!(fills_at(trigger, cx).contains(&warning.opacity(0.07).into()), "the skipped row is not tinted");

        // The upscale is drawn as any other row.
        assert!(cx.debug_bounds(selector("warning", Family::Upscale)).is_none(), "an applied row was marked");
        assert!(drawn(&upscale.info(None), cx));
        let other = cx.debug_bounds(selector("trigger", Family::Upscale)).unwrap();
        assert!(!fills_at(other, cx).contains(&warning.opacity(0.07).into()), "an applied row is tinted");
    }

    #[gpui::test]
    fn a_partial_keep_draws_the_row_as_any_other(cx: &mut TestAppContext) {
        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        land(&scripted, vec![Some(opai::TileCount { run: 40, kept: 39 })], cx);

        assert!(cx.debug_bounds(selector("warning", Family::Denoise)).is_none());
        assert!(drawn(&entry(Family::Denoise, cx).info(None), cx));
    }

    #[gpui::test]
    fn the_icons_tooltip_says_the_other_enhancements_were_applied_without_it_and_sits_below_it(
        cx: &mut TestAppContext,
    ) {
        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        land(&scripted, vec![ALL_KEPT, None], cx);
        let denoise = entry(Family::Denoise, cx);

        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).unwrap();
        hover(icon.center(), cx);
        // The hover moved the icon left of the remove control: hover where it is now.
        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).unwrap();
        hover(icon.center(), cx);

        let message = crate::enhancements::skipped::message(&denoise);
        assert_eq!(
            message,
            format!(
                "{} can't process this image, so it was skipped. Another Denoise model may work.",
                denoise.model_name()
            )
        );
        assert!(tooltip_text(&message, cx).is_some(), "the tooltip does not read the message");

        // Below the icon, 264px wide, ending 14px past the icon's centre so its arrow points at it.
        let bubble = cx.debug_bounds("tooltip").unwrap();
        let arrow = cx.debug_bounds("tooltip-arrow").unwrap();
        assert!((bubble.size.width - gpui_kit::px(264.0)).abs() <= gpui_kit::px(0.5), "{bubble:?}");
        // The arrow's 10px box sits above the bubble, whose top is screen 06b's 8px under the icon.
        let bubble_top = bubble.top() + gpui_kit::px(10.0);
        assert!(
            (bubble_top - icon.bottom() - gpui_kit::px(8.0)).abs() <= gpui_kit::px(1.0),
            "{bubble:?} under {icon:?}"
        );
        assert!(
            (bubble.right() - (icon.center().x + gpui_kit::px(14.0))).abs() <= gpui_kit::px(0.5),
            "{bubble:?} {icon:?}"
        );
        assert!(
            (arrow.center().x - icon.center().x).abs() <= gpui_kit::px(0.5),
            "the arrow does not point at the icon"
        );
        assert!(arrow.bottom() <= bubble.top() + gpui_kit::px(10.5), "the arrow is not on the bubble's top edge");
    }

    #[gpui::test]
    fn the_tooltip_of_the_only_enhancement_says_the_same(cx: &mut TestAppContext) {
        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        land(&scripted, vec![ALL_KEPT], cx);
        let denoise = entry(Family::Denoise, cx);

        let row_bounds = row(Family::Denoise, cx).unwrap();
        hover(row_bounds.center(), cx);
        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).unwrap();
        hover(icon.center(), cx);

        let message = crate::enhancements::skipped::message(&denoise);
        assert!(!message.contains("other enhancements"), "{message}");
        assert!(tooltip_text(&message, cx).is_some(), "the tooltip does not read the message");
    }

    #[gpui::test]
    fn on_a_hovered_skipped_row_the_icon_moves_left_of_the_remove_control_which_still_removes(cx: &mut TestAppContext) {
        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        land(&scripted, vec![ALL_KEPT, None], cx);

        let denoise = row(Family::Denoise, cx).unwrap();
        hover(gpui_kit::point(denoise.left() + gpui_kit::px(24.0), denoise.center().y), cx);

        let remove = cx
            .debug_bounds(selector("remove", Family::Denoise))
            .expect("hovering did not reveal the control");
        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).expect("hovering hid the icon");
        // The control in its usual place, and the icon left of it.
        assert!((denoise.right() - remove.right() - gpui_kit::px(8.0)).abs() <= gpui_kit::px(0.5), "{remove:?}");
        assert!(icon.right() <= remove.left(), "{icon:?} is not left of {remove:?}");
        assert!(
            (remove.left() - icon.right() - gpui_kit::px(4.0)).abs() <= gpui_kit::px(0.5),
            "{icon:?} {remove:?}"
        );

        cx.simulate_click(remove.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(families("/photos/a.jpg", cx), [Family::Upscale], "the control did not remove its row");
        assert!(cx.debug_bounds("row-options").is_none(), "the press on the control opened the options");
    }

    #[gpui::test]
    fn a_press_on_the_warning_icon_does_not_open_the_options(cx: &mut TestAppContext) {
        let (scripted, cx) = scripted_shell(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        land(&scripted, vec![ALL_KEPT], cx);

        let row_bounds = row(Family::Denoise, cx).unwrap();
        hover(row_bounds.center(), cx);
        let icon = cx.debug_bounds(selector("warning", Family::Denoise)).unwrap();
        cx.simulate_click(icon.center(), Modifiers::default());
        cx.run_until_parked();

        assert!(cx.debug_bounds("row-options").is_none(), "the icon opened the options");
    }

    #[gpui::test]
    fn the_rows_info_line_is_drawn(cx: &mut TestAppContext) {
        let cx = shell(cx);
        add("/photos/a.jpg", Family::Colorization, cx);
        assert!(cx.debug_bounds(selector("info", Family::Colorization)).is_some());
    }

    // ── The Object Removal row ──────────────────────────────────────────────────────────────────────────────────────

    fn removal_frame(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = test_frame(cx);
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200)], cx);
        cx
    }

    #[gpui::test]
    fn after_apply_the_object_removal_row_is_first_and_reads_the_coverage(cx: &mut TestAppContext) {
        let cx = removal_frame(cx);
        add("/photos/a.jpg", Family::Denoise, cx);
        cx.update(|_, cx| crate::removal::store::set(Path::new("/photos/a.jpg"), mask_of(300), cx));
        cx.run_until_parked();

        let removal = cx.debug_bounds("removal-row").expect("the Object Removal row is not drawn");
        let denoise = row(Family::Denoise, cx).expect("the denoise row is drawn");
        assert!(removal.bottom() <= denoise.top(), "the Object Removal row is not first");
        assert!(cx.debug_bounds("removal-info:Dubai, 25% removed, HD").is_some(), "the coverage line is not 25%");
    }

    #[gpui::test]
    fn a_mask_set_under_abu_dhabi_sd_reads_abu_dhabi_on_its_row(cx: &mut TestAppContext) {
        // The `gui-settings` spec's "Choosing Abu Dhabi for Object Removal": the row names the model and quality the
        // image's removal runs at, both from the catalogue.
        let cx = removal_frame(cx);
        let abu_dhabi_sd = crate::settings::enhancements::model_options(Family::ObjectRemoval)[3].choice;
        cx.update(|_, cx| {
            crate::settings::update(cx, |settings| settings.models.set(Family::ObjectRemoval, Some(abu_dhabi_sd)))
        });
        cx.update(|_, cx| crate::removal::store::set(Path::new("/photos/a.jpg"), mask_of(300), cx));
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("removal-info:Abu Dhabi, 25% removed, SD").is_some(),
            "the row does not read Abu Dhabi at SD"
        );
    }

    /// A shell with two images open, `/photos/a.jpg` current, each carrying a mask over a quarter of it on Dubai HD.
    fn masked_pair(cx: &mut TestAppContext) -> (crate::images::backend::scripted::Scripted, &mut VisualTestContext) {
        let (scripted, cx) = test_frame(cx);
        // Tall enough that the panel is not held inside the window's bottom edge.
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(1280.0), gpui_kit::px(1200.0)));
        test_admit(vec![test_record("/photos/a.jpg", 1600, 1200), test_record("/photos/b.jpg", 1600, 1200)], cx);
        set_current(0, cx);
        for path in ["/photos/a.jpg", "/photos/b.jpg"] {
            apply_mask(path, cx);
        }
        (scripted, cx)
    }

    fn kept(path: &str, cx: &mut VisualTestContext) -> crate::removal::store::Kept {
        cx.update(|_, cx| crate::removal::store::get(Path::new(path), cx))
            .expect("the image carries a mask")
    }

    /// The Object Removal option at the catalogue's `index`: Dubai HD, Dubai SD, Abu Dhabi HD, Abu Dhabi SD.
    fn removal_model(index: usize) -> crate::settings::enhancements::ModelChoice {
        crate::settings::enhancements::model_options(Family::ObjectRemoval)[index].choice
    }

    fn option(index: usize, chosen: bool, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        let suffix = if chosen { "-chosen" } else { "" };
        cx.debug_bounds(Box::leak(format!("model-option-{index}{suffix}").into_boxed_str()))
    }

    #[gpui::test]
    fn operating_the_removal_row_opens_its_options_and_no_dialog(cx: &mut TestAppContext) {
        let (scripted, cx) = masked_pair(cx);
        let (runs, before) = (scripted.run_count(), kept("/photos/a.jpg", cx));

        click("removal-row-trigger", cx);

        assert!(panel(cx).is_some(), "operating the row did not open its options");
        assert!(cx.debug_bounds("model-tray").is_some() && cx.debug_bounds("mask-block").is_some());
        assert!(crate::app::test_removal_dialog(cx).is_none(), "operating the row opened the dialog");
        assert_eq!(scripted.run_count(), runs, "opening the options started a run");
        assert_eq!(kept("/photos/a.jpg", cx).removal, before.removal, "opening the options changed the removal");
    }

    /// A way of closing an open panel.
    type Close = fn(&mut VisualTestContext);

    #[gpui::test]
    fn escape_the_close_control_a_press_outside_and_the_row_close_the_removals_options(cx: &mut TestAppContext) {
        let (scripted, cx) = masked_pair(cx);
        let (runs, before) = (scripted.run_count(), kept("/photos/a.jpg", cx).removal);
        let remasked = std::rc::Rc::new(std::cell::Cell::new(0));
        let _held = cx.update(|_, cx| {
            let remasked = remasked.clone();
            cx.observe(&crate::removal::store::masks(cx), move |_, _| remasked.set(remasked.get() + 1))
        });

        let closes: [(&str, Close); 4] = [
            ("Escape", |cx| {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }),
            ("the close control", |cx| click("row-options-close", cx)),
            ("a press outside", |cx| {
                cx.simulate_click(gpui_kit::point(gpui_kit::px(100.0), gpui_kit::px(400.0)), Modifiers::default());
                cx.run_until_parked();
            }),
            ("a second press on the row", |cx| click("removal-row-trigger", cx)),
        ];
        for (how, close) in closes {
            click("removal-row-trigger", cx);
            assert!(panel(cx).is_some(), "the row did not open its options before {how}");
            close(cx);
            assert!(panel(cx).is_none(), "{how} did not close the options");
            assert!(crate::app::test_removal_dialog(cx).is_none(), "{how} opened the dialog");
        }

        // Escape gave focus back to the row, so the keyboard reopens it.
        click("removal-row-trigger", cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        press("enter", cx);
        assert!(panel(cx).is_some(), "Escape did not return focus to the Object Removal row");

        assert_eq!(scripted.run_count(), runs, "opening or closing the options started a run");
        assert_eq!(remasked.get(), 0, "opening or closing the options wrote the mask store");
        assert_eq!(kept("/photos/a.jpg", cx).removal, before);
    }

    #[gpui::test]
    fn edit_mask_closes_the_options_and_opens_the_dialog_on_the_mask(cx: &mut TestAppContext) {
        let (_, cx) = masked_pair(cx);
        click("removal-row-trigger", cx);

        click("edit-mask:Edit mask", cx);

        assert!(panel(cx).is_none(), "Edit mask left the options open");
        let dialog = crate::app::test_removal_dialog(cx).expect("Edit mask did not open the dialog");
        let opened = cx.update(|_, cx| dialog.read(cx).canvas().read(cx).mask().clone());
        assert_eq!(opened, mask_of(300), "the dialog did not open on the image's mask");
    }

    #[gpui::test]
    fn choosing_abu_dhabi_sd_switches_only_this_images_removal_and_keeps_the_options_open(cx: &mut TestAppContext) {
        let (scripted, cx) = masked_pair(cx);
        let default = cx.update(|_, cx| crate::settings::get(cx).models.get(Family::ObjectRemoval));
        let runs = scripted.run_count();
        click("removal-row-trigger", cx);

        let at = option(3, false, cx).expect("Abu Dhabi SD is not offered");
        // Clear of the marker, which only the first option of each model carries.
        cx.simulate_click(at.center(), Modifiers::default());
        cx.run_until_parked();

        let first = kept("/photos/a.jpg", cx);
        assert_eq!(first.model, removal_model(3));
        assert_eq!(first.removal.precision(), opai::Precision::Fp16, "the removal does not run at FP16");
        assert!(
            cx.debug_bounds("removal-info:Abu Dhabi, 25% removed, SD").is_some(),
            "the row's line did not follow"
        );
        assert_eq!(scripted.run_count(), runs + 1, "the switch did not start exactly one run");
        assert!(panel(cx).is_some(), "the switch closed the options");
        assert!(option(3, true, cx).is_some(), "Abu Dhabi SD is not drawn as chosen");
        assert_eq!(kept("/photos/b.jpg", cx).model, removal_model(0), "the second image's removal switched");
        let after = cx.update(|_, cx| crate::settings::get(cx).models.get(Family::ObjectRemoval));
        assert_eq!(after, default, "the switch changed Settings' default");
    }

    #[gpui::test]
    fn choosing_the_model_already_chosen_starts_no_run(cx: &mut TestAppContext) {
        let (scripted, cx) = masked_pair(cx);
        let (runs, before) = (scripted.run_count(), kept("/photos/a.jpg", cx).removal);
        click("removal-row-trigger", cx);

        let at = option(0, true, cx).expect("Dubai HD is not drawn as chosen");
        cx.simulate_click(gpui_kit::point(at.right() - gpui_kit::px(8.0), at.center().y), Modifiers::default());
        cx.run_until_parked();

        assert_eq!(scripted.run_count(), runs, "pressing the chosen option started a run");
        assert_eq!(kept("/photos/a.jpg", cx).removal, before);
    }

    #[gpui::test]
    fn edit_mask_and_apply_after_a_switch_keeps_the_switched_model(cx: &mut TestAppContext) {
        let (_, cx) = masked_pair(cx);
        click("removal-row-trigger", cx);
        let at = option(2, false, cx).expect("Abu Dhabi HD is not offered");
        cx.simulate_click(gpui_kit::point(at.right() - gpui_kit::px(8.0), at.center().y), Modifiers::default());
        cx.run_until_parked();

        click("edit-mask:Edit mask", cx);
        let dialog = crate::app::test_removal_dialog(cx).expect("Edit mask did not open the dialog");
        // A stroke across the photograph as drawn changes the mask.
        let plate = cx.update(|_, cx| dialog.read(cx).canvas().read(cx).layout().expect("laid out").plate());
        let (from, to) = (
            gpui_kit::point(plate.center().x - gpui_kit::px(120.0), plate.center().y),
            gpui_kit::point(plate.center().x + gpui_kit::px(120.0), plate.center().y),
        );
        cx.simulate_mouse_move(from, None, Modifiers::default());
        cx.simulate_mouse_down(from, gpui_kit::MouseButton::Left, Modifiers::default());
        for step in 1..=24 {
            let x = from.x + (to.x - from.x) * (step as f32 / 24.0);
            cx.simulate_mouse_move(gpui_kit::point(x, from.y), Some(gpui_kit::MouseButton::Left), Modifiers::default());
        }
        cx.simulate_mouse_up(to, gpui_kit::MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        click("removal-apply:enabled", cx);

        let after = kept("/photos/a.jpg", cx);
        assert!(crate::app::test_removal_dialog(cx).is_none(), "Apply did not close the dialog");
        assert_ne!(*after.mask, mask_of(300), "the stroke did not change the mask");
        assert_eq!(after.model, removal_model(2), "Apply did not keep the switched model");
        assert_eq!(after.removal.precision(), opai::Precision::Fp32);
    }

    #[gpui::test]
    fn the_menus_object_removal_still_opens_the_dialog_directly(cx: &mut TestAppContext) {
        let cx = removal_frame(cx);

        click("add-enhancement", cx);
        click("add-enhancement-item-0", cx);

        assert!(crate::app::test_removal_dialog(cx).is_some(), "the menu did not open the dialog");
        assert!(panel(cx).is_none(), "the menu opened an options panel");
    }

    #[gpui::test]
    fn the_rows_remove_control_discards_the_mask_and_wakes_the_run(cx: &mut TestAppContext) {
        let cx = removal_frame(cx);
        add("/photos/a.jpg", Family::Upscale, cx);
        let woken = std::rc::Rc::new(std::cell::Cell::new(0));
        let _run = cx.update(|_, cx| {
            let woken = woken.clone();
            cx.observe(&crate::enhancements::run::run(cx), move |_, _| woken.set(woken.get() + 1))
        });
        cx.update(|_, cx| crate::removal::store::set(Path::new("/photos/a.jpg"), mask_of(5), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("removal-info:Dubai, < 1% removed, HD").is_some());

        let at = cx.debug_bounds("removal-row").expect("the row is drawn").center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
        let remove = cx.debug_bounds("removal-remove").expect("hovering did not reveal the remove control").center();
        cx.simulate_click(remove, Modifiers::default());
        cx.run_until_parked();

        assert!(cx.debug_bounds("removal-row").is_none(), "the row is still drawn");
        assert!(!cx.update(|_, cx| crate::removal::store::contains(Path::new("/photos/a.jpg"), cx)));
        // What the run then wants is `run.rs`'s to test; here, only that the mask is something it follows.
        assert!(woken.get() > 0, "applying and discarding a mask did not wake the run");

        // The menu offers Object Removal again.
        let trigger = cx.debug_bounds("add-enhancement").unwrap().center();
        cx.simulate_click(trigger, Modifiers::default());
        cx.run_until_parked();
        let entry = cx.debug_bounds("add-enhancement-item-0").unwrap().center();
        cx.simulate_click(entry, Modifiers::default());
        cx.run_until_parked();
        assert!(crate::app::test_removal_dialog(cx).is_some(), "Object Removal was not available again");
    }
}
