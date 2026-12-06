//! Screen 17c, the Enhancements page: one table, one row per enhancement in apply order, each with the model it starts
//! with and whether Autopilot may suggest it.
//!
//! Also the two preferences the page edits, as [`Settings`] stores them: [`ModelChoices`] and [`AutopilotExcluded`].
//! No model vocabulary of this crate's own: every name, codename, precision and order comes from [`opai::catalogue`]
//! and [`Family::APPLY_ORDER`]. What is added here is how the GUI file spells a choice, the HD/SD tier labels, and each
//! enhancement's icon and name, which are presentation.

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::*;
use opai::{Family, Precision, VariantEntry, catalogue};
use rust_i18n::t;
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Settings;
use super::dialog::SettingsDialog;
use super::rows::{card, edit, switch};
use crate::assets::icon;
use crate::theme::ActiveAppTheme;
use crate::ui::{Select, SelectItem};

/// The enhancement families a user adds to an image's list, in apply order: [`Family::APPLY_ORDER`] without Object
/// Removal.
///
/// Object Removal is applied first, but this application presents it through the image's mask — its own row and its
/// own dialog — rather than as an entry a user adds from the menu, so it is not in this list and Autopilot never
/// suggests it. It still has a starting model: [`ModelChoices`] is indexed by [`Family::APPLY_ORDER`], and the
/// Enhancements page draws its row first, from [`PRESENTED`], with no Autopilot switch.
pub const ENHANCEMENT_ORDER: [Family; FAMILIES] = {
    assert!(
        matches!(Family::APPLY_ORDER[0], Family::ObjectRemoval),
        "the apply order must begin with Object Removal, which the enhancement list leaves out"
    );
    *Family::APPLY_ORDER.last_chunk().unwrap()
};

/// How many enhancement families there are: [`ENHANCEMENT_ORDER`]'s length.
const FAMILIES: usize = Family::APPLY_ORDER.len() - 1;

/// Where `family` sits in [`ENHANCEMENT_ORDER`], or `None` for detection and Object Removal, which are not in it:
/// its place in [`Family::APPLY_ORDER`], less Object Removal's at the front.
pub fn position(family: Family) -> Option<usize> {
    family.applied_at()?.checked_sub(1)
}

/// Whether Autopilot may ever suggest `family`: the families in [`ENHANCEMENT_ORDER`], never Object Removal, whose
/// pixels only the user can mark.
pub fn suggestable(family: Family) -> bool {
    position(family).is_some()
}

/// How many families have a starting model: [`Family::APPLY_ORDER`]'s length, Object Removal included.
const CHOOSABLE: usize = Family::APPLY_ORDER.len();

/// One model at one precision: what a family starts with when the user chose it.
///
/// The codename is borrowed from the catalogue's own [`VariantEntry`], and only [`ModelChoice::parse`] and the
/// catalogue walks below build one, so a choice cannot name a model or a precision the catalogue does not publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelChoice {
    pub codename: &'static str,
    pub precision: Precision,
}

impl ModelChoice {
    /// The model `variant` publishes at `precision`.
    fn of(variant: &'static VariantEntry, precision: Precision) -> Self {
        Self { codename: variant.codename, precision }
    }

    /// How the file spells it, `<codename>_<precision>`: `stockholm_fp32`.
    fn spelling(self) -> String {
        format!("{}_{}", self.codename, self.precision.as_str())
    }

    /// The choice `value` spells for `family`, or `None` unless the catalogue publishes that model for that family at
    /// that precision.
    ///
    /// Split at the **last** `_`: a precision is spelled with none, so that is always the boundary, whatever the
    /// codename holds.
    fn parse(family: Family, value: &str) -> Option<Self> {
        let (codename, precision) = value.rsplit_once('_')?;
        let variant = VariantEntry::published(family, codename).ok()?;
        let precision = variant.precisions.iter().copied().find(|published| published.as_str() == precision)?;
        Some(Self::of(variant, precision))
    }
}

