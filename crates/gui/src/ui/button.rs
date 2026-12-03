//! `gui_tauri`'s `components/ui/button.tsx`: shadcn's button, on Kit's.
//!
//! Kit's [`KitButton`] keeps the click, focus and disabled-input handling. What it draws is replaced through its custom
//! variant and instance refinements, which Kit replays over its own state styles, so its disabled colours (a muted
//! foreground over a 15% tint) never show. The disabled state is the reference's instead: the whole control at 50%
//! opacity, 35% where a caller asks for it.
//!
//! Task 2.1 of `gui-shell-2-empty` settled this: refinements match the reference, so the button is not drawn in raw
//! GPUI.

use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button as KitButton, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::RADIUS_MD;

/// The reference's opacity for a disabled control: `disabled:opacity-50`.
pub const DISABLED_OPACITY: f32 = 0.5;

/// The reference's `variant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// `bg-primary text-primary-foreground hover:bg-primary/90`.
    #[default]
    Default,
    /// Transparent, `hover:bg-accent/50`.
    Ghost,
    /// `border border-input bg-input/30 shadow-xs hover:bg-input/50`.
    Outline,
    /// `bg-secondary hover:bg-secondary/80`.
    Secondary,
    /// The delete confirmation's action: [`DESTRUCTIVE_FILL`] with white text, `/90` under the pointer as the default
    /// variant's.
    Destructive,
}

/// The destructive action's fill, `#dc2626` (Tailwind's `red-600`): the design's, for 17f's Delete model. The theme's
/// `danger` is `#f87171`, the lighter red drawn as text and tints, so it does not match.
pub const DESTRUCTIVE_FILL: u32 = 0xdc2626;

/// The reference's `size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    /// `h-9 px-4 gap-2`, `px-3` with an icon.
    #[default]
    Default,
    /// `h-8 px-3 gap-1.5`, `px-2.5` with an icon.
    Sm,
    /// `size-8`, an icon alone.
    IconSm,
}

/// What a click handler is handed, as Kit's button hands it.
type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// An app-styled button. Height, width, radius, borders and font weight set on it through [`Styled`] are laid over the
/// variant's and size's, as a `className` is in the reference.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    variant: ButtonVariant,
    size: ButtonSize,
    icon: Option<Icon>,
    label: Option<SharedString>,
    label_size: Option<Pixels>,
    accessibility_label: Option<SharedString>,
    disabled: bool,
    disabled_opacity: f32,
    hover_bg: Option<Hsla>,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
    style: StyleRefinement,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            icon: None,
            label: None,
            label_size: None,
            accessibility_label: None,
            disabled: false,
            disabled_opacity: DISABLED_OPACITY,
            hover_bg: None,
            focus: None,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// The icon before the label, sized and coloured by the caller. Uncoloured, it takes the button's text colour.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The label's size, where a `className` sets one other than the size's `text-sm`: face recovery's
    /// `text-[13px]`. Set here rather than through [`Styled`], since Kit's button sizes the text inside it itself.
    pub fn label_size(mut self, size: Pixels) -> Self {
        self.label_size = Some(size);
        self
    }

    /// The name announced for an icon-only button, the reference's `aria-label`.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The opacity of the whole control while disabled, when it is not [`DISABLED_OPACITY`]: the Export button's
    /// `disabled:opacity-35`.
    pub fn disabled_opacity(mut self, opacity: f32) -> Self {
        self.disabled_opacity = opacity;
        self
    }

    /// The fill under the pointer, where a `className` replaces the variant's: Show logs' `hover:bg-accent`.
    pub fn hover_bg(mut self, color: Hsla) -> Self {
        self.hover_bg = Some(color);
        self
    }

    /// A caller-owned focus handle in place of the one Kit's button keeps, so the caller can tell when it holds focus:
    /// the remove control a list row reveals while it is focused.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a variant paints: its fill at rest, its fill under the pointer, its text and its border.
struct Paint {
    bg: Hsla,
    hover: Hsla,
    fg: Hsla,
    border: Option<Hsla>,
}

