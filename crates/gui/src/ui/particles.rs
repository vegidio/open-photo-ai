//! A drifting field of particles, drawn behind whatever is placed over it: `gui_tauri`'s `components/ui/particles.tsx`,
//! MagicUI's `Particles` with the reference's three changes from upstream.
//!
//! 1. **No mouse attraction.** Upstream leans every particle towards the cursor; the reference removed it, and with it
//!    the translation it drove, which is zero at every frame once the pointer is gone.
//! 2. **Its own bounds, not the window's.** A change of the field's size respawns the whole field, as the reference's
//!    `ResizeObserver` does, so a field stretched to a new box never bunches up along the edge that moved.
//! 3. **It animates only while the window is active.** Stopping leaves the last frame painted, so the field is still
//!    drawn while the window is away; the particles live in the element's state, so nothing reshuffles when it
//!    resumes.
//!
//! Everything else is upstream's: the spawn, the per-particle `targetAlpha`, the fade as a particle nears the edge,
//! the respawn once it has left the box, and `speed` in pixels per *frame*.
//!
//! **Raw GPUI**: neither Kit's styled components nor its base primitives have a particle, canvas-animation or
//! decorative-surface primitive, so this is GPUI's `canvas` painting each particle as a circular `paint_quad`. It is
//! decorative: it takes no pointer events and has no accessibility node.

use gpui_kit::*;

/// How near the border a particle has to be before it starts fading out.
const EDGE: f32 = 20.0;

/// One particle. `target_alpha` is the opacity it fades towards and `alpha` where it is now, which the edge fade drives
/// down near the border; `dx`/`dy` are its own drift, fixed for its lifetime.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Circle {
    x: f32,
    y: f32,
    size: f32,
    alpha: f32,
    target_alpha: f32,
    dx: f32,
    dy: f32,
}

/// A small, fast PRNG: SplitMix64. The field is decoration, so it needs no more than an even spread, and no new
/// dependency for it.
#[derive(Debug, Clone)]
struct Random(u64);

impl Random {
    fn seeded() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos() as u64);
        Self(nanos ^ 0x9e37_79b9_7f4a_7c15)
    }

    /// A number in `[0, 1)`: `Math.random()`.
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// The field's model: its particles in a box of `width`×`height`, with no notion of drawing.
#[derive(Debug, Clone)]
struct Field {
    width: f32,
    height: f32,
    quantity: usize,
    size: f32,
    speed: f32,
    circles: Vec<Circle>,
    random: Random,
}

impl Field {
    fn new(quantity: usize, size: f32, speed: f32, random: Random) -> Self {
        Self { width: 0.0, height: 0.0, quantity, size, speed, circles: Vec::new(), random }
    }

    /// A particle somewhere in the box, at a drift and a target opacity of its own: upstream's `circleParams`.
    fn spawn(&mut self) -> Circle {
        let random = &mut self.random;
        Circle {
            x: (random.next() * self.width).floor(),
            y: (random.next() * self.height).floor(),
            size: (random.next() * 2.0).floor() + self.size,
            alpha: 0.0,
            target_alpha: ((random.next() * 0.6 + 0.1) * 10.0).round() / 10.0,
            dx: (random.next() - 0.5) * self.speed,
            dy: (random.next() - 0.5) * self.speed,
        }
    }

    /// Fits the field to a box of `width`×`height`, filling it with a fresh field when the box changed. Whether it did.
    fn fit(&mut self, width: f32, height: f32) -> bool {
        let (width, height) = (width.max(1.0), height.max(1.0));
        if self.width == width && self.height == height && self.circles.len() == self.quantity {
            return false;
        }
        self.width = width;
        self.height = height;
        self.circles = (0..self.quantity).map(|_| self.spawn()).collect();
        true
    }

    /// One frame: fade each particle for its distance to the edge, move it, and replace it once it has left the box.
    fn step(&mut self) {
        let (width, height) = (self.width, self.height);
        for index in 0..self.circles.len() {
            let circle = &mut self.circles[index];
            circle.alpha = circle.target_alpha * edge_fade(circle, width, height);
            circle.x += circle.dx;
            circle.y += circle.dy;

            if gone(circle, width, height) {
                self.circles[index] = self.spawn();
            }
        }
        #[cfg(test)]
        STEPPED.set(STEPPED.get() + 1);
    }
}

/// How visible a particle is for its distance to the nearest edge: 1 from [`EDGE`] in, falling to 0 at the edge.
fn edge_fade(circle: &Circle, width: f32, height: f32) -> f32 {
    let closest = circle.x.min(circle.y).min(width - circle.x).min(height - circle.y);
    (closest / EDGE).clamp(0.0, 1.0)
}

/// Whether a particle has left the box entirely, rather than merely faded out.
fn gone(circle: &Circle, width: f32, height: f32) -> bool {
    circle.x < -circle.size
        || circle.x > width + circle.size
        || circle.y < -circle.size
        || circle.y > height + circle.size
}

/// The field, filling its parent. `id` keeps its particles across frames.
#[derive(IntoElement)]
pub struct Particles {
    id: ElementId,
    quantity: usize,
    size: f32,
    color: Hsla,
    speed: f32,
}

impl Particles {
    /// Upstream's defaults: 100 white particles at size 0.4 drifting at 0.1.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), quantity: 100, size: 0.4, color: white(), speed: 0.1 }
    }

    pub fn quantity(mut self, quantity: usize) -> Self {
        self.quantity = quantity;
        self
    }

    /// The smallest radius; a particle is this or one more.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = color;
        self
    }

    /// The width of the range a particle's drift is drawn from, in pixels per frame.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }
}

