//! What can be asked for in the object removal family: the row and the enum that names it at a precision.

use serde::{Deserialize, Serialize};

use super::super::catalogue::MASK_PARAMETER;
use super::super::precision::{FloatPrecision, Precision};
use super::super::simple::SimpleVariant;

use super::dubai;

use rust_sak::ai::Tuning;

/// Dubai, the Big-LaMa inpainter.
pub(crate) const DUBAI: SimpleVariant =
    SimpleVariant { codename: "dubai", label: "Dubai", parameters: &MASK_PARAMETER };

/// Every object removal row, in the order a chooser should offer them. Read by the catalogue.
pub(crate) const ALL: [SimpleVariant; 1] = [DUBAI];

/// Which object removal model an operation runs, and at which precision.
///
/// The precision travels **inside** the variant: Dubai ships FP32 and FP16 and nothing else, so `or_dubai_int8` is not
/// a request this refuses — it does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "codename", content = "precision", rename_all = "lowercase")]
pub enum ObjectRemovalVariant {
    /// Dubai.
    Dubai(FloatPrecision),
}

impl ObjectRemovalVariant {
    /// The precision this variant was asked for, widened to the common currency artifact names are composed from.
    pub fn precision(self) -> Precision {
        match self {
            Self::Dubai(precision) => precision.into(),
        }
    }

    /// The execution-provider tuning measured for this variant.
    pub(crate) fn profile(self) -> Tuning {
        match self {
            Self::Dubai(precision) => dubai::profile(precision.into()),
        }
    }

    /// The variant this family publishes under `codename` at `precision`, or `None` where it publishes none.
    pub fn from_codename(codename: &str, precision: Precision) -> Option<Self> {
        let precision = FloatPrecision::narrow(precision)?;

        [Self::Dubai(precision)].into_iter().find(|variant| variant.codename() == codename)
    }

    /// The row backing this variant.
    pub(crate) const fn row(self) -> SimpleVariant {
        match self {
            Self::Dubai(_) => DUBAI,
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
    use super::*;

    /// Every variant and precision pairing this family publishes.
    pub(crate) fn every_variant() -> Vec<ObjectRemovalVariant> {
        FloatPrecision::ALL.into_iter().map(ObjectRemovalVariant::Dubai).collect()
    }

    #[test]
    fn the_family_publishes_dubai_at_both_float_precisions_and_at_no_other() {
        assert_eq!(ALL.len(), 1);
        assert_eq!(every_variant().len(), 2);

        for variant in every_variant() {
            assert_eq!((variant.label(), variant.codename()), ("Dubai", "dubai"));
            assert_ne!(variant.precision(), Precision::Int8, "{variant:?}");
        }
    }

    #[test]
    fn dubai_cannot_be_named_at_int8() {
        assert_eq!(ObjectRemovalVariant::from_codename("dubai", Precision::Int8), None);
        assert_eq!(ObjectRemovalVariant::from_codename("athens", Precision::Fp32), None);
    }

    #[test]
    fn every_published_row_is_reachable_from_its_codename() {
        for variant in every_variant() {
            assert_eq!(ObjectRemovalVariant::from_codename(variant.codename(), variant.precision()), Some(variant));
        }
    }
}
