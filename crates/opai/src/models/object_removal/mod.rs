//! The object removal family: two models, Dubai and Abu Dhabi, one graph per precision each, run over a mask the user
//! made, both through one pipeline ([`pipeline`]).

pub(crate) mod abudhabi;
pub(crate) mod crop;
pub(crate) mod dubai;
pub(crate) mod pipeline;
pub(crate) mod regions;
pub(crate) mod variant;

use std::sync::Arc;

use image::GrayImage;
use serde::{Deserialize, Serialize};

use super::artifact::{ArtifactId, Family};
use super::operation::Operation;
use super::precision::{FloatPrecision, Precision};
use super::simple::single_artifact;

use crate::image::Mask;
use crate::pipeline::{Backend, Shared};
use rust_sak::ai::Tuning;

pub(crate) use variant::ALL;
pub use variant::ObjectRemovalVariant;

// The mask is supplied rather than made here, as face recovery's faces are: the user built it in a dialog from brush
// strokes and selections, so the operation carries the result and never a detection graph.
/// One object removal run: which model, and which pixels it is to remove.
///
/// `Clone` rather than `Copy`, like [`super::FaceRecovery`]: the mask is variable-sized. It is held as a
/// [`RemovalMask`], behind an `Arc`, so cloning an operation never copies a mask.
///
/// # Which of the two to reach for
///
/// This type is the one to **build**, through [`ObjectRemoval::dubai`] or [`ObjectRemoval::abu_dhabi`].
/// [`Operation`] — which carries it as [`Operation::ObjectRemoval`] — is the one to **keep**.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ObjectRemoval {
    /// The model and its precision.
    variant: ObjectRemovalVariant,
    /// The pixels this run is to remove, and part of the operation's identity: two masks are two requests.
    mask: RemovalMask,
}

impl ObjectRemoval {
    /// Dubai at `precision`, removing what `mask` covers.
    ///
    /// `mask` is taken in the photograph's own pixels, and is read at half coverage: what is kept is which pixels are
    /// covered, so two masks covering the same pixels make the same operation whatever their coverage below half. An
    /// empty mask is a legitimate value rather than an error — a run that removes nothing.
    pub fn dubai(precision: FloatPrecision, mask: &Mask) -> Operation {
        Self::carried(ObjectRemovalVariant::Dubai(precision), RemovalMask::from(mask))
    }

    /// Abu Dhabi at `precision`, removing what `mask` covers. `mask` is read as [`ObjectRemoval::dubai`] reads it.
    pub fn abu_dhabi(precision: FloatPrecision, mask: &Mask) -> Operation {
        Self::carried(ObjectRemovalVariant::AbuDhabi(precision), RemovalMask::from(mask))
    }

    /// The operation `variant` names over `mask`, already read.
    pub(crate) fn carried(variant: ObjectRemovalVariant, mask: RemovalMask) -> Operation {
        Operation::ObjectRemoval(Self { variant, mask })
    }

    /// Which model this runs, and at which precision.
    pub const fn variant(&self) -> ObjectRemovalVariant {
        self.variant
    }

    /// The pixels this run is to remove, as the model reads them.
    pub const fn mask(&self) -> &RemovalMask {
        &self.mask
    }

    /// The precision this runs at, widened to the common currency.
    pub fn precision(&self) -> Precision {
        self.variant.precision()
    }

    /// The execution-provider tuning measured for the model this runs, at the precision it runs at.
    pub(crate) fn profile(&self) -> Tuning {
        self.variant.profile()
    }

    /// The name a user interface shows: `Dubai (FP16)`. The mask is not in it.
    pub fn display_name(&self) -> String {
        self.to_string()
    }

    /// The artifact serving this operation.
    pub fn artifact(&self) -> ArtifactId {
        single_artifact(Family::ObjectRemoval, self.variant.codename(), self.precision())
    }

    /// The artifacts that must be on disk before this operation can run.
    ///
    /// Exactly one, and never a detection graph: the mask arrives already made.
    pub fn required_artifacts(&self) -> Vec<ArtifactId> {
        vec![self.artifact()]
    }

