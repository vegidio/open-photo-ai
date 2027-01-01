//! The image the application is working on: its pixels, where they came from, what identifies them, and the metadata
//! its file carried.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ::image::DynamicImage;
use rust_sak::image::Metadata;

/// A decoded image together with where its pixels came from and the identity that describes them.
///
/// This is the one description of "an image the application is working on" that inference, the per-operation cache
/// and the export queue all work from.
///
/// # Identity
///
/// [`identity`](Self::identity) is a lowercase hexadecimal string, and what holds of every picture is that it
/// describes **these** pixels: it is never carried onto different ones and is never stale. The fields are private
/// and the pixels cannot be altered in place. It is what the per-operation cache is keyed on.
///
/// Where the value comes from depends on who produced the picture:
///
/// - **Loaded** through [`load`](fn@super::load), it is the XXH3-64 of the **whole** of the file's bytes — the same
///   value [`rust_sak::crypto::xxh3_file`] produces for that file. That equality is the loader's guarantee and the
///   point of it: a file listing can hash a path without decoding it, and later recognise the loaded image as the
///   same one.
/// - **Computed** from other pixels, it is derived from the identity of what they were computed from together with
///   what was done to them. No file on disk hashes to it, and none needs to.
///
/// [`Picture::new`] is the one place the invariant can be broken, because it is the one place pixels and an identity
/// meet without having been read from the same file; see its documentation.
///
/// # Metadata
///
/// [`metadata`](Self::metadata) is the EXIF, ICC profile, XMP and IPTC the source file carried, as
/// [`load`](fn@super::load) read them, and none for a picture built with [`Picture::new`]. It describes the photograph
/// rather than these pixels, so it is not part of the identity, and a picture computed from another keeps it
/// ([`derive`](Self::derive)): an export is where it is corrected for what was written.
///
/// A picture also remembers whether part of what its source shows has been taken out of it, by an object removal or a
/// crop ([`parts_removed`](Self::parts_removed)), which every picture derived from it inherits. An export then leaves out
/// what in the metadata could still show the original, such as a camera's maker note.
///
/// Likewise whether its pixels no longer sit where the source file's do ([`reframed`](Self::reframed)), so that an
/// export leaves out what gives a position in the source, such as a face region.
///
/// # Cost of cloning
///
/// Cloning shares the pixels rather than copying them, which after an 8x upscale is the difference between a
/// refcount bump and several hundred megabytes. The metadata is shared the same way.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Where the pixels came from, never where they are going.
    path: PathBuf,
    // Behind an `Arc` so the pixels cannot be altered in place while `identity` goes on describing what they used to
    // be — the failure the reference's type warns about and cannot prevent. Sharing is also what lets the asynchronous
    // operations exist at all: `spawn_blocking` requires `'static`, so a borrow of the caller's image cannot cross onto
    // a blocking thread, and a copy would defeat the purpose of going there.
    /// The decoded pixels, shared rather than owned.
    pixels: Arc<DynamicImage>,
    /// The identity of these pixels, lowercase hexadecimal. See the type's documentation for where it comes from.
    identity: String,
    /// The metadata of the file the pixels came from, shared rather than owned.
    metadata: Arc<Metadata>,
    /// Whether part of what the source shows has been taken out of these pixels: a removal, or a crop.
    parts_removed: bool,
    /// Whether positions in the source file no longer hold in these pixels: a crop, flip or turn.
    reframed: bool,
}

