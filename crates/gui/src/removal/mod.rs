//! Object Removal: the dialog a user paints a mask in, and the mask each open image keeps.
//!
//! - [`brush`]: a stroke rasterised into a mask's coverage, GPUI-free.
//! - [`history`]: undo and redo for one opening of the dialog, as tile patches under a byte budget.
//! - [`store`]: the [`Masks`](store::Masks) entity, one mask per open image, beside the framings.
//! - [`prefs`]: the remembered mode, tool, brush size, colour and opacity.
//! - [`canvas`]: the raw-GPUI element the photograph, the mask and the brush ring are drawn and painted in.
//! - [`dialog`]: the dialog the shell draws over the frame (screen 20b). It is opened from the add-enhancement
//!   menu and from the Edit mask control of the Object Removal row's options (screen 20a).
//! - this module: the vocabulary they share, and [`open`], how anything asks the shell to open the dialog.
//!
//! An applied mask is an output: the run, the export and face detection read the image's removal from [`store`]. It
//! never wakes Autopilot.

pub mod auto;
pub mod brush;
pub mod canvas;
pub mod chip;
pub mod dialog;
pub mod history;
pub mod outline;
pub mod prefs;
pub mod store;

use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Entity, EventEmitter, Global};
use serde::{Deserialize, Serialize};

/// Whether the brush adds to the mask or takes from it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Paint,
    Erase,
}

/// What a press over the photograph does: paint with the brush, or (once automatic selection is delivered) pick a
/// whole object.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Brush,
    Auto,
}

/// A rectangle of a mask's pixels, `[left, right) × [top, bottom)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Region {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl Region {
    /// The smallest region holding both.
    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// Whether the pixel `(x, y)` is inside.
    #[cfg(test)]
    pub fn contains(self, x: u32, y: u32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    /// How many pixels it holds.
    pub fn area(self) -> usize {
        (self.right.saturating_sub(self.left) as usize) * (self.bottom.saturating_sub(self.top) as usize)
    }
}

/// Asks the shell to open the Object Removal dialog over the image at `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRemoval(pub PathBuf);

/// What [`open`] emits [`OpenRemoval`] from, for the shell to subscribe to.
pub struct Requests;

impl EventEmitter<OpenRemoval> for Requests {}

/// The window's [`Requests`], as a global handle.
struct OpenRequests(Entity<Requests>);

impl Global for OpenRequests {}

/// Creates the window's [`Requests`] and its [`Masks`](store::Masks). Needs [`files::init`](crate::images::files::init).
pub fn init(cx: &mut App) {
    let requests = cx.new(|_| Requests);
    cx.set_global(OpenRequests(requests));
    store::init(cx);
}

/// The window's [`Requests`]. Panics if [`init`] has not run.
pub fn requests(cx: &App) -> Entity<Requests> {
    cx.global::<OpenRequests>().0.clone()
}

/// Asks the shell to open the Object Removal dialog over the image at `path`.
pub fn open(path: &Path, cx: &mut App) {
    requests(cx).update(cx, |_, cx| cx.emit(OpenRemoval(path.to_path_buf())));
}