/// The model each family starts with, where the user chose one: the seven enhancements and Object Removal. Indexed by
/// [`Family::APPLY_ORDER`] position ([`Family::applied_at`]); `None` is "never chosen", which reads as [`default_model`].
///
/// Stored as an object keyed by family, `{"denoise": "stockholm_fp32"}`, with only the chosen families written, and
/// left out of the file while none is. Read by [`lenient_models`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModelChoices([Option<ModelChoice>; CHOOSABLE]);

impl ModelChoices {
    /// What the user chose for `family`. `None` for a family never chosen, and for detection, which has no row.
    pub fn get(&self, family: Family) -> Option<ModelChoice> {
        family.applied_at().and_then(|index| self.0[index])
    }

    /// Records `choice` for `family`; `None` clears it. Detection is ignored.
    pub fn set(&mut self, family: Family, choice: Option<ModelChoice>) {
        if let Some(index) = family.applied_at() {
            self.0[index] = choice;
        }
    }

    /// Whether no family has a choice: the file then leaves the field out.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }
}

impl Serialize for ModelChoices {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let chosen: Vec<_> =
            Family::APPLY_ORDER.into_iter().filter_map(|family| Some((family, self.get(family)?))).collect();
        let mut map = serializer.serialize_map(Some(chosen.len()))?;
        for (family, choice) in chosen {
            map.serialize_entry(&family, &choice.spelling())?;
        }
        map.end()
    }
}

/// The family `value` names in `Family`'s spelling where `index` places it, or `None` for anything else: [`position`]
/// for an enhancement (not detection or Object Removal), [`Family::applied_at`] for a family with a starting model
/// (Object Removal included, detection not).
fn family_in(value: &serde_json::Value, index: fn(Family) -> Option<usize>) -> Option<Family> {
    Family::deserialize(value).ok().filter(|family| index(*family).is_some())
}

/// Reads the stored model choices, keeping an entry only where its key is a family with a starting model (the seven
/// enhancements and Object Removal) and its value a model
/// and precision the catalogue publishes for it. Anything else is dropped with a warning, which reads as that family's
/// default, and costs the file nothing more. A value that is not an object reads as no choice.
///
/// One check covers a model the library stopped publishing and a precision it stopped publishing a model at, so a
/// choice read here is one every later reader can use as it is.
pub(super) fn lenient_models<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ModelChoices, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut choices = ModelChoices::default();
    let Some(entries) = value.as_object() else {
        tracing::warn!(%value, "the model choices in the GUI settings are not an object; using the defaults");
        return Ok(choices);
    };

    for (key, stored) in entries {
        let family = family_in(&serde_json::Value::String(key.clone()), Family::applied_at);
        match (family, stored.as_str().and_then(|value| ModelChoice::parse(family?, value))) {
            (Some(family), Some(choice)) => choices.set(family, Some(choice)),
            _ => tracing::warn!(%key, %stored, "unknown model choice in the GUI settings; using the default"),
        }
    }
    Ok(choices)
}

/// The model `family` starts with while the user has chosen none: the catalogue's first variant at its first
/// precision, which the catalogue documents as the order a chooser offers them in. `None` only if the catalogue
/// publishes nothing for the family.
pub fn default_model(family: Family) -> Option<ModelChoice> {
    let variant = catalogue().iter().find(|entry| entry.family == family)?.variants.first()?;
    let precision = *variant.precisions.first()?;
    Some(ModelChoice { codename: variant.codename, precision })
}

/// The model `family` starts with: the one chosen in `choices`, or [`default_model`]. What the page shows, and what
/// a newly added enhancement starts with.
pub fn resolved(choices: &ModelChoices, family: Family) -> Option<ModelChoice> {
    choices.get(family).or_else(|| default_model(family))
}

/// The enhancement families the user switched Autopilot off for: a set over [`Family::APPLY_ORDER`] positions.
///
/// Exclusions rather than an allow-list, so a file that has none, and a family a later version adds, both read as
/// allowed with no repair step. Stored as a list in apply order, `["colorization", ...]`, whatever order they were
/// switched off in, and left out of the file while empty. Read by [`lenient_excluded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutopilotExcluded(u8);

