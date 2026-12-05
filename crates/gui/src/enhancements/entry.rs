//! One enhancement on an image's list: what the user controls about it, as `opai` types, and the [`Operation`] built
//! from that. `gui_tauri`'s `newOperation` and the info line of `EnhancementRow.tsx`, re-derived.
//!
//! The entry holds the model and the amount rather than the built [`Operation`], because an operation exposes no
//! getters for its values: the row's info line and the later option controls would have to recover what the entry can
//! simply hold. The operation is built on demand through `opai`'s own seam, [`VariantEntry::published`] and
//! [`VariantEntry::build`], so this crate never matches on a family to construct a model.

use opai::{
    Bias, BuildError, Family, Operation, ParameterKind, ParameterValues, Scale, Strength, Subject, VariantEntry,
};
use rust_i18n::t;

use crate::i18n::t_plural_with_in;
use crate::images::ImageRecord;
use crate::settings::Settings;
use crate::settings::enhancements::{ModelChoice, Quality, model_options, resolved};

/// The one amount a family's enhancement carries, if any: the value its control sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    /// Colorization and face recovery: the model alone.
    None,
    /// Upscale's factor.
    Scale(Scale),
    /// Denoise's and sharpen's strength.
    Strength(Strength),
    /// Light adjustment's and colour balance's bias.
    Bias(Bias),
}

impl Amount {
    /// The amount a variant publishing `parameters` starts at, read off the first range it publishes under one of the
    /// three names an amount is carried under. [`Amount::None`] for a variant that publishes none of them.
    fn published(parameters: &[opai::ParameterEntry]) -> Self {
        parameters
            .iter()
            .find_map(|parameter| {
                let ParameterKind::Range { default, .. } = parameter.kind else { return None };
                match parameter.name {
                    Scale::NAME => Some(Self::Scale(Scale::clamped(default))),
                    Strength::NAME => Some(Self::Strength(Strength::clamped(default))),
                    Bias::NAME => Some(Self::Bias(Bias::clamped(default))),
                    _ => None,
                }
            })
            .unwrap_or(Self::None)
    }

    /// This amount brought inside the range `variant` publishes for it. An amount the variant publishes no range for
    /// is only bounded by its own type, which is what every variant's range is today.
    fn within(self, variant: &VariantEntry) -> Self {
        let bounded = |name: &str, value: f64| match published_range(variant, name) {
            Some((min, max)) => value.clamp(min, max),
            None => value,
        };
        match self {
            Self::None => Self::None,
            Self::Scale(scale) => Self::Scale(Scale::clamped(bounded(Scale::NAME, scale.get()))),
            Self::Strength(strength) => Self::Strength(Strength::clamped(bounded(Strength::NAME, strength.get()))),
            Self::Bias(bias) => Self::Bias(Bias::clamped(bounded(Bias::NAME, bias.get()))),
        }
    }

    /// `values` carrying this amount.
    fn apply(self, values: ParameterValues) -> ParameterValues {
        match self {
            Self::None => values,
            Self::Scale(scale) => values.with_scale(scale),
            Self::Strength(strength) => values.with_strength(strength),
            Self::Bias(bias) => values.with_bias(bias),
        }
    }
}

/// The `min..=max` that `variant` publishes for the parameter called `name`, or `None` where it publishes no range
/// under that name. `gui_tauri`'s `publishedRange`: the selected model's own bounds, never the family's.
pub fn published_range(variant: &VariantEntry, name: &str) -> Option<(f64, f64)> {
    variant.parameters.iter().find_map(|parameter| match parameter.kind {
        ParameterKind::Range { min, max, .. } if parameter.name == name => Some((min, max)),
        _ => None,
    })
}

/// One enhancement on an image's list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Enhancement {
    pub family: Family,
    /// The model and precision it runs, which it carries: a later change of the Settings default does not change it.
    pub model: ModelChoice,
    pub amount: Amount,
}

