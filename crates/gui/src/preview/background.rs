//! What the canvas draws behind everything on it, as a view of its own.

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use super::place;
use crate::settings::Background;
use crate::ui::Particles;
use crate::{settings, surface};

/// What the canvas draws behind everything on it: the saved background, never a draft.
///
/// Its own view, drawn by the shell under [`Preview`] rather than by it: the particle field asks for a frame every frame
/// while the window is active, which redraws the view drawing it and every view around it. Here that is this view and
/// the shell alone, while the canvas, the drawer, the navbar and the sidebar are cached views the shell reuses.
pub struct CanvasBackground {
    #[cfg(test)]
    pub(crate) renders: usize,
    _settings: Subscription,
}

impl CanvasBackground {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            #[cfg(test)]
            renders: 0,
            _settings: settings::observe(cx),
        }
    }
}

impl Render for CanvasBackground {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let mut root = div();
        root.style().refine(&place());
        root.child(background(settings::get(cx).background, cx))
    }
}

/// The particle field's parameters on the canvas, `gui_tauri`'s `lib/canvas.tsx`: 120 white particles at size 0.6
/// drifting at 0.2 pixels a frame.
const FIELD_QUANTITY: usize = 120;
const FIELD_SIZE: f32 = 0.6;
const FIELD_SPEED: f32 = 0.2;

/// What the canvas draws behind the image: the saved background, never a draft. Both are on `background`; the particle
/// field draws over it, the dots are drawn with it.
fn background(background: Background, cx: &App) -> AnyElement {
    match background {
        Background::Particles => div()
            .debug_selector(|| "preview-particles".into())
            .absolute()
            .inset_0()
            .bg(cx.theme().background)
            .child(
                Particles::new("preview-particles")
                    .quantity(FIELD_QUANTITY)
                    .color(white())
                    .size(FIELD_SIZE)
                    .speed(FIELD_SPEED),
            )
            .into_any_element(),
        Background::Dotted => div()
            .debug_selector(|| "preview-dotted".into())
            .absolute()
            .inset_0()
            .child(surface::dotted(surface::CANVAS_PITCH, cx))
            .into_any_element(),
    }
}