const _: () = assert!(FAMILIES <= u8::BITS as usize, "the exclusions are a u8 over the families");

impl AutopilotExcluded {
    /// Whether Autopilot may not suggest `family`. Never true for detection, which is not an enhancement.
    pub fn contains(&self, family: Family) -> bool {
        position(family).is_some_and(|index| self.0 & (1 << index) != 0)
    }

    /// Switches Autopilot off for `family` (`excluded`) or back on. Detection is ignored.
    pub fn set(&mut self, family: Family, excluded: bool) {
        if let Some(index) = position(family) {
            if excluded {
                self.0 |= 1 << index;
            } else {
                self.0 &= !(1 << index);
            }
        }
    }

    /// The families excluded, in apply order.
    pub fn iter(&self) -> impl Iterator<Item = Family> + '_ {
        ENHANCEMENT_ORDER.into_iter().filter(|family| self.contains(*family))
    }

    /// Whether every family is allowed: the file then leaves the field out.
    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }
}

impl Serialize for AutopilotExcluded {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        for family in self.iter() {
            seq.serialize_element(&family)?;
        }
        seq.end()
    }
}

/// Reads the stored exclusions: a value that is not a list reads as every family allowed, with a warning, and an entry
/// that names no enhancement family (detection, a family since removed, anything else) is dropped with one. A family
/// listed twice is excluded once.
pub(super) fn lenient_excluded<'de, D: Deserializer<'de>>(deserializer: D) -> Result<AutopilotExcluded, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut excluded = AutopilotExcluded::default();
    let Some(entries) = value.as_array() else {
        tracing::warn!(%value, "the Autopilot exclusions in the GUI settings are not a list; allowing every enhancement");
        return Ok(excluded);
    };

    for entry in entries {
        match family_in(entry, position) {
            Some(family) => excluded.set(family, true),
            None => tracing::warn!(%entry, "unknown enhancement in the Autopilot exclusions; dropping it"),
        }
    }
    Ok(excluded)
}

/// One enhancement as this application presents it: its icon and its name. The sidebar's add menu,
/// the enhancement rows and the progress chip read it too.
#[derive(Debug, Clone, Copy)]
pub struct Enhancement {
    pub family: Family,
    /// The 16px icon, as an asset path.
    pub icon: &'static str,
    /// The catalogue key of its name.
    pub name: &'static str,
    /// The catalogue key of its short name, the progress chip's label.
    pub short_name: &'static str,
}

/// Every family as this application presents it, in apply order: Object Removal, then the seven enhancements. Detection
/// is not presented, so it is named nowhere here. The Enhancements page draws a row per entry.
pub const PRESENTED: [Enhancement; CHOOSABLE] = [
    Enhancement {
        family: Family::ObjectRemoval,
        icon: icon::ERASER,
        name: "enhancements.objectRemoval.name",
        short_name: "preview.progress.objectRemoval",
    },
    Enhancement {
        family: Family::Denoise,
        icon: icon::WAVES,
        name: "enhancements.denoise.name",
        short_name: "preview.progress.denoise",
    },
    Enhancement {
        family: Family::FaceRecovery,
        icon: icon::SCAN_FACE,
        name: "enhancements.faceRecovery.name",
        short_name: "preview.progress.faceRecovery",
    },
    Enhancement {
        family: Family::Colorization,
        icon: icon::PAINTBRUSH,
        name: "enhancements.colorization.name",
        short_name: "preview.progress.colorization",
    },
    Enhancement {
        family: Family::LightAdjustment,
        icon: icon::SUN,
        name: "enhancements.lightAdjustment.name",
        short_name: "preview.progress.lightAdjustment",
    },
    Enhancement {
        family: Family::ColorBalance,
        icon: icon::PALETTE,
        name: "enhancements.colorBalance.name",
        short_name: "preview.progress.colorBalance",
    },
    Enhancement {
        family: Family::Sharpen,
        icon: icon::TRIANGLE,
        name: "enhancements.sharpen.name",
        short_name: "preview.progress.sharpen",
    },
    Enhancement {
        family: Family::Upscale,
        icon: icon::MAXIMIZE_2,
        name: "enhancements.upscale.name",
        short_name: "preview.progress.upscale",
    },
];

