//! Where the cropper is laid out and how the model maps onto it: the zoom, the layout, and the clamp that keeps the
//! rectangle in view.

use super::*;

/// How closely the cropper is looking: a magnification and the point of the extent drawn at the boundary's middle.
/// A view over the model, never part of it: [`Model::crop`] never reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// 1 is the extent fitted inside the boundary.
    pub scale: f64,
    /// In the extent's pixels.
    pub centre: (f64, f64),
}

/// Where the element is laid out and how the model maps onto it.
///
/// `screen = boundary centre + (model − zoom centre) × fit × zoom`. The rendition's size never appears: the turned image
/// is painted into the extent's screen rectangle whatever its own pixel size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub pane: Bounds<Pixels>,
    pub boundary: Bounds<Pixels>,
    pub(super) extent: (f64, f64),
    /// Screen pixels per model pixel at scale 1.
    pub(super) fit: f64,
    pub(super) zoom: Zoom,
}

impl Layout {
    pub(super) fn new(pane: Bounds<Pixels>, extent: (f64, f64), zoom: Zoom) -> Self {
        let ring = px(HANDLE_RING);
        let boundary = Bounds::new(
            point(pane.origin.x + ring, pane.origin.y + ring),
            size((pane.size.width - ring * 2.0).max(px(0.0)), (pane.size.height - ring * 2.0).max(px(0.0))),
        );
        let (width, height) = (f64::from(f32::from(boundary.size.width)), f64::from(f32::from(boundary.size.height)));
        let fit = if extent.0 <= 0.0 || extent.1 <= 0.0 { 0.0 } else { (width / extent.0).min(height / extent.1) };
        Self { pane, boundary, extent, fit, zoom }
    }

    /// Screen pixels per model pixel.
    pub fn scale(&self) -> f64 {
        self.fit * self.zoom.scale
    }

    pub(super) fn boundary_centre(&self) -> (f64, f64) {
        let centre = self.boundary.center();
        (f64::from(f32::from(centre.x)), f64::from(f32::from(centre.y)))
    }

    /// The window point a model point is drawn at.
    pub fn to_screen(self, model: (f64, f64)) -> Point<Pixels> {
        let (cx, cy) = self.boundary_centre();
        let scale = self.scale();
        point(
            px((cx + (model.0 - self.zoom.centre.0) * scale) as f32),
            px((cy + (model.1 - self.zoom.centre.1) * scale) as f32),
        )
    }

    /// The model point drawn at a window point.
    pub fn to_model(self, screen: Point<Pixels>) -> (f64, f64) {
        let (cx, cy) = self.boundary_centre();
        let scale = self.scale();
        if scale <= 0.0 {
            return self.zoom.centre;
        }
        (
            self.zoom.centre.0 + (f64::from(f32::from(screen.x)) - cx) / scale,
            self.zoom.centre.1 + (f64::from(f32::from(screen.y)) - cy) / scale,
        )
    }

    /// A model rectangle's screen bounds.
    pub fn to_screen_rect(self, rect: Rect) -> Bounds<Pixels> {
        let origin = self.to_screen((rect.x, rect.y));
        let scale = self.scale();
        Bounds::new(origin, size(px((rect.width * scale) as f32), px((rect.height * scale) as f32)))
    }

    /// Where the turned photograph is drawn.
    pub fn extent_on_screen(&self) -> Bounds<Pixels> {
        self.to_screen_rect(Rect::new(0.0, 0.0, self.extent.0, self.extent.1))
    }

    /// The part of the extent the boundary shows, in model pixels.
    pub fn visible(&self) -> Rect {
        let start = self.to_model(self.boundary.origin);
        let end = self.to_model(self.boundary.bottom_right());
        let (x, y) = (start.0.max(0.0), start.1.max(0.0));
        let (right, bottom) = (end.0.min(self.extent.0).max(x), end.1.min(self.extent.1).max(y));
        Rect::new(x, y, right - x, bottom - y)
    }
}

/// The zoom a request asks for, held so the view stays usable and the rectangle stays reachable.
///
/// - The scale goes no lower than fitted, and no higher than the scale at which the visible area is the rectangle's
///   size on one axis, so the visible area is never smaller than the rectangle.
/// - On an axis where the magnified extent overflows the boundary, the extent keeps covering the boundary, and the
///   rectangle stays inside the visible area, since a drag is confined there. Elsewhere the extent is centred.
pub(super) fn clamp_zoom(zoom: Zoom, extent: (f64, f64), boundary: Size<Pixels>, fit: f64, rect: Rect) -> Zoom {
    let boundary = (f64::from(f32::from(boundary.width)), f64::from(f32::from(boundary.height)));
    if fit <= 0.0 || !zoom.scale.is_finite() {
        return Zoom { scale: 1.0, centre: (extent.0 / 2.0, extent.1 / 2.0) };
    }
    let ceiling = (boundary.0 / (fit * rect.width)).min(boundary.1 / (fit * rect.height)).max(1.0);
    let scale = zoom.scale.clamp(1.0, ceiling);
    let axis = |centre: f64, extent: f64, boundary: f64, low: f64, high: f64| {
        let half = boundary / (2.0 * fit * scale);
        if extent <= 2.0 * half + 1e-9 {
            return extent / 2.0;
        }
        let lowest = half.max(high - half);
        let highest = (extent - half).min(low + half);
        centre.min(highest).max(lowest)
    };
    Zoom {
        scale,
        centre: (
            axis(zoom.centre.0, extent.0, boundary.0, rect.x, rect.right()),
            axis(zoom.centre.1, extent.1, boundary.1, rect.y, rect.bottom()),
        ),
    }
}