impl RenderOnce for Particles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (quantity, size, speed, color) = (self.quantity, self.size, self.speed, self.color);
        let field = window
            .use_keyed_state(self.id.clone(), cx, move |_, _| Field::new(quantity, size, speed, Random::seeded()));

        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                field.update(cx, |field, _| {
                    // A new box is a new field, painted at once rather than left to the next frame, so a field that
                    // opens while the window is away is still drawn.
                    let refit = field.fit(f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let active = window.is_window_active();
                    if active || refit {
                        field.step();
                    }

                    for circle in &field.circles {
                        let radius = px(circle.size);
                        let origin = bounds.origin + point(px(circle.x) - radius, px(circle.y) - radius);
                        let square = Bounds::new(origin, gpui_kit::size(radius * 2.0, radius * 2.0));
                        window.paint_quad(fill(square, color.opacity(circle.alpha)).corner_radii(radius));
                    }

                    if active {
                        window.request_animation_frame();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

#[cfg(test)]
thread_local! {
    /// How many frames every field on this thread has stepped, which is what a test reads to see whether one is
    /// animating. Per thread, so tests running side by side do not count each other's.
    static STEPPED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many frames the fields on this thread have stepped so far.
#[cfg(test)]
pub fn test_frames() -> u64 {
    STEPPED.get()
}

#[cfg(test)]
mod tests {
    use gpui_kit as gpui;
    use gpui_kit::{ParentElement, Styled, TestAppContext, div, px};

    use super::{Circle, Field, Particles, Random, test_frames};

    fn circle(x: f32, y: f32, dx: f32, dy: f32) -> Circle {
        Circle { x, y, size: 1.0, alpha: 0.0, target_alpha: 0.5, dx, dy }
    }

    fn field(circles: Vec<Circle>) -> Field {
        let mut field = Field::new(circles.len(), 0.4, 0.1, Random(7));
        field.fit(100.0, 100.0);
        field.circles = circles;
        field
    }

    #[test]
    fn a_particle_fades_out_within_twenty_pixels_of_an_edge() {
        let mut field = field(vec![
            circle(50.0, 50.0, 0.0, 0.0),
            circle(10.0, 50.0, 0.0, 0.0),
            circle(50.0, 95.0, 0.0, 0.0),
            circle(0.0, 50.0, 0.0, 0.0),
        ]);
        field.step();

        let alphas: Vec<f32> = field.circles.iter().map(|circle| circle.alpha).collect();
        assert_eq!(alphas, [0.5, 0.25, 0.125, 0.0]);
    }

    #[test]
    fn a_particle_that_leaves_the_box_is_replaced_by_one_inside_it() {
        let mut field = field(vec![circle(100.5, 50.0, 1.0, 0.0), circle(50.0, 50.0, 1.0, 0.0)]);
        field.step();

        let [replaced, kept] = [field.circles[0], field.circles[1]];
        assert!((0.0..100.0).contains(&replaced.x) && (0.0..100.0).contains(&replaced.y), "{replaced:?}");
        assert_eq!(replaced.alpha, 0.0, "a new particle starts invisible");
        assert_eq!(kept.x, 51.0, "a particle still inside was replaced");
    }

    #[test]
    fn a_spawned_particle_matches_upstreams_ranges() {
        let mut field = Field::new(500, 0.4, 0.2, Random(42));
        field.fit(300.0, 200.0);

        for circle in &field.circles {
            assert!((0.0..300.0).contains(&circle.x) && (0.0..200.0).contains(&circle.y));
            assert!(circle.size == 0.4 || circle.size == 1.4, "size {}", circle.size);
            assert!((0.1..=0.7).contains(&circle.target_alpha), "target {}", circle.target_alpha);
            assert!(circle.dx.abs() <= 0.1 && circle.dy.abs() <= 0.1);
        }
    }

    #[test]
    fn a_change_of_bounds_respawns_the_field_and_the_same_bounds_do_not() {
        let mut field = Field::new(20, 0.4, 0.1, Random(1));
        assert!(field.fit(100.0, 100.0));
        let before = field.circles.clone();

        assert!(!field.fit(100.0, 100.0));
        assert_eq!(field.circles, before);

        assert!(field.fit(50.0, 100.0));
        assert_eq!(field.circles.len(), 20);
        assert!(field.circles.iter().all(|circle| circle.x < 50.0));
    }

    #[gpui::test]
    fn no_frame_is_requested_while_the_window_is_inactive(cx: &mut TestAppContext) {
        let (_, cx) = crate::ui::test_harness(cx, |_: crate::ui::Reported<()>| {
            div().relative().w(px(200.0)).h(px(100.0)).child(Particles::new("field").quantity(10))
        });

        // Active: the frame drawn asks for the next, and delivering it steps the field again.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(cx.update(|window, _| window.is_window_active()), "the window did not become active");
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let before = test_frames();
        let requested = cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(requested > 0, "an active window did not ask for the next frame");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(test_frames() > before, "an active window does not animate the field");

        // Inactive: a frame drawn steps nothing and asks for nothing, leaving the last one painted.
        cx.deactivate_window();
        cx.update(|window, cx| {
            assert!(!window.is_window_active());
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let inactive = test_frames();
        assert_eq!(
            cx.update(|window, cx| window.simulate_next_frame(cx)),
            0,
            "an inactive window asked for a frame"
        );
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(test_frames(), inactive, "an inactive window stepped the field");
    }
}