impl Enhancement {
    /// The operation this enhancement runs, built through the catalogue's seam.
    ///
    /// A face recovery builds with no faces, which is all it can carry until its faces are detected.
    ///
    /// # Errors
    ///
    /// The catalogue's refusal: a model the family does not publish, or a precision the model is not published at.
    /// A family whose run is not an enhancement (detection) is refused as an unknown model.
    pub fn operation(&self) -> Result<Operation, BuildError> {
        let variant = VariantEntry::published(self.family, self.model.codename)?;
        match variant.build(self.model.precision, &self.amount.apply(ParameterValues::new()))? {
            Subject::Enhancement(operation) => Ok(operation),
            Subject::Analysis(_) => {
                Err(BuildError::UnknownModel { family: self.family, codename: self.model.codename.to_string() })
            }
        }
    }

    /// This enhancement switched to `model`, keeping its amount: `gui_tauri`'s `withModel`, which keeps the
    /// parameters. The amount is brought inside the range the new model publishes, so a model with a narrower range
    /// than the one it replaces still builds. Every variant of a family publishes the same range today, so in practice
    /// the amount is kept as it is.
    #[must_use]
    pub fn with_model(self, model: ModelChoice) -> Self {
        let amount = match VariantEntry::published(self.family, model.codename) {
            Ok(variant) => self.amount.within(variant),
            Err(_) => self.amount,
        };
        Self { model, amount, ..self }
    }

    /// This upscale set to `scale`, brought inside the range its model publishes and quantized as [`Scale::clamped`]
    /// does. An enhancement that carries no scale is returned unchanged.
    #[must_use]
    pub fn with_scale(self, scale: f64) -> Self {
        let Amount::Scale(_) = self.amount else { return self };
        // A NaN is left to `Scale::clamped`, which bounds it to the factor that changes an image least.
        let bounded = self.scale_range().filter(|_| !scale.is_nan()).map_or(scale, |(min, max)| scale.clamp(min, max));
        Self { amount: Amount::Scale(Scale::clamped(bounded)), ..self }
    }

    /// The `min..=max` its model publishes for its scale: the Scale control's bounds. `None` for an enhancement whose
    /// model publishes no scale.
    pub fn scale_range(&self) -> Option<(f64, f64)> {
        let variant = VariantEntry::published(self.family, self.model.codename).ok()?;
        published_range(variant, Scale::NAME)
    }

    /// The `min..=max` its model publishes for the amount it carries as a bias or a strength: the amount control's
    /// bounds, in `opai`'s unit values. `None` for an enhancement that carries neither, or whose model publishes no range
    /// for it.
    pub fn amount_range(&self) -> Option<(f64, f64)> {
        let name = match self.amount {
            Amount::Bias(_) => Bias::NAME,
            Amount::Strength(_) => Strength::NAME,
            Amount::None | Amount::Scale(_) => return None,
        };
        let variant = VariantEntry::published(self.family, self.model.codename).ok()?;
        published_range(variant, name)
    }

    /// This enhancement's bias or strength set to `unit`, brought inside the range its model publishes and quantized as
    /// [`Bias::clamped`] or [`Strength::clamped`] does. An enhancement that carries neither is returned unchanged.
    #[must_use]
    pub fn with_amount(self, unit: f64) -> Self {
        // A NaN is left to the type's own `clamped`, as `with_scale` leaves it.
        let bounded = self.amount_range().filter(|_| !unit.is_nan()).map_or(unit, |(min, max)| unit.clamp(min, max));
        let amount = match self.amount {
            Amount::Bias(_) => Amount::Bias(Bias::clamped(bounded)),
            Amount::Strength(_) => Amount::Strength(Strength::clamped(bounded)),
            Amount::None | Amount::Scale(_) => return self,
        };
        Self { amount, ..self }
    }