/// Object Removal as this application presents it: [`PRESENTED`]'s first entry, and not in [`ENHANCEMENTS`], because it
/// is not an entry a user adds from the menu (see [`ENHANCEMENT_ORDER`]).
pub const OBJECT_REMOVAL: Enhancement = PRESENTED[0];

/// The seven enhancements, in apply order: [`PRESENTED`] without Object Removal.
pub const ENHANCEMENTS: [Enhancement; FAMILIES] = *PRESENTED.last_chunk().unwrap();

/// The presented entry of `family`, or `None` for one with no entry (Detection).
pub fn presented(family: Family) -> Option<&'static Enhancement> {
    let all: &'static [Enhancement] = &PRESENTED;
    all.iter().find(|enhancement| enhancement.family == family)
}

/// How an option's quality is named: by the tier its position has a name for, or by the precision's own spelling
/// where it has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// The catalogue key of a tier: `models.quality.hd` or `models.quality.md` ("SD"; the key and the text differ on
    /// purpose).
    Tier(&'static str),
    /// A third precision or later, which no tier names: shown as the library spells it, `int8`.
    Precision(Precision),
}

/// The tiers a chooser has a name for, in the order the catalogue publishes precisions.
const TIERS: [&str; 2] = ["models.quality.hd", "models.quality.md"];

/// The quality of `variant`'s precision at `index`, or `None` where it is published at one precision and a tier would
/// tell it apart from nothing. Read by position: the first is HD and the second SD, which gives Osaka's
/// `[Fp16, Int8]` HD and SD.
fn quality_at(variant: &VariantEntry, index: usize) -> Option<Quality> {
    if variant.precisions.len() < 2 {
        return None;
    }
    Some(match TIERS.get(index) {
        Some(tier) => Quality::Tier(tier),
        None => Quality::Precision(variant.precisions[index]),
    })
}

impl Quality {
    /// How it reads in `locale`: the tier's translated name ("HD", "SD") or the precision's own spelling.
    fn text_in(self, locale: &str) -> String {
        match self {
            Quality::Tier(key) => t!(key, locale = locale).to_string(),
            Quality::Precision(precision) => precision.as_str().to_string(),
        }
    }
}

/// What a row's info line names `model` by, in `locale`, from one catalogue lookup: the model's name as the catalogue
/// labels it ("São Paulo", not "Saopaulo"), never translated, or its codename where the catalogue no longer offers it;
/// and its quality, its tier as the Settings page names it ("HD", "SD"), or the precision's own spelling where no tier
/// names it.
pub fn described_in(family: Family, model: ModelChoice, locale: &str) -> (&'static str, String) {
    let option = model_options(family).into_iter().find(|option| option.choice == model);
    let name = option.as_ref().map_or(model.codename, |option| option.model);
    let quality = match option.and_then(|option| option.quality) {
        Some(quality) => quality.text_in(locale),
        None => model.precision.as_str().to_string(),
    };
    (name, quality)
}

/// One model at one precision, as the select offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelOption {
    pub choice: ModelChoice,
    /// The model's catalogue name, never composed from.
    pub model: &'static str,
    pub quality: Option<Quality>,
    /// Whether this is its model's first precision: where the select draws a rule between models.
    pub first: bool,
}

impl ModelOption {
    /// What it is called: `models.label` over the model's name and its quality, or the name alone where it has none.
    /// The name is the catalogue's and never translated; the tier and the composition are.
    pub fn label(&self) -> String {
        self.label_in(&rust_i18n::locale())
    }

