//! The Crop/Rotate dialog and its cropper: a photograph you can turn and mirror, and a rectangle you can drag over it.
//!
//! - [`geometry`]: the model, GPUI-free: the turn, the mirrors, the rectangle, the locked ratio and every rule about
//!   where the rectangle may be, in the photograph's own pixels.
//! - [`turned`]: the turned preview: a bounded rendition mirrored and turned on the CPU, latest request wins, and the
//!   in-between frames of an animated action.
//! - [`pose`]: the drawing of the model in window pixels, which the cropper animates while the model jumps.
//! - [`cropper`]: the `Cropper` entity and its raw-GPUI element, which maps the pane to the model and the model to
//!   paint calls.
//! - [`ratios`]: the aspect-ratio grid's ten options, as data.
//! - [`dialog`]: the dialog the shell draws over the frame, which mounts the cropper and writes the framing.
//! - this module: [`open`], how anything asks the shell to open the dialog.
//!
//! The cropper is raw GPUI, because neither of Kit's earlier layers reproduces it: `gpui_kit::component` has no
//! cropper, stencil or free-transform component, `gpui_kit::base::resizable` resizes sibling panels along one axis of a
//! split and cannot place a free rectangle over an image, and `img()` cannot turn what it draws.

pub mod cropper;
pub mod dialog;
pub mod geometry;
pub mod pose;
pub mod ratios;
pub mod turned;

use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global};

/// Asks the shell to open the Crop/Rotate dialog over the image at `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCrop(pub PathBuf);

/// What [`open`] emits [`OpenCrop`] from, for the shell to subscribe to.
pub struct Requests;

impl EventEmitter<OpenCrop> for Requests {}

/// The window's [`Requests`], as a global handle.
struct OpenRequests(Entity<Requests>);

impl Global for OpenRequests {}

/// Creates the window's [`Requests`].
pub fn init(cx: &mut App) {
    let requests = cx.new(|_| Requests);
    cx.set_global(OpenRequests(requests));
}

/// The window's [`Requests`]. Panics if [`init`] has not run.
pub fn requests(cx: &App) -> Entity<Requests> {
    cx.global::<OpenRequests>().0.clone()
}

/// Asks the shell to open the Crop/Rotate dialog over the image at `path`.
pub fn open(path: &Path, cx: &mut App) {
    requests(cx).update(cx, |_, cx| cx.emit(OpenCrop(path.to_path_buf())));
}