    /// The info line a row draws under the name, in the window's language: `Kyoto, 2x, HD`. `faces` is a face
    /// recovery's `(found, chosen)` once its image's faces are known, which the line counts: `Athens, 1/2 Faces, HD`.
    /// The model's name as the catalogue labels it ("São Paulo", not "Saopaulo"), never translated.
    pub fn model_name(&self) -> &'static str {
        model_options(self.family)
            .into_iter()
            .find(|option| option.choice == self.model)
            .map_or(self.model.codename, |option| option.model)
    }

    pub fn info(&self, faces: Option<(usize, usize)>) -> String {
        self.info_in(&rust_i18n::locale(), faces)
    }

    /// [`Self::info`] in `locale`.
    ///
    /// The model's name is the catalogue's label, never composed from the codename ("São Paulo", not "Saopaulo"). The
    /// quality is its tier, as the Settings page names it, or the precision's own spelling where no tier names it.
    ///
    /// The faces read `2 Faces` while every face found is chosen and `1/2 Faces` otherwise, both plurals chosen by the
    /// total as `gui_tauri`'s `infoFaces` does. Until the faces are known the line names the model alone.
    pub(crate) fn info_in(&self, locale: &str, faces: Option<(usize, usize)>) -> String {
        let option = model_options(self.family).into_iter().find(|option| option.choice == self.model);
        let name = option.as_ref().map_or(self.model.codename, |option| option.model);
        let quality = match option.and_then(|option| option.quality) {
            Some(Quality::Tier(key)) => t!(key, locale = locale).to_string(),
            Some(Quality::Precision(precision)) => precision.as_str().to_string(),
            None => self.model.precision.as_str().to_string(),
        };

        let intensity = |value: f64| {
            t!("enhancements.info", locale = locale, name = name, intensity = percent(value), quality = quality)
        };
        match self.amount {
            Amount::None => match faces {
                Some((found, chosen)) => {
                    let faces = if chosen == found {
                        t_plural_with_in(locale, "enhancements.faces", found, &[])
                    } else {
                        t_plural_with_in(
                            locale,
                            "enhancements.faces_partial",
                            found,
                            &[("enabled", &chosen.to_string())],
                        )
                    };
                    t!("enhancements.infoFaces", locale = locale, name = name, faces = faces, quality = quality)
                }
                None => t!("enhancements.infoModel", locale = locale, name = name, quality = quality),
            },
            Amount::Scale(scale) => {
                t!(
                    "enhancements.infoScale",
                    locale = locale,
                    name = name,
                    scale = scale_text(scale),
                    quality = quality
                )
            }
            Amount::Strength(strength) => intensity(strength.get()),
            Amount::Bias(bias) => intensity(bias.get()),
        }
        .to_string()
    }
}

/// A fraction as a whole percent, keeping a negative bias's sign: 0.5 is `50`. The info line and the amount control
/// both read an amount this way, so the two show the same number.
pub fn percent(value: f64) -> i64 {
    (value * 100.0).round() as i64
}

