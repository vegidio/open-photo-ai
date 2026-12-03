//! The Crop/Rotate cropper: a photograph you can turn and mirror, and a rectangle you can drag over it.
//!
//! - [`geometry`]: the model, GPUI-free: the turn, the mirrors, the rectangle, the locked ratio and every rule about
//!   where the rectangle may be, in the photograph's own pixels.
//! - [`turned`]: the turned preview: a bounded rendition mirrored and turned on the CPU, latest request wins.
//! - [`cropper`]: the `Cropper` entity and its raw-GPUI element, which maps the pane to the model and the model to
//!   paint calls.
//!
//! Raw GPUI, because neither of Kit's earlier layers reproduces it: `gpui_kit::component` has no cropper, stencil or
//! free-transform component, `gpui_kit::base::resizable` resizes sibling panels along one axis of a split and cannot
//! place a free rectangle over an image, and `img()` cannot turn what it draws.

pub mod cropper;
pub mod geometry;
pub mod turned;