    /// [`Self::label`] in `locale`.
    pub(crate) fn label_in(&self, locale: &str) -> String {
        let Some(quality) = self.quality else {
            return self.model.to_string();
        };
        let quality = quality.text_in(locale);
        t!("models.label", locale = locale, model = self.model, quality = quality).to_string()
    }
}

/// Everything `family` offers: each of its variants at each precision it is published at, in catalogue order.
pub fn model_options(family: Family) -> Vec<ModelOption> {
    catalogue()
        .iter()
        .filter(|entry| entry.family == family)
        .flat_map(|entry| entry.variants.iter())
        .flat_map(|variant| {
            variant.precisions.iter().enumerate().map(move |(index, &precision)| ModelOption {
                choice: ModelChoice::of(variant, precision),
                model: variant.label,
                quality: quality_at(variant, index),
                first: index == 0,
            })
        })
        .collect()
}

/// The model and Autopilot columns' fixed widths; the name takes the rest.
const MODEL_COLUMN: Pixels = px(180.0);
const AUTOPILOT_COLUMN: Pixels = px(72.0);
/// The header's height and a row's.
const HEADER_HEIGHT: Pixels = px(36.0);
const ROW_HEIGHT: Pixels = px(50.0);
/// The select's size: the full width of its 180px column, 32px high.
const SELECT_SIZE: Size<Pixels> = size(MODEL_COLUMN, px(32.0));

/// The table's three columns, shared by the header and every row so they cannot fall out of line, as a flex
/// row with a 16px gap and 16px horizontal padding.
fn columns(height: Pixels, name: impl IntoElement, model: impl IntoElement, autopilot: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .h(height)
        .child(div().flex().flex_1().min_w_0().child(name))
        .child(div().flex().flex_none().w(MODEL_COLUMN).child(model))
        .child(div().flex().flex_none().justify_end().w(AUTOPILOT_COLUMN).child(autopilot))
}

/// The page: the header and one row per enhancement, in one card.
pub fn body(draft: &Settings, dialog: &WeakEntity<SettingsDialog>, cx: &App) -> impl IntoElement {
    let header = columns(
        HEADER_HEIGHT,
        t!("settings.enhancements.columns.enhancement").to_string(),
        t!("settings.enhancements.columns.model").to_string(),
        t!("settings.enhancements.columns.autopilot").to_string(),
    )
    .text_xs()
    .font_weight(FontWeight::MEDIUM)
    .text_color(cx.app_theme().foreground_dim)
    .into_any_element();

    // In apply order: Object Removal first, because it runs first, then the seven. A row's index is its family's
    // place in that order.
    let rows = PRESENTED
        .iter()
        .enumerate()
        .map(|(index, enhancement)| row(index, enhancement, draft, dialog, cx));
    card(std::iter::once(header).chain(rows), cx)
}