    /// The pipeline this operation runs — the **family's contract seam**. Every model of the family shares one
    /// contract, so this is one arm for all of them: only the graph, its profile and the name differ.
    pub(crate) fn pipeline<B: Backend>(&self) -> Shared<B> {
        pipeline::pipeline::<B>(self.display_name(), self.artifact(), self.profile(), self.mask.clone())
    }

    /// The key the run cache stores this operation's result under: `or-dubai-fp16-m<digest>-<w>x<h>`.
    ///
    /// Folds in the mask's size and the digest of the pixels it covers, because one set of weights serves every mask
    /// and two masks produce two images. The digest is the one [`RemovalMask`] compares by, so the tag is stable
    /// across runs and processes and changes when any covered pixel does. Hyphen-separated, so it cannot be mistaken
    /// for an underscore-separated artifact name.
    pub fn cache_tag(&self) -> String {
        format!(
            "{}-{}-{}-m{}-{}x{}",
            Family::ObjectRemoval.prefix(),
            self.variant.codename(),
            self.variant.precision(),
            self.mask.digest(),
            self.mask.width(),
            self.mask.height()
        )
    }
}

impl std::fmt::Display for ObjectRemoval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.variant.label(), self.variant.precision().label())
    }
}

/// A mask as the removal model reads it: its size, and which of its pixels are covered (coverage of at least half).
///
/// Held as the **run-length encoding** of the covered pixels — row-major runs alternating uncovered and covered,
/// starting with an uncovered one, which is zero long when the first pixel is covered — with an XXH3 digest of the
/// size and the runs beside it. Behind an `Arc`, so a clone is a refcount bump.
///
/// Two masks are equal exactly when they have the same size and cover the same pixels. Comparing them compares the
/// digests first and reads the runs only when those agree; hashing reads the digest alone. So a chain holding a
/// 12-megapixel mask never walks it to answer whether the user changed anything.
///
/// Serializes as `{ width, height, runs }`, which is both compact and the form the digest is taken over. A serialized
/// form whose runs do not describe exactly `width * height` pixels is refused on the way back in.
#[derive(Clone)]
pub struct RemovalMask(Arc<Encoded>);

/// What a [`RemovalMask`] holds.
struct Encoded {
    width: u32,
    height: u32,
    /// Canonical: no run is zero long except possibly the first, and the last is not zero long.
    runs: Vec<u64>,
    /// The covered pixels, counted once.
    covered: u64,
    /// XXH3 over the size and the runs, as lowercase hex.
    digest: String,
}

impl RemovalMask {
    /// Builds the mask from its canonical runs, counting and digesting them.
    fn from_canonical(width: u32, height: u32, runs: Vec<u64>) -> Self {
        let covered = runs.iter().skip(1).step_by(2).sum();

        let mut bytes = Vec::with_capacity(8 + runs.len() * 8);
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        for run in &runs {
            bytes.extend_from_slice(&run.to_le_bytes());
        }

        let digest = rust_sak::crypto::xxh3_bytes(&bytes);

        Self(Arc::new(Encoded { width, height, runs, covered, digest }))
    }

    /// The mask's width, in the photograph's pixels.
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// The mask's height, in the photograph's pixels.
    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// How many pixels are covered.
    pub fn covered(&self) -> u64 {
        self.0.covered
    }

    /// Whether no pixel is covered.
    pub fn is_empty(&self) -> bool {
        self.0.covered == 0
    }

    /// The digest the mask compares, hashes and is cached by, as lowercase hex.
    pub fn digest(&self) -> &str {
        &self.0.digest
    }

    /// The row-major runs, alternating uncovered and covered, starting with an uncovered one.
    pub fn runs(&self) -> &[u64] {
        &self.0.runs
    }

    /// One byte per pixel, row-major: 255 where covered and 0 elsewhere.
    pub(crate) fn plane(&self) -> Vec<u8> {
        let mut plane = Vec::with_capacity(self.0.width as usize * self.0.height as usize);

        for (index, run) in self.0.runs.iter().enumerate() {
            let value = if index % 2 == 1 { 255 } else { 0 };
            plane.resize(plane.len() + *run as usize, value);
        }

        plane
    }

