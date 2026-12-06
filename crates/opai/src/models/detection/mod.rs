//! The detection family: two models whose result is not an image. New York finds the faces in a photograph, and Los
//! Angeles selects the object under a point of one.

pub(crate) mod losangeles;
pub(crate) mod newyork;
pub(crate) mod variant;

use std::marker::PhantomData;

use serde::{Deserialize, Serialize};

use super::artifact::{ArtifactId, Family};
use super::face::{Faces, Point};
use super::precision::{FloatPrecision, Precision};
use super::simple::single_artifact;

use rust_sak::ai::Tuning;

pub use losangeles::silhouette::Silhouette;
pub(crate) use variant::ALL;
pub use variant::DetectionVariant;

/// One detection run: which model, at which precision, and — for an object selection — at which point. Generic over
/// what the run **produces**, which is what makes that a property of the type rather than of a value.
///
/// - [`Detection<Faces>`] is a face detection, built by [`Detection::newyork`], and a run of it produces [`Faces`].
/// - [`Detection<Silhouette>`] is an object selection, built by [`Detection::losangeles`], and a run of it produces
///   the [`Silhouette`] of the object under its point.
///
/// What makes this family unlike the seven others is that neither result is an image, so neither is an
/// [`Operation`](super::operation::Operation) and neither can be placed in a chain.
///
/// The constructors are the only door. There is no public way to pair Los Angeles with `Faces`, or New York with a
/// point: that pairing does not compile rather than being refused.
///
/// Nothing here owns a native resource: it is a plain `Copy` value describing *what* to run, which is what lets a
/// front end hold and persist one independently of any session built from it.
///
/// # Which of the two to reach for
///
/// A `Detection` is what to **run**: [`Opai::execute`](crate::Opai::execute) takes it and hands back its own result
/// type. [`Analysis`](super::operation::Analysis) — which carries either instantiation, and which `.into()` builds — is
/// what to **keep**: stored, serialized across a process boundary, or matched on to dispatch.
pub struct Detection<O = Faces> {
    // No per-run input for New York, expressed as the **absence of a value** rather than as something defaulted.
    /// The model and its precision.
    variant: DetectionVariant,
    /// The point an object selection is made at, quantized to a hundredth of a pixel; `None` for a face detection.
    point: Option<Point>,
    /// What a run produces. A function pointer so the marker is `Send`, `Sync` and `Copy` whatever `O` is.
    output: PhantomData<fn() -> O>,
}

impl Detection<Faces> {
    /// New York, the face detector, at `precision`.
    ///
    /// Published at FP32 and FP16 and at no other precision, which is why the argument is a [`FloatPrecision`].
    pub const fn newyork(precision: FloatPrecision) -> Self {
        Self::new(DetectionVariant::NewYork(precision), None)
    }

    /// The detection whose faces a face recovery restores: New York at FP32, **whatever the recovery model's tier**.
    ///
    /// The one answer every caller that feeds a face recovery shares — the autopilot's face signal, the GUI's face
    /// picker and its enhance path, and the benchmark's auxiliary run — so the faces a suggestion found, the faces a
    /// user picked from and the faces a restore is handed come from the same detection, and are served by the same
    /// run-store entry rather than by a second detector build keyed a second way.
    ///
    /// A constant rather than a function of the recovery model's precision. The two builds are required to find the
    /// same faces in the same order, differing at most sub-pixel, and a [`Face`](super::face::Face) is quantized to a
    /// hundredth of a pixel on acceptance, so in the overwhelming majority of cases the two answers are the *same
    /// value*. Following the tier would therefore buy nothing and cost a second detector on disk plus a second
    /// run-store entry per photograph per framing, where one serves both. FP32 rather than FP16 because it is the build
    /// every provider runs, and the one the reference detects with.
    pub const fn for_face_recovery() -> Self {
        Self::newyork(FloatPrecision::Fp32)
    }

    /// The artifact serving this operation: New York is published as a single graph.
    pub fn artifact(self) -> ArtifactId {
        single_artifact(Family::Detection, self.variant.codename(), self.precision())
    }
}

