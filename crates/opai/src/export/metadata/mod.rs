//! What an exported photograph's metadata is: the source's, as much of it as the user chose to keep, corrected to be
//! true of the file written.
//!
//! The source's metadata describes the photograph it was loaded as, and an export is a different file: other pixels,
//! perhaps another size, written by this application today. So the blocks are not copied as they are:
//!
//! - **EXIF** ([`mod@exif`]): the pixel size is the export's, the orientation is upright, the thumbnail is gone (it shows
//!   the picture before it was enhanced, and what a crop cut off), the software is this application and the
//!   modification date is now. When the photograph was taken is kept, and so is the camera maker's note, unless an
//!   object removal or a crop took part of the photograph out ([`Picture::parts_removed`]) or the location is to go.
//!   The subject's position goes once the pixels no longer line up with the source's ([`Picture::reframed`]).
//! - **XMP** ([`mod@xmp`]): Camera Raw's develop settings (`crs:`), the thumbnails and the pictures Google's
//!   photographs carry are removed, and what it repeats of the EXIF is made the export's. Face and subject regions go
//!   with the subject's position. A Google Pixel's maker note, which it keeps here rather than in the EXIF, follows
//!   the EXIF maker note's rule.
//! - **IPTC** ([`mod@iptc`]) is carried as it is, unless the location is to go: then its place datasets are removed.
//! - **The ICC profile** is carried as it is, whatever the choice: the pixels are still in it, and without it a
//!   wide-gamut photograph's colours are read wrong.
//!
//! A block that cannot be read well enough to correct is left out and logged, rather than written uncorrected or
//! failing the export. What the format then has no place for is [`save_with_metadata`]'s to leave out.
//!
//! [`save_with_metadata`]: crate::image::save_with_metadata
//! [`Picture::parts_removed`]: crate::image::Picture::parts_removed
//! [`Picture::reframed`]: crate::image::Picture::reframed

use std::fmt;
use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

use crate::image::{Metadata, MetadataKind, Picture};

mod exif;
mod iptc;
mod xmp;

/// Whether a photograph's export keeps its metadata. The ICC profile is kept by both choices.
///
/// Where the photograph was taken is a separate choice ([`WriteOptions::remove_location`]), as Lightroom Classic's
/// export makes it, and only means something with [`Keep`](Self::Keep).
///
/// Spelled `keep` and `none` by [`Display`](fmt::Display), [`FromStr`] and serde alike.
///
/// [`WriteOptions::remove_location`]: super::WriteOptions::remove_location
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MetadataChoice {
    /// All of it, corrected for the export.
    #[default]
    Keep,
    /// No EXIF, XMP or IPTC at all; only the ICC profile.
    None,
}

impl MetadataChoice {
    /// Every choice, in the order a chooser offers them.
    pub const ALL: [Self; 2] = [Self::Keep, Self::None];

    /// The choice's word: `keep` or `none`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::None => "none",
        }
    }
}

impl fmt::Display for MetadataChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for MetadataChoice {
    type Err = UnknownMetadataChoice;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|choice| choice.name() == text)
            .ok_or_else(|| UnknownMetadataChoice(text.to_owned()))
    }
}

/// A word that is none of [`MetadataChoice`]'s.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a metadata choice: keep or none")]
pub struct UnknownMetadataChoice(pub String);

/// What the export's EXIF and XMP name as the software that wrote it.
fn software() -> String {
    format!("Open Photo AI {}", crate::version())
}

/// What the corrected EXIF and XMP leave out besides what they always do.
#[derive(Debug, Clone, Copy, Default)]
struct Without {
    /// Where the photograph was taken.
    location: bool,
    /// The camera's maker note.
    maker_note: bool,
    /// What gives a position in the source's frame.
    positions: bool,
}

impl Without {
    /// What an export of `picture` leaves out, its location included where `remove_location`.
    fn of(picture: &Picture, remove_location: bool) -> Self {
        Self {
            location: remove_location,
            // The maker note is the camera's, unread and unreadable: it may hold where the photograph was taken, and
            // what the photograph showed before part of it was taken out. A Pixel keeps its note in the XMP.
            maker_note: remove_location || picture.parts_removed(),
            positions: picture.parts_removed() || picture.reframed(),
        }
    }
}

/// The metadata to write into an export of `picture` under `choice`, without where it was taken where
/// `remove_location`, written at `now`. `destination` is only for the log.
pub(crate) fn for_export(
    picture: &Picture,
    choice: MetadataChoice,
    remove_location: bool,
    now: DateTime<FixedOffset>,
    destination: &Path,
) -> Metadata {
    let (source, size) = (picture.metadata(), picture.dimensions());
    let mut metadata = Metadata { icc: source.icc.clone(), ..Metadata::default() };
    if choice == MetadataChoice::None {
        return metadata;
    }
    let left_out = |kind: MetadataKind| {
        move |reason: &String| {
            tracing::warn!(target: crate::logging::LOCAL_TARGET, op = "export", path = %destination.display(), %kind, %reason, "metadata that could not be corrected is left out");
        }
    };

    let without = Without::of(picture, remove_location);
    metadata.exif = source
        .exif
        .as_deref()
        .and_then(|block| exif::corrected(block, size, now, without).inspect_err(left_out(MetadataKind::Exif)).ok());
    metadata.xmp = source
        .xmp
        .as_deref()
        .and_then(|packet| xmp::corrected(packet, size, now, without).inspect_err(left_out(MetadataKind::Xmp)).ok());
    metadata.iptc = match &source.iptc {
        Some(block) if remove_location => iptc::without_location(block).inspect_err(left_out(MetadataKind::Iptc)).ok(),
        block => block.clone(),
    };
    metadata
}

#[cfg(test)]
mod tests;
