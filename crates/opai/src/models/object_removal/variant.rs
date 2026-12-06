//! What can be asked for in the object removal family: the row and the enum that names it at a precision.

use serde::{Deserialize, Serialize};

use super::super::catalogue::MASK_PARAMETER;
use super::super::precision::{FloatPrecision, Precision};
use super::super::simple::SimpleVariant;

use super::{abudhabi, dubai};

use rust_sak::ai::Tuning;

/// Dubai, the Big-LaMa inpainter.
pub(crate) const DUBAI: SimpleVariant =
    SimpleVariant { codename: "dubai", label: "Dubai", parameters: &MASK_PARAMETER };

/// Abu Dhabi, the MAT inpainter.
pub(crate) const ABU_DHABI: SimpleVariant =
    SimpleVariant { codename: "abudhabi", label: "Abu Dhabi", parameters: &MASK_PARAMETER };

/// Every object removal row, in the order a chooser should offer them. Read by the catalogue.
///
/// Dubai first, so it is the default where the user has chosen nothing: it is about as fast again on the GPU, and it
/// did not invent text where Abu Dhabi did (`object-removal-7-abu-dhabi`, design.md, Non-Goals).
pub(crate) const ALL: [SimpleVariant; 2] = [DUBAI, ABU_DHABI];

/// Which object removal model an operation runs, and at which precision.
///
/// The precision travels **inside** the variant: both models ship FP32 and FP16 and nothing else, so `or_dubai_int8` is
/// not a request this refuses — it does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "codename", content = "precision", rename_all = "lowercase")]
pub enum ObjectRemovalVariant {
    /// Dubai.
    Dubai(FloatPrecision),
    /// Abu Dhabi.
    AbuDhabi(FloatPrecision),
}

impl ObjectRemovalVariant {
    /// The precision this variant was asked for, widened to the common currency artifact names are composed from.
    pub fn precision(self) -> Precision {
        match self {
            Self::Dubai(precision) | Self::AbuDhabi(precision) => precision.into(),
        }
    }

    /// The execution-provider tuning measured for this variant.
    pub(crate) fn profile(self) -> Tuning {
        match self {
            Self::Dubai(precision) => dubai::profile(precision.into()),
            Self::AbuDhabi(precision) => abudhabi::profile(precision.into()),
        }
    }

    /// Every model at `precision`, in [`ALL`]'s order.
    pub(crate) const fn all(precision: FloatPrecision) -> [Self; 2] {
        [Self::Dubai(precision), Self::AbuDhabi(precision)]
    }

    /// The variant this family publishes under `codename` at `precision`, or `None` where it publishes none.
    pub fn from_codename(codename: &str, precision: Precision) -> Option<Self> {
        let precision = FloatPrecision::narrow(precision)?;

        Self::all(precision).into_iter().find(|variant| variant.codename() == codename)
    }

    /// The row backing this variant.
    pub(crate) const fn row(self) -> SimpleVariant {
        match self {
            Self::Dubai(_) => DUBAI,
            Self::AbuDhabi(_) => ABU_DHABI,
        }
    }

    /// The display text a user sees for this variant, with no precision appended.
    pub(crate) const fn label(self) -> &'static str {
        self.row().label
    }

    /// The developer-facing identifier this variant's artifact name is composed from.
    pub(crate) const fn codename(self) -> &'static str {
        self.row().codename
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use rust_sak::ai::CoreMlComputeUnits;

    use super::*;

    /// Every variant and precision pairing this family publishes.
    pub(crate) fn every_variant() -> Vec<ObjectRemovalVariant> {
        FloatPrecision::ALL.into_iter().flat_map(ObjectRemovalVariant::all).collect()
    }

    #[test]
    fn the_family_publishes_dubai_then_abu_dhabi_at_both_float_precisions_and_at_no_other() {
        assert_eq!(ALL.map(|row| (row.codename, row.label)), [("dubai", "Dubai"), ("abudhabi", "Abu Dhabi")]);
        assert_eq!(every_variant().len(), 4);

        for variant in every_variant() {
            assert!(ALL.contains(&variant.row()), "{variant:?}");
            assert_ne!(variant.precision(), Precision::Int8, "{variant:?}");
        }
    }

    #[test]
    fn neither_model_can_be_named_at_int8() {
        assert_eq!(ObjectRemovalVariant::from_codename("dubai", Precision::Int8), None);
        assert_eq!(ObjectRemovalVariant::from_codename("abudhabi", Precision::Int8), None);
        assert_eq!(ObjectRemovalVariant::from_codename("athens", Precision::Fp32), None);
    }

    #[test]
    fn abu_dhabi_is_stored_under_its_one_word_codename() {
        let stored = serde_json::to_string(&ObjectRemovalVariant::AbuDhabi(FloatPrecision::Fp16)).expect("serializes");

        assert_eq!(stored, r#"{"codename":"abudhabi","precision":"fp16"}"#);
    }

    #[test]
    fn every_published_row_is_reachable_from_its_codename() {
        for variant in every_variant() {
            assert_eq!(ObjectRemovalVariant::from_codename(variant.codename(), variant.precision()), Some(variant));
        }
    }

    #[test]
    fn every_profile_keeps_coreml_off_the_neural_engine() {
        // Measured in each model's export task 1.5 (see its `profile`). Dubai: FP16 on `ALL` reached 4.7/255 over the
        // masked area against FP32, where `CPUAndGPU` is 0.63/255 — dropping this ships a visibly worse FP16 removal.
        // Abu Dhabi: FP16 on `ALL` ran at 272 ms against 116 ms on `CPUAndGPU` — dropping this makes every removal on
        // a Mac more than twice as slow. FP32 runs no faster on `ALL` for either.
        for variant in every_variant() {
            let profile = variant.profile();

            assert_eq!(profile.coreml_compute_units, CoreMlComputeUnits::CpuAndGpu, "{variant:?}");
            assert_eq!(profile.coreml_specialization, Tuning::default().coreml_specialization, "{variant:?}");
        }
    }
}