impl Detection<Silhouette> {
    /// Los Angeles, the object segmenter, at `precision`, selecting the object under `point`.
    ///
    /// `point` is in the photograph's own pixels — the unframed photograph, as it was decoded — and is quantized to a
    /// hundredth of a pixel, as a [`Face`](super::face::Face)'s coordinates are, so two points closer than that are
    /// one operation. A point outside the photograph is not refused: a run of it produces an empty silhouette.
    pub fn losangeles(precision: FloatPrecision, point: Point) -> Self {
        Self::new(DetectionVariant::LosAngeles(precision), Some(point.quantized()))
    }

    /// The point this selects the object under.
    pub fn point(self) -> Point {
        self.point.expect("a selection is only ever built with its point")
    }

    /// The image encoder's graph: what turns the photograph into the embeddings every point is decoded against.
    pub(crate) fn encoder(self) -> ArtifactId {
        ArtifactId::suffixed(Family::Detection, self.variant.codename(), "_encoder", self.precision())
    }

    /// The prompt decoder's graph: what turns one point and the embeddings into three candidate masks.
    pub(crate) fn decoder(self) -> ArtifactId {
        ArtifactId::suffixed(Family::Detection, self.variant.codename(), "_decoder", self.precision())
    }
}

impl<O> Detection<O> {
    /// The operation running `variant`, at `point` where it takes one.
    ///
    /// Crate-private, because the public form could pair Los Angeles with [`Faces`]: [`Detection::newyork`] and
    /// [`Detection::losangeles`] are the doors.
    pub(crate) const fn new(variant: DetectionVariant, point: Option<Point>) -> Self {
        Self { variant, point, output: PhantomData }
    }

    /// Which model this runs, and at which precision.
    pub const fn variant(self) -> DetectionVariant {
        self.variant
    }

    /// The precision this runs at, widened to the common currency.
    pub fn precision(self) -> Precision {
        self.variant.precision()
    }

    /// The execution-provider tuning measured for the model this runs, at the precision it runs at.
    pub(crate) fn profile(self) -> Tuning {
        // Asked of the variant, because the variant is what names the graph a measurement was made against — and the
        // precision it was measured at travels inside it.
        self.variant.profile()
    }

    /// The name a user interface shows: `New York (FP32)`, `Los Angeles (FP16)`.
    pub fn display_name(self) -> String {
        self.to_string()
    }

    /// The artifacts that must be on disk before this operation can run, in the order a run first needs them.
    ///
    /// One for New York, its graph. Two for Los Angeles: its encoder, then its decoder.
    pub fn required_artifacts(self) -> Vec<ArtifactId> {
        // A `Vec` to match `upscale::Upscale::required_artifacts`, so that whoever downloads what an operation needs
        // asks every family the same question.
        let codename = self.variant.codename();
        let precision = self.precision();

        match self.variant {
            DetectionVariant::NewYork(_) => vec![single_artifact(Family::Detection, codename, precision)],
            DetectionVariant::LosAngeles(_) => vec![
                ArtifactId::suffixed(Family::Detection, codename, "_encoder", precision),
                ArtifactId::suffixed(Family::Detection, codename, "_decoder", precision),
            ],
        }
    }

    /// The key the run cache would store this operation's result under, and what names it in the log.
    ///
    /// The variant and the precision, and for a selection the point at a hundredth of a pixel. Hyphen-separated, so it
    /// cannot be mistaken for an underscore-separated artifact name. A selection's result is never stored (see
    /// [`Opai::execute`](crate::Opai::execute)), so for it this is identity and a log field only.
    pub fn cache_tag(self) -> String {
        // Written deliberately rather than derived from the serialized form, so that renaming a field cannot silently
        // invalidate every cached result.
        let tag = format!("{}-{}-{}", Family::Detection.prefix(), self.variant.codename(), self.variant.precision());

        match self.point {
            None => tag,
            Some(point) => format!("{tag}-p{:.2},{:.2}", point.x, point.y),
        }
    }
}

// Written out rather than derived: a derive would bound each on `O`, and `O` is a marker that is never held — a
// `Detection<Faces>` is `Copy` although `Faces` is not.
impl<O> Clone for Detection<O> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<O> Copy for Detection<O> {}