/// One enhancement: its icon and name, the select of its default model, and its Autopilot switch. Object Removal's
/// Autopilot cell is empty: Autopilot never suggests it, because what it removes only the user can mark.
fn row(
    index: usize,
    enhancement: &Enhancement,
    draft: &Settings,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> AnyElement {
    let family = enhancement.family;
    let name = t!(enhancement.name).to_string();

    let label = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(10.0))
        .text_sm()
        .line_height(px(20.0))
        .child(
            Icon::default()
                .path(enhancement.icon)
                .size(px(16.0))
                .flex_none()
                .text_color(cx.theme().muted_foreground),
        )
        .child(div().min_w_0().truncate().child(name.clone()));

    // A rule between models, not between options: every model contributes one option per precision.
    let items = model_options(family)
        .into_iter()
        .enumerate()
        .map(|(position, option)| SelectItem {
            value: option.choice,
            label: option.label().into(),
            separator_before: position > 0 && option.first,
        })
        .collect();
    let select = Select::new(SharedString::from(format!("settings-model-{index}")), items)
        .selected(resolved(&draft.models, family))
        .label(name.clone())
        .size(SELECT_SIZE)
        .on_change({
            let dialog = dialog.clone();
            // Stored as chosen, the default included: whatever the user picked is kept.
            move |choice, _, cx| {
                let choice = *choice;
                edit(&dialog, cx, |draft| draft.models.set(family, Some(choice)));
            }
        });

    // Named for its family: seven switches that all announce "Autopilot" could not be told apart.
    let autopilot = suggestable(family).then(|| {
        let selector = format!("settings-autopilot-{index}");
        div().debug_selector(move || selector.clone()).child(
            switch(SharedString::from(format!("settings-autopilot-{index}")), cx)
                .checked(!draft.autopilot_excluded.contains(family))
                .label(t!("settings.enhancements.autopilotLabel", name = name).to_string())
                .on_change({
                    let dialog = dialog.clone();
                    move |allowed, _, cx| {
                        let excluded = !*allowed;
                        edit(&dialog, cx, |draft| draft.autopilot_excluded.set(family, excluded));
                    }
                }),
        )
    });

    columns(ROW_HEIGHT, label, select, autopilot.unwrap_or_else(div))
        .debug_selector(move || format!("settings-enhancement-{index}"))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use opai::{Family, Precision, VariantEntry, catalogue};

    use super::{
        AutopilotExcluded, ENHANCEMENT_ORDER, ENHANCEMENTS, ModelChoice, ModelChoices, ModelOption, Quality,
        default_model, lenient_excluded, lenient_models, model_options, quality_at, resolved,
    };

    /// Reads `json` as the field's lenient reader would.
    fn models(json: serde_json::Value) -> ModelChoices {
        lenient_models(json).unwrap()
    }

    fn excluded(json: serde_json::Value) -> AutopilotExcluded {
        lenient_excluded(json).unwrap()
    }

    fn choice(family: Family, codename: &str, precision: Precision) -> ModelChoice {
        ModelChoice::parse(family, &format!("{codename}_{}", precision.as_str())).unwrap()
    }

    #[test]
    fn model_choices_are_written_for_the_chosen_families_only_and_read_back() {
        let mut choices = ModelChoices::default();
        assert_eq!(serde_json::to_value(choices).unwrap(), serde_json::json!({}));

        choices.set(Family::Upscale, Some(choice(Family::Upscale, "osaka", Precision::Int8)));
        choices.set(Family::Denoise, Some(choice(Family::Denoise, "gothenburg", Precision::Fp16)));
        let json = serde_json::to_value(choices).unwrap();

        assert_eq!(json, serde_json::json!({"denoise": "gothenburg_fp16", "upscale": "osaka_int8"}));
        assert_eq!(models(json), choices);
    }

    #[test]
    fn a_model_choice_the_catalogue_does_not_publish_is_dropped_and_the_rest_kept() {
        let kept = serde_json::json!("stockholm_fp16");
        for (key, value) in [
            ("sharpen", serde_json::json!("abacus_fp32")),
            // Moscow is published at the two float precisions, not int8.
            ("sharpen", serde_json::json!("moscow_int8")),
            // Another family's codename.
            ("sharpen", serde_json::json!("tokyo_fp32")),
            ("detection", serde_json::json!("newyork_fp32")),
            ("sharpen", serde_json::json!(7)),
            ("sharpen", serde_json::json!("moscow")),
            ("bogus", serde_json::json!("moscow_fp32")),
        ] {
            let mut entries = serde_json::Map::new();
            entries.insert("denoise".into(), kept.clone());
            entries.insert(key.into(), value.clone());
            let read = models(serde_json::Value::Object(entries));
            assert_eq!(read.get(Family::Denoise), Some(choice(Family::Denoise, "stockholm", Precision::Fp16)), "{key}");
            assert_eq!(read.get(Family::Sharpen), None, "{key}: {value}");
            assert_eq!(read.get(Family::Detection), None, "{key}: {value}");
        }

        assert!(models(serde_json::json!(["denoise"])).is_empty());
        assert!(models(serde_json::json!("stockholm_fp32")).is_empty());
    }

    #[test]
    fn every_catalogue_codename_and_precision_parses_back() {
        for family in ENHANCEMENT_ORDER {
            for option in model_options(family) {
                assert_eq!(ModelChoice::parse(family, &option.choice.spelling()), Some(option.choice));
            }
        }
    }

    #[test]
    fn every_enhancement_defaults_to_its_first_catalogue_variant_at_its_first_precision() {
        for family in ENHANCEMENT_ORDER {
            let entry = catalogue().iter().find(|entry| entry.family == family).unwrap();
            let first = &entry.variants[0];

            assert_eq!(default_model(family), Some(ModelChoice::of(first, first.precisions[0])), "{family:?}");
            assert_eq!(resolved(&ModelChoices::default(), family), default_model(family));
        }
    }

    #[test]
    fn a_stored_choice_wins_over_the_default() {
        let mut choices = ModelChoices::default();
        let gothenburg = choice(Family::Denoise, "gothenburg", Precision::Fp16);
        choices.set(Family::Denoise, Some(gothenburg));

        assert_ne!(default_model(Family::Denoise), Some(gothenburg));
        assert_eq!(resolved(&choices, Family::Denoise), Some(gothenburg));
    }

    #[test]
    fn the_exclusions_are_written_in_apply_order_whatever_order_they_were_set_in() {
        let mut set = AutopilotExcluded::default();
        for family in ENHANCEMENT_ORDER.into_iter().rev().step_by(2) {
            set.set(family, true);
        }
        let json = serde_json::to_value(set).unwrap();

        assert_eq!(json, serde_json::json!(["denoise", "colorization", "color_balance", "upscale"]));
        assert_eq!(excluded(json), set);

        set.set(Family::Denoise, false);
        assert!(!set.contains(Family::Denoise));
        assert_eq!(set.iter().count(), 3);
    }

    #[test]
    fn unreadable_exclusions_are_repaired() {
        let read = excluded(serde_json::json!(["sharpen", "detection", "bogus", 7, "sharpen"]));
        assert_eq!(read.iter().collect::<Vec<_>>(), [Family::Sharpen]);

        assert!(excluded(serde_json::json!({"sharpen": true})).is_empty());
        assert!(excluded(serde_json::json!("sharpen")).is_empty());
        assert!(!AutopilotExcluded::default().contains(Family::Detection));
    }

    #[test]
    fn a_variant_at_two_precisions_reads_hd_then_sd_and_one_at_one_precision_reads_no_tier() {
        for family in ENHANCEMENT_ORDER {
            let entry = catalogue().iter().find(|entry| entry.family == family).unwrap();
            let options = model_options(family);
            assert_eq!(options.len(), entry.variants.iter().map(|variant| variant.precisions.len()).sum::<usize>());

            let mut options = options.iter();
            for variant in &entry.variants {
                for (index, &precision) in variant.precisions.iter().enumerate() {
                    let option = options.next().unwrap();
                    assert_eq!(option.choice, ModelChoice::of(variant, precision));
                    assert_eq!(option.first, index == 0, "{}", variant.codename);
                    let expected = match (variant.precisions.len(), index) {
                        (1, _) => None,
                        (_, 0) => Some(Quality::Tier("models.quality.hd")),
                        (_, 1) => Some(Quality::Tier("models.quality.md")),
                        _ => Some(Quality::Precision(precision)),
                    };
                    assert_eq!(option.quality, expected, "{} {precision:?}", variant.codename);
                }
            }
        }
    }

    #[test]
    fn osaka_reads_hd_then_sd() {
        let osaka: Vec<_> = model_options(Family::Upscale)
            .into_iter()
            .filter(|option| option.choice.codename == "osaka")
            .collect();

        assert_eq!(
            osaka.iter().map(|option| (option.choice.precision, option.quality)).collect::<Vec<_>>(),
            [
                (Precision::Fp16, Some(Quality::Tier("models.quality.hd"))),
                (Precision::Int8, Some(Quality::Tier("models.quality.md")))
            ]
        );
    }

    #[test]
    fn a_third_precision_is_named_by_its_spelling_and_a_lone_one_by_nothing() {
        static THREE: [Precision; 3] = [Precision::Fp32, Precision::Fp16, Precision::Int8];
        let variant = VariantEntry { precisions: &THREE, ..catalogue()[0].variants[0].clone() };
        assert_eq!(quality_at(&variant, 2), Some(Quality::Precision(Precision::Int8)));

        let variant = VariantEntry { precisions: &THREE[..1], ..variant };
        assert_eq!(quality_at(&variant, 0), None);
    }

    #[test]
    fn a_label_composes_the_name_and_the_quality_or_is_the_name_alone() {
        let option = |quality| ModelOption {
            choice: default_model(Family::Denoise).unwrap(),
            model: "Stockholm",
            quality,
            first: true,
        };
        assert_eq!(option(Some(Quality::Tier("models.quality.hd"))).label_in("en"), "Stockholm HD");
        assert_eq!(option(Some(Quality::Tier("models.quality.md"))).label_in("en"), "Stockholm SD");
        assert_eq!(option(Some(Quality::Precision(Precision::Int8))).label_in("en"), "Stockholm int8");
        assert_eq!(option(None).label_in("en"), "Stockholm");
    }

    #[test]
    fn the_enhancements_cover_the_apply_order_exactly() {
        assert_eq!(ENHANCEMENTS.map(|enhancement| enhancement.family), ENHANCEMENT_ORDER);
        assert_eq!(
            &Family::APPLY_ORDER[1..],
            ENHANCEMENT_ORDER,
            "the seven are the apply order after Object Removal"
        );
    }

    #[test]
    fn object_removal_is_presented_beside_the_seven_not_among_them() {
        assert!(ENHANCEMENTS.iter().all(|enhancement| enhancement.family != Family::ObjectRemoval));
        let presented = super::presented(Family::ObjectRemoval).expect("Object Removal is presented");
        assert_eq!(presented.family, Family::ObjectRemoval);
        assert_eq!(presented.short_name, "preview.progress.objectRemoval");
        assert!(super::presented(Family::Detection).is_none());
    }

    #[test]
    fn a_file_without_object_removal_reads_dubai_at_its_first_precision_and_keeps_the_rest() {
        let read = models(serde_json::json!({"denoise": "gothenburg_fp16"}));

        assert_eq!(read.get(Family::ObjectRemoval), None);
        let dubai = resolved(&read, Family::ObjectRemoval).expect("Object Removal has a default");
        assert_eq!((dubai.codename, dubai.precision), ("dubai", Precision::Fp32));
        assert_eq!(read.get(Family::Denoise), Some(choice(Family::Denoise, "gothenburg", Precision::Fp16)));
    }

    #[test]
    fn an_object_removal_choice_round_trips() {
        let read = models(serde_json::json!({"object_removal": "dubai_fp16", "upscale": "osaka_int8"}));
        assert_eq!(read.get(Family::ObjectRemoval), Some(choice(Family::ObjectRemoval, "dubai", Precision::Fp16)));

        let json = serde_json::to_value(read).unwrap();
        assert_eq!(json, serde_json::json!({"object_removal": "dubai_fp16", "upscale": "osaka_int8"}));
        assert_eq!(models(json), read);

        // A precision Dubai is not published at, and another family's model, are dropped.
        assert_eq!(models(serde_json::json!({"object_removal": "dubai_int8"})).get(Family::ObjectRemoval), None);
        assert_eq!(models(serde_json::json!({"object_removal": "kyoto_fp32"})).get(Family::ObjectRemoval), None);
    }

    #[test]
    fn object_removal_in_the_autopilot_exclusions_is_dropped_and_the_rest_kept() {
        let read = excluded(serde_json::json!(["object_removal", "sharpen"]));
        assert_eq!(read.iter().collect::<Vec<_>>(), [Family::Sharpen]);
        assert!(!read.contains(Family::ObjectRemoval));

        let mut set = AutopilotExcluded::default();
        set.set(Family::ObjectRemoval, true);
        assert!(set.is_empty(), "Object Removal was recorded as an exclusion");
    }
}