    /// One byte per pixel of the rectangle `[x0, x1) x [y0, y1)`, row-major: 255 where covered and 0 elsewhere.
    ///
    /// Decoded straight from the runs, reading only those that reach the rectangle's rows, so a region's crop never
    /// needs the whole mask decoded.
    ///
    /// # Panics
    ///
    /// If the rectangle is not inside the mask.
    pub(crate) fn window(&self, (x0, y0): (u32, u32), (x1, y1): (u32, u32)) -> Vec<u8> {
        assert!(
            x0 <= x1 && y0 <= y1 && x1 <= self.0.width && y1 <= self.0.height,
            "[{x0}, {x1}) x [{y0}, {y1}) is not inside the {}x{} mask",
            self.0.width,
            self.0.height
        );

        let stride = u64::from(self.0.width);
        let (columns, x0, x1) = ((x1 - x0) as usize, u64::from(x0), u64::from(x1));
        let (first, end) = (u64::from(y0) * stride, u64::from(y1) * stride);
        let mut out = vec![0_u8; columns * (y1 - y0) as usize];
        let mut position = 0_u64;

        for (index, run) in self.0.runs.iter().enumerate() {
            let (start, stop) = (position, position + run);
            position = stop;

            if stop <= first || index % 2 == 0 {
                continue;
            }
            if start >= end {
                break;
            }

            // The covered run, clipped to the rectangle's rows, one row at a time.
            let (mut at, stop) = (start.max(first), stop.min(end));
            while at < stop {
                let y = at / stride;
                let row_stop = ((y + 1) * stride).min(stop);
                let (from, to) = ((at - y * stride).max(x0), (row_stop - y * stride).min(x1));

                if from < to {
                    let offset = (y - u64::from(y0)) as usize * columns + (from - x0) as usize;
                    out[offset..offset + (to - from) as usize].fill(255);
                }

                at = row_stop;
            }
        }

        out
    }

    /// The mask as a [`Mask`]: full coverage where covered and none elsewhere.
    pub fn to_mask(&self) -> Mask {
        let coverage =
            GrayImage::from_raw(self.0.width, self.0.height, self.plane()).expect("the runs cover the mask exactly");

        Mask::from_coverage(coverage)
    }
}

impl From<&Mask> for RemovalMask {
    fn from(mask: &Mask) -> Self {
        let mut runs = Vec::new();
        let mut covering = false;
        let mut length = 0_u64;

        for value in mask.coverage().as_raw() {
            let covered = Mask::is_covered(*value);

            if covered == covering {
                length += 1;
            } else {
                runs.push(length);
                covering = covered;
                length = 1;
            }
        }

        if length > 0 {
            runs.push(length);
        }

        Self::from_canonical(mask.width(), mask.height(), runs)
    }
}

impl PartialEq for RemovalMask {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || (self.0.width == other.0.width
                && self.0.height == other.0.height
                && self.0.digest == other.0.digest
                && self.0.runs == other.0.runs)
    }
}

impl Eq for RemovalMask {}

impl std::hash::Hash for RemovalMask {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.width.hash(state);
        self.0.height.hash(state);
        self.0.digest.hash(state);
    }
}

impl std::fmt::Debug for RemovalMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovalMask")
            .field("width", &self.0.width)
            .field("height", &self.0.height)
            .field("covered", &self.0.covered)
            .field("digest", &self.0.digest)
            .finish()
    }
}

/// The serialized form.
#[derive(Serialize, Deserialize)]
struct Wire {
    width: u32,
    height: u32,
    runs: Vec<u64>,
}

impl Serialize for RemovalMask {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Wire { width: self.0.width, height: self.0.height, runs: self.0.runs.clone() }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RemovalMask {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Wire { width, height, runs } = Wire::deserialize(deserializer)?;

        let pixels = u64::from(width) * u64::from(height);
        let described = runs.iter().try_fold(0_u64, |total, run| total.checked_add(*run));

        if described != Some(pixels) {
            return Err(serde::de::Error::custom(format!(
                "a {width}x{height} mask's runs describe {} pixels rather than {pixels}",
                described.map_or_else(|| "more than 2^64".to_string(), |count| count.to_string())
            )));
        }