impl<O> PartialEq for Detection<O> {
    fn eq(&self, other: &Self) -> bool {
        (self.variant, self.point) == (other.variant, other.point)
    }
}

impl<O> Eq for Detection<O> {}

impl<O> std::hash::Hash for Detection<O> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.variant, self.point).hash(state);
    }
}

impl<O> std::fmt::Debug for Detection<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("Detection");
        debug.field("variant", &self.variant);

        if let Some(point) = self.point {
            debug.field("point", &point);
        }

        debug.finish()
    }
}

impl<O> std::fmt::Display for Detection<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.variant.label(), self.variant.precision().label())
    }
}

/// The serialized form both instantiations share: the variant, and the point where there is one.
///
/// A New York detection writes no `point` at all, so its form is exactly the one published before Los Angeles existed.
#[derive(Serialize, Deserialize)]
struct Serialized {
    variant: DetectionVariant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    point: Option<Point>,
}

impl<O> Serialize for Detection<O> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Serialized { variant: self.variant, point: self.point }.serialize(serializer)
    }
}

// One impl per instantiation, each refusing the pairing the other one is: a stored face detection naming Los Angeles,
// or a stored selection without its point, is not a value either type can hold.
impl<'de> Deserialize<'de> for Detection<Faces> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Serialized::deserialize(deserializer)? {
            Serialized { variant: DetectionVariant::NewYork(precision), point: None } => Ok(Self::newyork(precision)),
            Serialized { variant, .. } => {
                Err(serde::de::Error::custom(format!("{variant:?} with or without a point does not detect faces")))
            }
        }
    }
}

