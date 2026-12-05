//! What the pointer is over: a handle, an edge, the body, or nothing, and the cursor each one shows.

use super::*;

/// What the pointer is over, or holding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A handle, an edge or the body of the rectangle.
    Grip(Grip),
    /// The photograph outside the rectangle: a drag there pans a magnified view.
    Photograph,
}

/// The cursor for a grip, `dragging` or only hovered.
///
/// GPUI has no `move` cursor, so the body takes the closest it has.
pub fn cursor_for(target: Option<Target>, dragging: bool) -> CursorStyle {
    let Some(Target::Grip(grip)) = target else { return CursorStyle::Arrow };
    match (grip.horizontal, grip.vertical) {
        (0, 0) if dragging => CursorStyle::ClosedHand,
        (0, 0) => CursorStyle::OpenHand,
        (-1, -1) | (1, 1) => CursorStyle::ResizeUpLeftDownRight,
        (1, -1) | (-1, 1) => CursorStyle::ResizeUpRightDownLeft,
        (0, _) => CursorStyle::ResizeUpDown,
        _ => CursorStyle::ResizeLeftRight,
    }
}

/// Where a handle of `grip` sits on `rect`'s screen bounds.
pub(super) fn handle_centre(rect: Bounds<Pixels>, grip: Grip) -> Point<Pixels> {
    let along = |start: Pixels, length: Pixels, direction: i8| start + length * ((f32::from(direction) + 1.0) / 2.0);
    point(
        along(rect.origin.x, rect.size.width, grip.horizontal),
        along(rect.origin.y, rect.size.height, grip.vertical),
    )
}

/// What is under `at`: a handle (corners first), then an edge band, then the body, then the photograph.
pub(super) fn hit_test(layout: &Layout, rect: Rect, at: Point<Pixels>) -> Option<Target> {
    let on_screen = layout.to_screen_rect(rect);
    let half_hit = px(HANDLE_HIT / 2.0);
    for grip in Grip::HANDLES {
        let centre = handle_centre(on_screen, grip);
        if (at.x - centre.x).abs() <= half_hit && (at.y - centre.y).abs() <= half_hit {
            return Some(Target::Grip(grip));
        }
    }

    let band = px(EDGE_BAND);
    let (left, right) = (on_screen.left(), on_screen.right());
    let (top, bottom) = (on_screen.top(), on_screen.bottom());
    let within_x = at.x >= left - band && at.x <= right + band;
    let within_y = at.y >= top - band && at.y <= bottom + band;
    let edge = if within_y && (at.x - left).abs() <= band {
        Some(Grip::WEST)
    } else if within_y && (at.x - right).abs() <= band {
        Some(Grip::EAST)
    } else if within_x && (at.y - top).abs() <= band {
        Some(Grip::NORTH)
    } else if within_x && (at.y - bottom).abs() <= band {
        Some(Grip::SOUTH)
    } else {
        None
    };
    if let Some(edge) = edge {
        return Some(Target::Grip(edge));
    }
    if on_screen.contains(&at) {
        return Some(Target::Grip(Grip::BODY));
    }
    let drawn = layout.extent_on_screen().intersect(&layout.boundary);
    drawn.contains(&at).then_some(Target::Photograph)
}