/// A scale to at most three decimals, with no trailing zeros: `2`, `1.5`. The info line and the Scale field both
/// write a scale this way, so the two read the same.
pub fn scale_text(scale: Scale) -> String {
    let text = format!("{:.3}", scale.get());
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The enhancement `family` arrives with when added from the menu to `record`: the model chosen in `settings` or the
/// catalogue's first, and the amount the catalogue publishes as its starting value. An upscale starts at
/// [`opai::suggested_scale`] for the image's dimensions, or the catalogue's default where it suggests none or the
/// dimensions are unknown.
///
/// `None` only where the catalogue publishes no model for `family`.
pub fn new_enhancement(family: Family, record: &ImageRecord, settings: &Settings) -> Option<Enhancement> {
    let model = resolved(&settings.models, family)?;
    let variant = VariantEntry::published(family, model.codename).ok()?;
    let amount = match Amount::published(variant.parameters) {
        Amount::Scale(default) => Amount::Scale(
            record
                .dimensions
                .and_then(|(width, height)| opai::suggested_scale(width, height))
                .unwrap_or(default),
        ),
        amount => amount,
    };
    Some(Enhancement { family, model, amount })
}

#[cfg(test)]
mod tests {
    use opai::{Bias, BuildError, Family, Precision, Scale, Strength};

    use super::{Amount, Enhancement, new_enhancement};
    use crate::images::test_record;
    use crate::settings::Settings;
    use crate::settings::enhancements::{ModelChoice, default_model};

    fn added(family: Family) -> Enhancement {
        new_enhancement(family, &test_record("/photos/a.jpg", 1600, 1200), &Settings::default()).unwrap()
    }

    /// The catalogue's own spelling of `codename` at `precision` for `family`.
    fn model(family: Family, codename: &str, precision: Precision) -> ModelChoice {
        let codename = opai::VariantEntry::published(family, codename).unwrap().codename;
        ModelChoice { codename, precision }
    }

    #[test]
    fn every_familys_default_entry_builds_into_an_operation() {
        for family in Family::APPLY_ORDER {
            let operation = added(family).operation().unwrap_or_else(|error| panic!("{family:?}: {error}"));
            assert_eq!(operation.family(), family);
        }
    }

    #[test]
    fn an_unpublished_codename_or_precision_is_refused() {
        let unknown = Enhancement {
            model: ModelChoice { codename: "abacus", ..added(Family::Sharpen).model },
            ..added(Family::Sharpen)
        };
        assert!(matches!(unknown.operation(), Err(BuildError::UnknownModel { .. })));

        // Another family's codename is refused as firmly.
        let foreign = Enhancement { model: model(Family::Upscale, "tokyo", Precision::Fp32), ..added(Family::Sharpen) };
        assert!(matches!(foreign.operation(), Err(BuildError::UnknownModel { .. })));

        // Osaka has no FP32 build.
        let osaka = Enhancement { model: model(Family::Upscale, "osaka", Precision::Fp32), ..added(Family::Upscale) };
        assert!(matches!(osaka.operation(), Err(BuildError::UnpublishedPrecision { .. })));
    }

    #[test]
    fn biases_start_at_50_percent_and_strengths_at_100_percent() {
        for family in [Family::LightAdjustment, Family::ColorBalance] {
            assert_eq!(added(family).amount, Amount::Bias(Bias::clamped(0.5)), "{family:?}");
        }
        for family in [Family::Denoise, Family::Sharpen] {
            assert_eq!(added(family).amount, Amount::Strength(Strength::clamped(1.0)), "{family:?}");
        }
        for family in [Family::Colorization, Family::FaceRecovery] {
            assert_eq!(added(family).amount, Amount::None, "{family:?}");
        }
    }

    #[test]
    fn colorization_arrives_with_delhi_or_the_chosen_default() {
        assert_eq!(added(Family::Colorization).model.codename, "delhi");

        let mut settings = Settings::default();
        let mumbai = model(Family::Colorization, "mumbai", Precision::Fp16);
        settings.models.set(Family::Colorization, Some(mumbai));
        let chosen = new_enhancement(Family::Colorization, &test_record("/a.jpg", 4, 3), &settings).unwrap();
        assert_eq!(chosen.model, mumbai);

        // Every other family falls back to the catalogue's first model too.
        for family in Family::APPLY_ORDER {
            assert_eq!(Some(added(family).model), default_model(family));
        }
    }

    #[test]
    fn a_smaller_image_starts_its_upscale_at_a_larger_scale() {
        let scale = |width, height| {
            let record = test_record("/a.jpg", width, height);
            match new_enhancement(Family::Upscale, &record, &Settings::default()).unwrap().amount {
                Amount::Scale(scale) => scale.get(),
                other => panic!("an upscale carries {other:?}"),
            }
        };
        assert_eq!(scale(800, 600), 4.0);
        assert_eq!(scale(1600, 1200), 2.0);
        assert_eq!(scale(6000, 4000), Scale::MIN, "a large image is not enlarged");

        let mut unknown = test_record("/a.jpg", 4, 3);
        unknown.dimensions = None;
        let amount = new_enhancement(Family::Upscale, &unknown, &Settings::default()).unwrap().amount;
        assert_eq!(amount, Amount::Scale(Scale::clamped(Scale::MIN)), "an unmeasured image is not enlarged");
    }

    // ── The info line ───────────────────────────────────────────────────────────────────────────────────────────────

    fn info(family: Family, codename: &str, precision: Precision, amount: Amount) -> String {
        Enhancement { family, model: model(family, codename, precision), amount }.info_in("en", None)
    }

    #[test]
    fn the_info_line_names_the_model_the_amount_and_the_quality() {
        let hd = Precision::Fp32;
        assert_eq!(info(Family::Upscale, "kyoto", hd, Amount::Scale(Scale::clamped(2.0))), "Kyoto, 2x, HD");
        assert_eq!(info(Family::Upscale, "kyoto", hd, Amount::Scale(Scale::clamped(1.5))), "Kyoto, 1.5x, HD");
        assert_eq!(
            info(Family::Denoise, "gothenburg", hd, Amount::Strength(Strength::clamped(1.0))),
            "Gothenburg, 100%, HD"
        );
        assert_eq!(
            info(Family::Sharpen, "moscow", hd, Amount::Strength(Strength::clamped(2.5))),
            "Moscow, 250%, HD"
        );
        assert_eq!(info(Family::LightAdjustment, "paris", hd, Amount::Bias(Bias::clamped(0.5))), "Paris, 50%, HD");
        assert_eq!(
            info(Family::ColorBalance, "saopaulo", hd, Amount::Bias(Bias::clamped(0.5))),
            "São Paulo, 50%, HD"
        );
        assert_eq!(info(Family::ColorBalance, "rio", hd, Amount::Bias(Bias::clamped(-0.25))), "Rio, -25%, HD");
        assert_eq!(info(Family::Colorization, "delhi", hd, Amount::None), "Delhi, HD");
        assert_eq!(info(Family::FaceRecovery, "athens", hd, Amount::None), "Athens, HD");
    }

    #[test]
    fn a_face_recovery_counts_its_faces_once_they_are_known() {
        let athens = |faces| added(Family::FaceRecovery).info_in("en", faces);
        assert_eq!(athens(None), "Athens, HD");
        assert_eq!(athens(Some((2, 2))), "Athens, 2 Faces, HD");
        assert_eq!(athens(Some((2, 1))), "Athens, 1/2 Faces, HD");
        assert_eq!(athens(Some((2, 0))), "Athens, 0/2 Faces, HD");
        assert_eq!(athens(Some((1, 1))), "Athens, 1 Face, HD");
        assert_eq!(athens(Some((0, 0))), "Athens, 0 Faces, HD", "a photograph with nobody in it");
        // The plural is the total's: Russian's `one` at 21, whatever is chosen.
        assert_eq!(added(Family::FaceRecovery).info_in("ru", Some((21, 3))), "Athens, 3/21 лицо, HD");
    }

    #[test]
    fn an_sd_choice_reads_sd() {
        assert_eq!(info(Family::Colorization, "delhi", Precision::Fp16, Amount::None), "Delhi, SD");
        // Osaka's second precision is int8, and it is its SD.
        assert_eq!(
            info(Family::Upscale, "osaka", Precision::Int8, Amount::Scale(Scale::clamped(4.0))),
            "Osaka, 4x, SD"
        );
    }

    // ── Editing ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn kyoto(scale: f64) -> Enhancement {
        Enhancement {
            family: Family::Upscale,
            model: model(Family::Upscale, "kyoto", Precision::Fp32),
            amount: Amount::Scale(Scale::clamped(scale)),
        }
    }

    fn scale_of(enhancement: Enhancement) -> f64 {
        match enhancement.amount {
            Amount::Scale(scale) => scale.get(),
            other => panic!("an upscale carries {other:?}"),
        }
    }

    #[test]
    fn switching_the_model_keeps_the_amount_and_the_line_follows() {
        let tokyo_sd = model(Family::Upscale, "tokyo", Precision::Fp16);
        let switched = kyoto(4.0).with_model(tokyo_sd);
        assert_eq!(switched.model, tokyo_sd);
        assert_eq!(scale_of(switched), 4.0);
        assert_eq!(switched.info_in("en", None), "Tokyo, 4x, SD");
        switched.operation().expect("the switched upscale builds");

        let denoise = Enhancement {
            family: Family::Denoise,
            model: model(Family::Denoise, "stockholm", Precision::Fp32),
            amount: Amount::Strength(Strength::clamped(2.5)),
        };
        let gothenburg = model(Family::Denoise, "gothenburg", Precision::Fp16);
        let switched = denoise.with_model(gothenburg);
        assert_eq!(switched.amount, Amount::Strength(Strength::clamped(2.5)));
        assert_eq!(switched.info_in("en", None), "Gothenburg, 250%, SD");
    }

    #[test]
    fn a_scale_is_brought_inside_the_published_range() {
        assert_eq!(kyoto(2.0).scale_range(), Some((Scale::MIN, Scale::MAX)));
        assert_eq!(scale_of(kyoto(2.0).with_scale(12.0)), 8.0);
        assert_eq!(scale_of(kyoto(2.0).with_scale(1.5)), 1.5);
        assert_eq!(scale_of(kyoto(2.0).with_scale(0.2)), 1.0);
        assert_eq!(scale_of(kyoto(2.0).with_scale(f64::NAN)), Scale::MIN);
        assert_eq!(kyoto(2.0).with_scale(1.5).info_in("en", None), "Kyoto, 1.5x, HD");
        assert_eq!(kyoto(2.0).with_scale(12.0).info_in("en", None), "Kyoto, 8x, HD");
    }

    #[test]
    fn an_enhancement_without_a_scale_ignores_one() {
        let colorization = added(Family::Colorization);
        assert_eq!(colorization.with_scale(4.0), colorization);
        assert_eq!(colorization.scale_range(), None);
    }

    fn amount_of(enhancement: Enhancement) -> f64 {
        match enhancement.amount {
            Amount::Bias(bias) => bias.get(),
            Amount::Strength(strength) => strength.get(),
            other => panic!("the entry carries {other:?}"),
        }
    }

    #[test]
    fn a_bias_and_a_strength_are_bounded_by_the_published_range() {
        assert_eq!(added(Family::LightAdjustment).amount_range(), Some((-1.0, 1.0)));
        assert_eq!(added(Family::ColorBalance).amount_range(), Some((-1.0, 1.0)));
        assert_eq!(added(Family::Denoise).amount_range(), Some((0.0, 3.0)));
        assert_eq!(added(Family::Sharpen).amount_range(), Some((0.0, 3.0)));

        let light = added(Family::LightAdjustment).with_amount(0.25);
        assert_eq!(amount_of(light), 0.25);
        assert_eq!(light.info_in("en", None), "Paris, 25%, HD");
        assert_eq!(amount_of(light.with_amount(-2.0)), -1.0);
        assert_eq!(amount_of(added(Family::Sharpen).with_amount(4.0)), 3.0);
        assert_eq!(amount_of(added(Family::Denoise).with_amount(-0.2)), 0.0);
        assert_eq!(amount_of(added(Family::Denoise).with_amount(f64::NAN)), Strength::MIN);
    }

    #[test]
    fn an_enhancement_without_a_bias_or_strength_ignores_one() {
        for family in [Family::Upscale, Family::Colorization, Family::FaceRecovery] {
            let entry = added(family);
            assert_eq!(entry.with_amount(0.25), entry, "{family:?}");
            assert_eq!(entry.amount_range(), None, "{family:?}");
        }
    }

    #[test]
    fn switching_the_denoise_model_keeps_its_strength() {
        let stockholm = Enhancement {
            family: Family::Denoise,
            model: model(Family::Denoise, "stockholm", Precision::Fp32),
            amount: Amount::Strength(Strength::clamped(1.5)),
        };
        let malmo = stockholm.with_model(model(Family::Denoise, "malmo", Precision::Fp32));
        assert_eq!(amount_of(malmo), 1.5);
    }

    #[test]
    fn the_default_entries_read_as_the_reference_draws_them() {
        let lines: Vec<String> =
            Family::APPLY_ORDER.into_iter().map(|family| added(family).info_in("en", None)).collect();
        assert!(lines.iter().all(|line| line.ends_with(", HD")), "{lines:?}");
        assert_eq!(added(Family::Colorization).info_in("en", None), "Delhi, HD");
    }
}