impl<'de> Deserialize<'de> for Detection<Silhouette> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Serialized::deserialize(deserializer)? {
            Serialized { variant: DetectionVariant::LosAngeles(precision), point: Some(point) } => {
                Ok(Self::losangeles(precision, point))
            }
            Serialized { variant, .. } => {
                Err(serde::de::Error::custom(format!("{variant:?} without a point does not select an object")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::variant::tests::every_variant;
    use super::*;
    use crate::models::face::{DetectionOutput, Faces, tests::face_at};
    use crate::models::precision::FloatPrecision;
    use crate::models::test_support::hash_of;

    /// New York at every precision it is published in.
    fn every_newyork() -> Vec<Detection<Faces>> {
        FloatPrecision::ALL.into_iter().map(Detection::newyork).collect()
    }

    /// Los Angeles at every precision it is published in, at one point.
    fn every_losangeles() -> Vec<Detection<Silhouette>> {
        FloatPrecision::ALL
            .into_iter()
            .map(|precision| Detection::losangeles(precision, Point::new(12.0, 34.5)))
            .collect()
    }

    #[test]
    fn every_variant_names_the_artifacts_it_is_published_as() {
        // Pinned as literals because they key the on-disk cache and name the downloaded files.
        assert_eq!(Detection::newyork(FloatPrecision::Fp32).artifact().as_str(), "dt_newyork_fp32");
        assert_eq!(Detection::newyork(FloatPrecision::Fp16).artifact().as_str(), "dt_newyork_fp16");

        for (precision, suffix) in [(FloatPrecision::Fp32, "fp32"), (FloatPrecision::Fp16, "fp16")] {
            let selection = Detection::losangeles(precision, Point::new(1.0, 1.0));

            assert_eq!(selection.encoder().as_str(), format!("dt_losangeles_encoder_{suffix}"));
            assert_eq!(selection.decoder().as_str(), format!("dt_losangeles_decoder_{suffix}"));
        }
    }

    #[test]
    fn new_york_requires_its_one_graph_and_los_angeles_its_encoder_then_its_decoder() {
        for detection in every_newyork() {
            assert_eq!(detection.required_artifacts(), vec![detection.artifact()]);
        }

        for selection in every_losangeles() {
            assert_eq!(selection.required_artifacts(), vec![selection.encoder(), selection.decoder()]);
        }
    }

    #[test]
    fn no_artifact_name_this_family_can_produce_is_an_int8_one() {
        // INT8 is unrepresentable rather than refused: `DetectionVariant` carries a `FloatPrecision`, so there is no
        // value to pass that would compose `dt_newyork_int8` or `dt_losangeles_*_int8`.
        for variant in every_variant() {
            for artifact in Detection::<Faces>::new(variant, None).required_artifacts() {
                assert!(!artifact.as_str().contains("int8"), "{variant:?}");
            }
        }
    }

    #[test]
    fn a_face_detection_is_fully_described_by_its_variant_and_precision() {
        for one in every_newyork() {
            let two = Detection::newyork(match one.variant() {
                DetectionVariant::NewYork(precision) => precision,
                DetectionVariant::LosAngeles(_) => unreachable!(),
            });

            assert_eq!(one, two);
            assert_eq!(hash_of(&one), hash_of(&two));
            assert_eq!(one.cache_tag(), two.cache_tag());
        }
    }

    #[test]
    fn two_selections_differing_only_in_their_point_are_two_operations() {
        let one = Detection::losangeles(FloatPrecision::Fp16, Point::new(10.0, 20.0));
        let two = Detection::losangeles(FloatPrecision::Fp16, Point::new(10.0, 21.0));

        assert_ne!(one, two);
        assert_ne!(one.cache_tag(), two.cache_tag());
    }

    #[test]
    fn a_point_is_quantized_to_a_hundredth_so_equality_and_the_tag_agree() {
        let one = Detection::losangeles(FloatPrecision::Fp32, Point::new(10.001, 20.004));
        let two = Detection::losangeles(FloatPrecision::Fp32, Point::new(9.999, 19.996));

        assert_eq!(one, two, "two points within a hundredth were two operations");
        assert_eq!(hash_of(&one), hash_of(&two));
        assert_eq!(one.cache_tag(), "dt-losangeles-fp32-p10.00,20.00");
        assert_eq!(one.point(), Point::new(10.0, 20.0));
    }

    #[test]
    fn two_precisions_are_different_operations() {
        assert_ne!(Detection::newyork(FloatPrecision::Fp32), Detection::newyork(FloatPrecision::Fp16));
        assert_ne!(
            Detection::newyork(FloatPrecision::Fp32).cache_tag(),
            Detection::newyork(FloatPrecision::Fp16).cache_tag()
        );

        let point = Point::new(5.0, 5.0);
        assert_ne!(
            Detection::losangeles(FloatPrecision::Fp32, point),
            Detection::losangeles(FloatPrecision::Fp16, point)
        );
    }

    #[test]
    fn an_operation_is_usable_as_a_lookup_key_directly() {
        let mut registry = std::collections::HashMap::new();
        registry.insert(Detection::newyork(FloatPrecision::Fp16), "loaded");

        assert_eq!(registry.get(&Detection::newyork(FloatPrecision::Fp16)), Some(&"loaded"));
    }

    #[test]
    fn the_cache_tag_is_the_written_one_rather_than_whatever_serialization_produces() {
        // Pinned here so that renaming a field is a failing test rather than a silent invalidation of every cached
        // result on every user's disk.
        assert_eq!(Detection::newyork(FloatPrecision::Fp32).cache_tag(), "dt-newyork-fp32");
        assert_eq!(Detection::newyork(FloatPrecision::Fp16).cache_tag(), "dt-newyork-fp16");
        assert_eq!(
            Detection::losangeles(FloatPrecision::Fp16, Point::new(120.5, 64.25)).cache_tag(),
            "dt-losangeles-fp16-p120.50,64.25"
        );
    }

    #[test]
    fn a_point_off_the_photograph_keeps_its_sign_in_the_tag() {
        // A point left of or above the photograph is a legitimate operation (it selects nothing), and its sign is
        // written as is: the `-` after `p` is the coordinate's, not a fifth segment. Pinned so that the format of a
        // tag that is only ever an identity and a log field cannot change unnoticed.
        assert_eq!(
            Detection::losangeles(FloatPrecision::Fp32, Point::new(-1.0, 5.0)).cache_tag(),
            "dt-losangeles-fp32-p-1.00,5.00"
        );
        assert_eq!(
            Detection::losangeles(FloatPrecision::Fp32, Point::new(3.0, -0.5)).cache_tag(),
            "dt-losangeles-fp32-p3.00,-0.50"
        );
        assert_ne!(
            Detection::losangeles(FloatPrecision::Fp32, Point::new(-1.0, 5.0)),
            Detection::losangeles(FloatPrecision::Fp32, Point::new(1.0, 5.0))
        );
    }

    #[test]
    fn a_face_detection_tag_carries_no_parameter_segment_and_no_tag_is_spelled_like_an_artifact() {
        for detection in every_newyork() {
            let tag = detection.cache_tag();

            assert_eq!(tag.split('-').count(), 3, "{tag} carries more than the family, codename and precision");
        }

        for tag in every_newyork()
            .iter()
            .map(|d| d.cache_tag())
            .chain(every_losangeles().iter().map(|d| d.cache_tag()))
        {
            assert!(!tag.contains('_'), "{tag} is spelled the way an artifact name is");
        }
    }

    #[test]
    fn a_display_name_is_the_variant_and_the_precision() {
        assert_eq!(Detection::newyork(FloatPrecision::Fp32).display_name(), "New York (FP32)");
        assert_eq!(Detection::newyork(FloatPrecision::Fp16).display_name(), "New York (FP16)");
        assert_eq!(
            Detection::losangeles(FloatPrecision::Fp16, Point::new(1.0, 2.0)).display_name(),
            "Los Angeles (FP16)"
        );
    }

    #[test]
    fn what_a_face_detection_produces_is_a_set_of_faces_rather_than_an_image() {
        let found: DetectionOutput = Faces::new([face_at(10.0, 20.0, 110.0, 140.0)]);
        assert_eq!(found.len(), 1);

        let none: DetectionOutput = Faces::empty();
        assert!(none.is_empty(), "an image with no face produced something other than an empty set");
    }

    #[test]
    fn both_instantiations_round_trip_through_their_serialized_form() {
        for detection in every_newyork() {
            let json = serde_json::to_string(&detection).expect("serializes");
            let back: Detection<Faces> = serde_json::from_str(&json).expect("deserializes");

            assert_eq!(back, detection, "{json}");
            assert_eq!(back.cache_tag(), detection.cache_tag(), "{json}");
        }

        for selection in every_losangeles() {
            let json = serde_json::to_string(&selection).expect("serializes");
            let back: Detection<Silhouette> = serde_json::from_str(&json).expect("deserializes");

            assert_eq!(back, selection, "{json}");
            assert_eq!(back.point(), selection.point(), "{json}");
        }
    }

    #[test]
    fn the_serialized_form_names_its_variant_and_a_face_detection_writes_no_point() {
        // Tagged by name so that adding a family or a variant later cannot invalidate anything already persisted, and
        // New York's form is byte for byte the one published before Los Angeles existed.
        assert_eq!(
            serde_json::to_string(&Detection::newyork(FloatPrecision::Fp32)).expect("serializes"),
            r#"{"variant":{"codename":"newyork","precision":"fp32"}}"#
        );
        assert_eq!(
            serde_json::to_string(&Detection::losangeles(FloatPrecision::Fp16, Point::new(1.5, 2.0))).expect("ok"),
            r#"{"variant":{"codename":"losangeles","precision":"fp16"},"point":{"x":1.5,"y":2.0}}"#
        );
    }

    #[test]
    fn a_serialized_pairing_neither_instantiation_holds_is_refused() {
        // INT8, which neither model is published at.
        assert!(
            serde_json::from_str::<Detection<Faces>>(r#"{"variant":{"codename":"newyork","precision":"int8"}}"#)
                .is_err()
        );

        // Los Angeles is not a face detector, and a selection is nothing without its point.
        let losangeles = r#"{"variant":{"codename":"losangeles","precision":"fp32"},"point":{"x":1.0,"y":2.0}}"#;
        assert!(serde_json::from_str::<Detection<Faces>>(losangeles).is_err());
        assert!(
            serde_json::from_str::<Detection<Silhouette>>(
                r#"{"variant":{"codename":"losangeles","precision":"fp32"}}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<Detection<Silhouette>>(r#"{"variant":{"codename":"newyork","precision":"fp32"}}"#)
                .is_err()
        );
    }
}