impl ButtonVariant {
    fn paint(self, cx: &App) -> Paint {
        let theme = cx.theme();
        let transparent = theme.transparent;
        match self {
            Self::Default => Paint {
                bg: theme.primary,
                hover: theme.primary.opacity(0.9),
                fg: theme.primary_foreground,
                border: None,
            },
            Self::Ghost => {
                Paint { bg: transparent, hover: theme.accent.opacity(0.5), fg: theme.foreground, border: None }
            }
            Self::Outline => Paint {
                bg: theme.input.opacity(0.3),
                hover: theme.input.opacity(0.5),
                fg: theme.foreground,
                border: Some(theme.input),
            },
            Self::Secondary => Paint {
                bg: theme.secondary,
                hover: theme.secondary.opacity(0.8),
                fg: theme.secondary_foreground,
                border: None,
            },
            Self::Destructive => {
                let fill: Hsla = rgb(DESTRUCTIVE_FILL).into();
                Paint { bg: fill, hover: fill.opacity(0.9), fg: white(), border: None }
            }
        }
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut paint = self.variant.paint(cx);
        if let Some(hover) = self.hover_bg {
            paint.hover = hover;
        }
        let has_icon = self.icon.is_some();
        let border = paint.border.unwrap_or(cx.theme().transparent);

        // Kit paints the border in the custom colour and fills with it at 20% at rest, which the `bg` below replaces.
        // Pressing keeps the hover colour, as shadcn's button has no pressed state of its own.
        let custom = ButtonCustomVariant::new(cx)
            .color(border)
            .foreground(paint.fg)
            .hover(paint.hover)
            .active(paint.hover);

        let gap = match self.size {
            ButtonSize::Sm => px(6.0),
            _ => px(8.0),
        };

        let mut button = KitButton::new(self.id)
            .custom(custom)
            .disabled(self.disabled)
            .rounded(RADIUS_MD)
            .bg(paint.bg)
            .text_color(paint.fg)
            .border_color(border)
            .when(paint.border.is_some(), |this| this.border_1().shadow_xs())
            // `text-sm font-medium`, at Tailwind's 20px line height.
            .text_size(px(14.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .map(|this| match self.size {
                ButtonSize::Default => this.h_9().px(if has_icon { px(12.0) } else { px(16.0) }),
                ButtonSize::Sm => this.h_8().px(if has_icon { px(10.0) } else { px(12.0) }),
                ButtonSize::IconSm => this.size_8().px_0(),
            })
            .when(self.disabled, |this| this.opacity(self.disabled_opacity))
            .when_some(self.accessibility_label, |this, label| this.accessibility_label(label))
            .when_some(self.focus, |this, focus| this.track_focus(&focus))
            .when_some(self.on_click, |this, handler| this.on_click(handler))
            // One child, so the gap is the reference's rather than Kit's per-size one.
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(gap)
                    .when_some(self.label_size, |this, size| this.text_size(size))
                    .when_some(self.icon, |this, icon| this.child(icon))
                    .children(self.label),
            );

        button.style().refine(&self.style);
        button
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Context, IntoElement, Modifiers, ParentElement, Render, TestAppContext, Window, div, point, px};

    use super::{Button, ButtonSize, ButtonVariant};

    struct Harness {
        disabled: bool,
        variant: ButtonVariant,
        clicks: Rc<Cell<usize>>,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            div().child(
                Button::new("button")
                    .variant(self.variant)
                    .size(ButtonSize::IconSm)
                    .disabled(self.disabled)
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
            )
        }
    }

    /// Clicks the middle of a 32px icon button and returns how many clicks its handler saw.
    fn click(disabled: bool, cx: &mut TestAppContext) -> usize {
        click_variant(ButtonVariant::Ghost, disabled, cx)
    }

    /// [`click`] on a button of `variant`.
    fn click_variant(variant: ButtonVariant, disabled: bool, cx: &mut TestAppContext) -> usize {
        cx.update(crate::ui::test_init);
        let clicks = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let clicks = clicks.clone();
            move |_, _| Harness { disabled, variant, clicks }
        });
        cx.run_until_parked();
        cx.simulate_click(point(px(16.0), px(16.0)), Modifiers::default());
        clicks.get()
    }

    #[gpui::test]
    fn clicking_an_enabled_button_calls_its_handler(cx: &mut TestAppContext) {
        assert_eq!(click(false, cx), 1);
    }

    #[gpui::test]
    fn a_disabled_button_ignores_a_click(cx: &mut TestAppContext) {
        assert_eq!(click(true, cx), 0);
    }

    #[gpui::test]
    fn a_destructive_button_draws_and_clicks_like_a_primary_one(cx: &mut TestAppContext) {
        assert_eq!(click_variant(ButtonVariant::Destructive, false, cx), 1);
    }

    #[gpui::test]
    fn a_disabled_destructive_button_ignores_a_click(cx: &mut TestAppContext) {
        assert_eq!(click_variant(ButtonVariant::Destructive, true, cx), 0);
    }
}