        Ok(Self::from_canonical(width, height, canonical(&runs)))
    }
}

/// `runs` with every zero-length run after the first merged away, so two spellings of one set of pixels are one value.
fn canonical(runs: &[u64]) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::with_capacity(runs.len());

    for (index, run) in runs.iter().enumerate() {
        if *run == 0 {
            continue;
        }

        let covered = index % 2 == 1;

        match out.len() {
            0 if covered => out.extend([0, *run]),
            0 => out.push(*run),
            length if ((length - 1) % 2 == 1) == covered => *out.last_mut().expect("not empty") += run,
            _ => out.push(*run),
        }
    }

    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::test_support::hash_of;
    use image::Luma;

    /// A `width` by `height` mask covering the square of `side` at `(x, y)` at full coverage.
    pub(crate) fn square(width: u32, height: u32, (x, y): (u32, u32), side: u32) -> Mask {
        let mut mask = Mask::new(width, height);
        for yy in y..y + side {
            for xx in x..x + side {
                mask.coverage_mut().put_pixel(xx, yy, Luma([255]));
            }
        }
        mask
    }

    fn typed(carried: Operation) -> ObjectRemoval {
        match carried {
            Operation::ObjectRemoval(operation) => operation,
            other => panic!("an object removal constructor built {other:?}"),
        }
    }

    fn dubai(precision: FloatPrecision, mask: &Mask) -> ObjectRemoval {
        typed(ObjectRemoval::dubai(precision, mask))
    }

    #[test]
    fn dubai_names_its_published_artifacts_and_requires_nothing_else() {
        let mask = square(64, 48, (4, 4), 8);

        for (precision, name) in [(FloatPrecision::Fp32, "or_dubai_fp32"), (FloatPrecision::Fp16, "or_dubai_fp16")] {
            let operation = dubai(precision, &mask);

            assert_eq!(operation.artifact().as_str(), name);
            assert_eq!(operation.required_artifacts(), [operation.artifact()]);
            assert!(!operation.artifact().as_str().contains("int8"));
        }
    }

    #[test]
    fn the_carrier_reports_what_the_typed_operation_reports() {
        let mask = square(64, 48, (4, 4), 8);

        for precision in FloatPrecision::ALL {
            let carried = ObjectRemoval::dubai(precision, &mask);
            let typed = dubai(precision, &mask);

            assert_eq!(carried.family(), Family::ObjectRemoval);
            assert_eq!(carried.precision(), typed.precision());
            assert_eq!(carried.display_name(), typed.display_name());
            assert_eq!(carried.required_artifacts(), typed.required_artifacts());
            assert_eq!(carried.cache_tag(), typed.cache_tag());
            assert_eq!(carried.profile(), typed.profile());
        }
    }

    fn abu_dhabi(precision: FloatPrecision, mask: &Mask) -> ObjectRemoval {
        typed(ObjectRemoval::abu_dhabi(precision, mask))
    }

    #[test]
    fn abu_dhabi_names_its_published_artifacts_and_requires_nothing_else() {
        let mask = square(64, 48, (4, 4), 8);

        for (precision, name) in
            [(FloatPrecision::Fp32, "or_abudhabi_fp32"), (FloatPrecision::Fp16, "or_abudhabi_fp16")]
        {
            let operation = abu_dhabi(precision, &mask);

            assert_eq!(operation.artifact().as_str(), name);
            assert_eq!(operation.required_artifacts(), [operation.artifact()]);
            assert!(!operation.artifact().as_str().contains("int8"));
        }
    }

    #[test]
    fn abu_dhabi_reports_its_display_name() {
        assert_eq!(abu_dhabi(FloatPrecision::Fp32, &Mask::new(4, 4)).display_name(), "Abu Dhabi (FP32)");
        assert_eq!(abu_dhabi(FloatPrecision::Fp16, &Mask::new(4, 4)).display_name(), "Abu Dhabi (FP16)");
    }

    #[test]
    fn two_models_over_one_mask_are_two_operations() {
        // The spec's "Two models over one mask are two operations".
        let mask = square(64, 48, (10, 10), 6);

        for precision in FloatPrecision::ALL {
            let (a, b) = (dubai(precision, &mask), abu_dhabi(precision, &mask));

            assert_ne!(a, b);
            assert_ne!(hash_of(&a), hash_of(&b));
            assert_ne!(a.cache_tag(), b.cache_tag());
            assert!(b.cache_tag().starts_with(&format!("or-abudhabi-{}-m", b.precision())), "{}", b.cache_tag());
        }
    }

    #[test]
    fn dubai_reports_its_display_name() {
        assert_eq!(dubai(FloatPrecision::Fp16, &Mask::new(4, 4)).display_name(), "Dubai (FP16)");
        assert_eq!(dubai(FloatPrecision::Fp32, &Mask::new(4, 4)).display_name(), "Dubai (FP32)");
    }

    #[test]
    fn an_operation_reports_the_mask_it_was_given() {
        // The spec's "An operation reports the mask it was given".
        let operation = dubai(FloatPrecision::Fp32, &square(640, 480, (100, 200), 10));
        let mask = operation.mask();

        assert_eq!((mask.width(), mask.height(), mask.covered()), (640, 480, 100));
        assert_eq!(mask.to_mask(), square(640, 480, (100, 200), 10));
    }

    #[test]
    fn coverage_below_half_does_not_distinguish_two_operations() {
        let mut soft = square(64, 48, (10, 10), 6);
        for (x, y) in [(0, 0), (40, 30), (11, 30)] {
            soft.coverage_mut().put_pixel(x, y, Luma([127]));
        }
        soft.coverage_mut().put_pixel(12, 12, Luma([128]));

        let hard = square(64, 48, (10, 10), 6);

        assert_eq!(dubai(FloatPrecision::Fp16, &soft), dubai(FloatPrecision::Fp16, &hard));
        assert_eq!(hash_of(&dubai(FloatPrecision::Fp16, &soft)), hash_of(&dubai(FloatPrecision::Fp16, &hard)));
        assert_eq!(dubai(FloatPrecision::Fp16, &soft).cache_tag(), dubai(FloatPrecision::Fp16, &hard).cache_tag());
    }

    #[test]
    fn one_pixel_more_is_a_different_operation_with_a_different_tag() {
        let base = square(64, 48, (10, 10), 6);
        let mut more = base.clone();
        more.coverage_mut().put_pixel(30, 30, Luma([200]));

        let (a, b) = (dubai(FloatPrecision::Fp32, &base), dubai(FloatPrecision::Fp32, &more));

        assert_ne!(a, b);
        assert_ne!(a.cache_tag(), b.cache_tag());
        assert_ne!(hash_of(&a), hash_of(&b));
    }

    #[test]
    fn the_precision_and_the_size_are_in_the_identity() {
        let mask = square(64, 48, (10, 10), 6);

        assert_ne!(dubai(FloatPrecision::Fp32, &mask), dubai(FloatPrecision::Fp16, &mask));
        assert_ne!(dubai(FloatPrecision::Fp32, &Mask::new(64, 48)), dubai(FloatPrecision::Fp32, &Mask::new(48, 64)));
        assert_ne!(
            dubai(FloatPrecision::Fp32, &Mask::new(64, 48)).cache_tag(),
            dubai(FloatPrecision::Fp32, &Mask::new(48, 64)).cache_tag()
        );
    }

    #[test]
    fn an_empty_mask_is_accepted() {
        let operation = dubai(FloatPrecision::Fp16, &Mask::new(320, 200));

        assert!(operation.mask().is_empty());
        assert_eq!(operation.mask().runs(), [320 * 200]);
        assert_eq!(operation.required_artifacts().len(), 1);
    }

    #[test]
    fn a_tag_is_pinned_and_so_stable_across_processes() {
        // Pinned as a literal: the digest is XXH3 over the size and the runs, so the same mask reports this in any
        // process on any machine. A change here invalidates every cached removal.
        let tag = dubai(FloatPrecision::Fp16, &square(8, 4, (1, 1), 2)).cache_tag();

        assert_eq!(tag, dubai(FloatPrecision::Fp16, &square(8, 4, (1, 1), 2)).cache_tag());
        assert!(tag.starts_with("or-dubai-fp16-m") && tag.ends_with("-8x4"), "{tag}");
        assert_eq!(tag, "or-dubai-fp16-m".to_string() + PINNED_DIGEST + "-8x4");
        assert!(!tag.contains('_'));
    }

    /// The digest of an 8x4 mask covering the 2x2 square at (1, 1): runs `[9, 2, 6, 2, 13]`.
    const PINNED_DIGEST: &str = "fab76dfb70599ad5";

    #[test]
    fn the_runs_start_uncovered_and_alternate() {
        let mask = RemovalMask::from(&square(8, 4, (1, 1), 2));
        assert_eq!(mask.runs(), [9, 2, 6, 2, 13]);

        let corner = RemovalMask::from(&square(4, 2, (0, 0), 1));
        assert_eq!(corner.runs(), [0, 1, 7]);
        assert_eq!(corner.plane(), [255, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_window_is_the_same_rectangle_of_the_whole_plane() {
        // Runs that start and end mid-row, span whole rows, and touch every edge of the mask.
        let mut mask = square(37, 23, (0, 0), 5);
        for (x, y, side) in [(30, 18, 5), (10, 4, 12), (36, 0, 1)] {
            for yy in y..y + side {
                for xx in x..x + side {
                    mask.coverage_mut().put_pixel(xx, yy, Luma([255]));
                }
            }
        }
        for x in 0..37 {
            mask.coverage_mut().put_pixel(x, 20, Luma([255]));
        }

        let removal = RemovalMask::from(&mask);
        let plane = removal.plane();

        for (x0, y0, x1, y1) in
            [(0, 0, 37, 23), (3, 2, 20, 21), (11, 5, 12, 6), (36, 0, 37, 23), (5, 7, 5, 9), (0, 20, 37, 21)]
        {
            let expected: Vec<u8> = (y0..y1)
                .flat_map(|y| plane[(y * 37 + x0) as usize..(y * 37 + x1) as usize].iter().copied())
                .collect();

            assert_eq!(removal.window((x0, y0), (x1, y1)), expected, "[{x0}, {x1}) x [{y0}, {y1})");
        }
    }

    #[test]
    fn a_large_mask_survives_a_round_trip_through_serialization() {
        // The spec's "A round trip", at 3072x4096.
        let mut mask = square(3072, 4096, (1000, 2000), 400);
        for x in 0..3072 {
            mask.coverage_mut().put_pixel(x, (x * 7) % 4096, Luma([255]));
        }

        let original = ObjectRemoval::dubai(FloatPrecision::Fp16, &mask);
        let json = serde_json::to_string(&original).expect("serializes");
        let back: Operation = serde_json::from_str(&json).expect("deserializes");

        assert_eq!(back, original);
        assert_eq!(typed(back).mask().to_mask(), mask);
    }

    #[test]
    fn a_corrupt_mask_is_refused() {
        // The spec's "A corrupt mask is refused": runs describing more or fewer pixels than the size.
        for runs in ["[10, 2, 3]", "[10, 2, 30]", "[]", "[18446744073709551615, 2]"] {
            let json = format!(
                r#"{{"family":"object_removal","variant":{{"codename":"dubai","precision":"fp16"}},"mask":{{"width":4,"height":4,"runs":{runs}}}}}"#
            );

            assert!(serde_json::from_str::<Operation>(&json).is_err(), "{runs} was accepted");
        }
    }

    #[test]
    fn a_non_canonical_spelling_of_the_same_pixels_is_the_same_mask() {
        let canonical: RemovalMask = serde_json::from_str(r#"{"width":4,"height":2,"runs":[1,2,5]}"#).unwrap();
        let spelled: RemovalMask = serde_json::from_str(r#"{"width":4,"height":2,"runs":[1,0,0,2,0,0,5]}"#).unwrap();
        let leading: RemovalMask = serde_json::from_str(r#"{"width":4,"height":2,"runs":[0,0,1,2,5,0]}"#).unwrap();

        assert_eq!(spelled, canonical);
        assert_eq!(spelled.digest(), canonical.digest());
        assert_eq!(leading.runs(), canonical.runs());
    }
}
