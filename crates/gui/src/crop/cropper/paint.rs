//! Painting one frame: the photograph, the dimmed stencil around the rectangle, its outline, thirds grid and handles.

use super::*;

/// The rectangle's outline: white at 30%.
pub(super) fn line_colour() -> Hsla {
    white().opacity(0.3)
}

/// The outline of the edge under the pointer: white.
pub(super) fn hover_line_colour() -> Hsla {
    white()
}

/// The thirds grid: white at 40% per cell border. Each line is two cells' borders laid over each other, so on screen
/// it composites to `1 - 0.6²` = 0.64 (gui-crop-3 task 5.1).
pub(super) fn grid_colour() -> Hsla {
    white().opacity(1.0 - 0.6 * 0.6)
}

/// The handles' fill: white.
pub(super) fn handle_colour() -> Hsla {
    white()
}

/// The photograph to paint: a settled turn filling the extent, or a frame placed by the pose.
pub(super) enum Picture {
    /// Painted into the extent's screen rectangle, whatever its own pixel size.
    Fitted(Arc<RenderImage>),
    /// Centred on the pose's centre, `per_pixel` window pixels for each of its own.
    Posed { image: Arc<RenderImage>, per_pixel: f64 },
}

/// What one frame paints, captured when it is rendered.
pub(super) struct Frame {
    pub(super) entity: WeakEntity<Cropper>,
    pub(super) measured: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) extent: (f64, f64),
    pub(super) zoom: Zoom,
    pub(super) rect: Rect,
    /// The pose to draw, once the pane has been measured; `None` draws the model as it stands.
    pub(super) pose: Option<Pose>,
    pub(super) picture: Option<Picture>,
    pub(super) lit: Option<Grip>,
    /// The cursor a drag holds, whatever the pointer is over now.
    pub(super) held: Option<CursorStyle>,
}

/// Where `picture` is painted, in window pixels. Both kinds follow the pose once there is one, so the photograph moves
/// with the rectangle even when no in-between frame is up: a reset that only returns the magnification, or a ratio
/// whose clamp moves the view, slides the settled picture rather than snapping it. A settled picture fills the extent
/// at the pose's scale, centred on the pose's centre; at rest that is the layout's own placement of the extent.
pub(super) fn picture_bounds(
    picture: &Picture,
    pose: Option<Pose>,
    extent: (f64, f64),
    layout: &Layout,
) -> Option<Bounds<Pixels>> {
    let centred = |pose: Pose, width: f64, height: f64| {
        Bounds::new(
            point(px((pose.centre.0 - width / 2.0) as f32), px((pose.centre.1 - height / 2.0) as f32)),
            gpui_kit::size(px(width as f32), px(height as f32)),
        )
    };
    match (picture, pose) {
        (Picture::Fitted(_), None) => Some(layout.extent_on_screen()),
        (Picture::Fitted(_), Some(pose)) => Some(centred(pose, extent.0 * pose.scale, extent.1 * pose.scale)),
        (Picture::Posed { image, per_pixel }, Some(pose)) => {
            let size = image.size(0);
            Some(centred(pose, f64::from(size.width.0) * per_pixel, f64::from(size.height.0) * per_pixel))
        }
        (Picture::Posed { .. }, None) => None,
    }
}

/// Paints one frame; see the module's layout table for the two clips.
pub(super) fn paint(frame: &Frame, pane: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
    if frame.measured.replace(Some(pane)) != Some(pane) {
        // The first frame, or a resize: the zoom is held again against the new boundary.
        let entity = frame.entity.clone();
        cx.defer(move |cx| {
            let _ = entity.update(cx, |this, cx| {
                let zoom = this.clamped(this.zoom);
                if zoom != this.zoom {
                    this.zoom = zoom;
                }
                cx.notify();
            });
        });
    }
    let layout = Layout::new(pane, frame.extent, frame.zoom);

    // Clipped to the boundary, not the pane.
    if let Some(picture) = &frame.picture
        && let Some(placed) = picture_bounds(picture, frame.pose, frame.extent, &layout)
    {
        let image = match picture {
            Picture::Fitted(image) | Picture::Posed { image, .. } => image.clone(),
        };
        let _ = window.paint_image(layout.boundary, placed, Default::default(), image, 0, false);
    }
    let stencil = frame.pose.map_or_else(|| layout.to_screen_rect(frame.rect), |pose| pose.rect);
    paint_stencil(stencil, frame.lit, window);

    let cursor = frame
        .held
        .unwrap_or_else(|| cursor_for(hit_test(&layout, frame.rect, window.mouse_position()), false));
    window.set_cursor_style(cursor, hitbox);

    // Window-wide, so a drag carried past the pane keeps going and its release ends it wherever it is.
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            let _ = entity.update(cx, |this, cx| this.moved(event.position, cx));
        }
    });
    let entity = frame.entity.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
            let _ = entity.update(cx, |this, cx| this.release(event.position, cx));
        }
    });
}

/// The outline, the thirds grid and the handles, under the pane's mask (the element's own). Nothing outside the
/// rectangle is painted: the surround is not dimmed.
pub(super) fn paint_stencil(on_screen: Bounds<Pixels>, lit: Option<Grip>, window: &mut Window) {
    let (left, top) = (on_screen.left(), on_screen.top());
    let (width, height) = (on_screen.size.width, on_screen.size.height);
    let one = px(1.0);
    let vertical = |x: Pixels| Bounds::new(point(x, top), size(one, height));
    let horizontal = |y: Pixels| Bounds::new(point(left, y), size(width, one));

    // The thirds grid first, so the outline sits over its ends. Each line is centred on its third rather than
    // starting at it.
    let half = px(0.5);
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        window.paint_quad(fill(vertical(left + width * third - half), grid_colour()));
        window.paint_quad(fill(horizontal(top + height * third - half), grid_colour()));
    }

    let colour = |on: bool| if on { hover_line_colour() } else { line_colour() };
    let lit = lit.unwrap_or(Grip::BODY);
    window.paint_quad(fill(horizontal(top), colour(lit.vertical == -1)));
    window.paint_quad(fill(horizontal(on_screen.bottom() - one), colour(lit.vertical == 1)));
    window.paint_quad(fill(vertical(left), colour(lit.horizontal == -1)));
    window.paint_quad(fill(vertical(on_screen.right() - one), colour(lit.horizontal == 1)));

    for square in handle_squares(on_screen) {
        window.paint_quad(fill(square, handle_colour()));
    }
}

/// The eight drawn handles on a rectangle's screen bounds: squares centred on its corners and its edges' midpoints.
pub(super) fn handle_squares(on_screen: Bounds<Pixels>) -> impl Iterator<Item = Bounds<Pixels>> {
    let half = px(HANDLE / 2.0);
    Grip::HANDLES.into_iter().map(move |grip| {
        let centre = handle_centre(on_screen, grip);
        Bounds::new(point(centre.x - half, centre.y - half), size(px(HANDLE), px(HANDLE)))
    })
}