impl Picture {
    /// Builds an image from pixels and the identity that describes them.
    ///
    /// **The caller is responsible for the pairing.** Nothing here can check that `identity` describes `pixels` —
    /// a hash is opaque, and when the pixels were decoded the bytes behind them are gone. Loading a file goes
    /// through [`load`](fn@super::load), which derives both from the same bytes; this constructor exists for the cases
    /// that cannot.
    pub fn new(path: impl Into<PathBuf>, pixels: impl Into<Arc<DynamicImage>>, identity: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            pixels: pixels.into(),
            identity: identity.into(),
            metadata: Arc::default(),
            parts_removed: false,
            reframed: false,
        }
    }

    /// This picture with `metadata` in place of what it carried.
    pub fn with_metadata(mut self, metadata: impl Into<Arc<Metadata>>) -> Self {
        self.metadata = metadata.into();
        self
    }

    /// This picture, marked as having had part of what its source shows taken out: an object removed, or a crop.
    pub fn with_parts_removed(mut self) -> Self {
        self.parts_removed = true;
        self
    }

    /// This picture, marked as cropped, flipped or turned from what its source file stores.
    pub fn with_reframed(mut self) -> Self {
        self.reframed = true;
        self
    }

    /// A picture computed from this one: `pixels` under the `identity` that describes them, at this picture's path,
    /// with its metadata and whether parts of it were removed or it was reframed.
    ///
    /// The caller is responsible for the pairing, as with [`Picture::new`].
    pub fn derive(&self, pixels: impl Into<Arc<DynamicImage>>, identity: impl Into<String>) -> Self {
        Self {
            parts_removed: self.parts_removed,
            reframed: self.reframed,
            ..Self::new(&self.path, pixels, identity)
        }
        .with_metadata(Arc::clone(&self.metadata))
    }

    /// Where the pixels were read from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The decoded pixels.
    pub fn pixels(&self) -> &DynamicImage {
        &self.pixels
    }

    /// The pixels as a shared handle, for a caller that needs to keep them beyond this image's lifetime.
    ///
    /// Cheap: a refcount bump, not a copy. This is how an operation hands the same pixels to a blocking thread
    /// without the caller giving up its own image.
    pub fn shared_pixels(&self) -> Arc<DynamicImage> {
        Arc::clone(&self.pixels)
    }

    /// What identifies these pixels, lowercase hexadecimal. See the type's documentation for where it comes from.
    pub fn identity(&self) -> &str {
        &self.identity
    }

    /// The metadata of the file the pixels came from: empty for a picture that was not loaded from one. See the type's
    /// documentation.
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Whether part of what the source shows has been taken out of this picture, here or in a picture it was derived
    /// from: an object removal, or a crop. See the type's documentation.
    pub fn parts_removed(&self) -> bool {
        self.parts_removed
    }

    /// Whether positions in the source file no longer hold in this picture, here or in a picture it was derived from:
    /// it was cropped, flipped or turned. See the type's documentation.
    pub fn reframed(&self) -> bool {
        self.reframed
    }

    /// The image's width and height, in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        // Derived from the pixels on every call rather than stored. A stored pair would be a second answer to a
        // question the pixels already answer, and a second answer is a thing that can disagree — the same class of
        // defect as a stale identity, which this type otherwise spends its shape preventing.
        (self.pixels.width(), self.pixels.height())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::image::RgbaImage;

    /// An image of a known size, built rather than decoded so the test does not depend on a fixture.
    fn image_of(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::new(width, height))
    }

    #[test]
    fn the_reported_dimensions_are_the_pixels_own() {
        let source = Picture::new("/pictures/wide.png", image_of(640, 480), "0123456789abcdef");

        assert_eq!(source.dimensions(), (640, 480));
        // Derived rather than stored, so the two cannot disagree: the same numbers the pixels themselves report.
        assert_eq!(source.dimensions(), (source.pixels().width(), source.pixels().height()));
    }

    #[test]
    fn the_path_and_the_identity_are_reported_back_as_given() {
        let source = Picture::new("/pictures/holiday.jpg", image_of(2, 2), "cafebabecafebabe");

        assert_eq!(source.path(), Path::new("/pictures/holiday.jpg"));
        assert_eq!(source.identity(), "cafebabecafebabe");
    }

    #[test]
    fn cloning_shares_the_pixel_buffer_rather_than_copying_it() {
        let source = Picture::new("/pictures/large.tif", image_of(64, 64), "deadbeefdeadbeef");
        let copy = source.clone();

        assert!(
            std::ptr::eq(source.pixels(), copy.pixels()),
            "the clone decoded a second buffer instead of sharing the first"
        );
        assert_eq!(Arc::strong_count(&source.shared_pixels()), 3, "the handle is not the one the clone shares");
    }

    #[test]
    fn the_shared_handle_outlives_the_image_it_came_from() {
        // What an operation does: take the pixels onto a blocking thread, where nothing borrowed can go, while the
        // caller keeps — or in this case drops — its own image.
        let pixels = {
            let source = Picture::new("/pictures/small.png", image_of(8, 8), "f00df00df00df00d");
            source.shared_pixels()
        };

        assert_eq!((pixels.width(), pixels.height()), (8, 8));
    }

    #[test]
    fn a_picture_built_from_pixels_carries_no_metadata() {
        let source = Picture::new("/pictures/small.png", image_of(2, 2), "f00df00df00df00d");

        assert!(source.metadata().is_empty());
    }

    #[test]
    fn a_derived_picture_keeps_the_path_and_the_metadata_and_takes_the_new_pixels_and_identity() {
        let metadata = Metadata::default().with_xmp("<x:xmpmeta xmlns:x='adobe:ns:meta/'/>");
        let source = Picture::new("/pictures/holiday.jpg", image_of(4, 4), "cafebabecafebabe").with_metadata(metadata);

        let derived = source.derive(image_of(8, 8), "0123456789abcdef");

        assert_eq!(derived.path(), source.path());
        assert_eq!(derived.metadata(), source.metadata());
        assert_eq!((derived.dimensions(), derived.identity()), ((8, 8), "0123456789abcdef"));
    }

    #[test]
    fn a_removal_or_crop_is_remembered_by_every_picture_derived_from_it() {
        let source = Picture::new("/pictures/holiday.jpg", image_of(4, 4), "cafebabecafebabe");
        assert!(!source.parts_removed() && !source.derive(image_of(8, 8), "0123").parts_removed());

        let cut = source.with_parts_removed();
        let enhanced = cut.derive(image_of(8, 8), "0123").derive(image_of(16, 16), "4567");

        assert!(enhanced.parts_removed());
    }

    #[test]
    fn reframing_is_remembered_by_every_picture_derived_from_it() {
        let source = Picture::new("/pictures/holiday.jpg", image_of(4, 4), "cafebabecafebabe");
        assert!(!source.reframed() && !source.derive(image_of(8, 8), "0123").reframed());

        let enhanced = source.with_reframed().derive(image_of(8, 8), "0123").derive(image_of(16, 16), "4567");

        assert!(enhanced.reframed());
    }
}
