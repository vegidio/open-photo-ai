//! The GUI's language: which catalogue is shown, and the plural selection `rust-i18n` does not have.
//!
//! The catalogues are `locales/<lang>.yml`, loaded by the `i18n!` call in the crate root, and the locale is
//! `rust-i18n`'s process-wide one, which Kit shares - one [`gpui_kit::component::set_locale`] switches both. Keys are
//! dotted paths grouped by the part of the interface that shows them.

use icu_locale_core::{LanguageIdentifier, Locale};
use icu_plurals::{PluralCategory, PluralRules};

/// The languages the application ships, as base language tags sorted by tag. Every
/// regional variant of a language shares one catalogue: `pt` serves pt-BR and pt-PT, `zh` serves every Chinese.
pub const LANGUAGES: [&str; 14] = ["de", "el", "en", "es", "fr", "hi", "id", "it", "ja", "nl", "pt", "ru", "sv", "zh"];

/// The language everything falls back to: the one catalogue every other is translated from.
pub const DEFAULT_LANGUAGE: &str = "en";

/// Each shipped language's name for itself, in [`LANGUAGES`]' order.
///
/// Deliberately not in the catalogues: someone who cannot read the language the interface is in must still recognise
/// their own, which a list translated into the active language would prevent.
pub const ENDONYMS: [(&str, &str); 14] = [
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("hi", "हिन्दी"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("nl", "Nederlands"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("sv", "Svenska"),
    ("zh", "简体中文"),
];

/// A language the application ships: one of [`LANGUAGES`], by construction.
///
/// `Copy`, so the settings that hold one stay `Copy`. Stored as its tag (`"pt"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Language(&'static str);

impl Language {
    /// The shipped language whose tag is `tag`, or `None` if the build does not ship it.
    pub fn from_tag(tag: &str) -> Option<Self> {
        LANGUAGES.iter().find(|shipped| **shipped == tag).map(|shipped| Self(shipped))
    }

    /// Every shipped language, in [`LANGUAGES`]' order.
    pub fn all() -> impl Iterator<Item = Self> {
        LANGUAGES.into_iter().map(Self)
    }

    /// Every shipped language sorted by its endonym, with a plain comparison of the strings: the order the picker lists
    /// them in, which does not change with the active language.
    pub fn by_endonym() -> Vec<Self> {
        let mut all: Vec<Self> = Self::all().collect();
        all.sort_by_key(|language| language.endonym());
        all
    }

    /// The language this machine asks for now: [`detect`] over the system's languages.
    pub fn detected() -> Self {
        Self(detect(sys_locale::get_locales()))
    }

    /// The base language tag, `"pt"`.
    pub fn tag(self) -> &'static str {
        self.0
    }

    /// The language's name for itself, `"Português"`.
    pub fn endonym(self) -> &'static str {
        ENDONYMS.iter().find(|(tag, _)| *tag == self.0).map_or(self.0, |(_, name)| name)
    }
}

impl serde::Serialize for Language {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

/// Sets the UI language at startup: the one the user stored, or, until they have chosen one, the one this machine asks
/// for. Call once, after the settings are loaded and before the first window opens.
///
/// Detection runs on every launch without a stored choice, so a user who never chose follows a change of their system's
/// language.
pub fn init(stored: Option<Language>) {
    apply(resolve(stored, sys_locale::get_locales()));
}

/// The language to start in: `stored`, or the first of `preferred` the application ships when nothing is stored.
fn resolve(stored: Option<Language>, preferred: impl IntoIterator<Item = impl AsRef<str>>) -> Language {
    stored.unwrap_or_else(|| Language(detect(preferred)))
}

/// Switches the UI, the application's catalogues and Kit's, to `language`. The one place the locale is set: at startup
/// and when Settings saves a new language.
pub fn apply(language: Language) {
    #[cfg(test)]
    APPLIED.with_borrow_mut(|applied| applied.push(language));
    #[cfg(not(test))]
    {
        gpui_kit::component::set_locale(language.tag());
        tracing::debug!(language = language.tag(), "UI language");
    }
}

/// The first of `preferred` - the system's languages, most preferred first - whose base language the application
/// ships, and [`DEFAULT_LANGUAGE`] if none is.
///
/// Walking the whole list matters: someone whose first language is not shipped but whose second is pt-PT gets
/// Portuguese rather than English. Tags are parsed as BCP 47, which also takes the POSIX `es_ES` spelling; one that
/// does not parse is skipped.
pub fn detect(preferred: impl IntoIterator<Item = impl AsRef<str>>) -> &'static str {
    preferred
        .into_iter()
        .filter_map(|tag| parse(tag.as_ref()))
        .find_map(|id| LANGUAGES.iter().copied().find(|shipped| id.language.as_str() == *shipped))
        .unwrap_or(DEFAULT_LANGUAGE)
}

/// Parses a system language tag. A POSIX locale name is read as the tag it spells: its codeset or modifier
/// (`de_DE.UTF-8`, `ca_ES@valencia`) is dropped and its `_` read as BCP 47's `-`, which ICU4X does not accept in
/// its place.
fn parse(tag: &str) -> Option<LanguageIdentifier> {
    let tag = tag.split(['.', '@']).next().unwrap_or(tag).replace('_', "-");
    LanguageIdentifier::try_from_str(&tag).ok()
}

/// The CLDR cardinal category's name, as a key's plural suffix spells it.
fn suffix(category: PluralCategory) -> &'static str {
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

/// The cardinal plural rules of `language`, or `None` if ICU4X has none for it.
fn rules(language: &str) -> Option<PluralRules> {
    let locale = Locale::try_from_str(language).ok()?;
    PluralRules::try_new_cardinal(locale.into()).ok()
}

/// The CLDR cardinal category of `count` in `language`, and `Other` where ICU4X has no rules for it.
///
/// The rules of the last language asked about are kept, since views ask on every frame and the language rarely changes.
fn category(language: &str, count: usize) -> PluralCategory {
    thread_local! {
        static RULES: std::cell::RefCell<Option<(String, Option<PluralRules>)>> = const { std::cell::RefCell::new(None) };
    }

    RULES.with_borrow_mut(|cached| {
        if cached.as_ref().is_none_or(|(cached, _)| cached != language) {
            *cached = Some((language.to_string(), rules(language)));
        }
        cached
            .as_ref()
            .and_then(|(_, rules)| rules.as_ref())
            .map_or(PluralCategory::Other, |rules| rules.category_for(count))
    })
}

/// The plural form of `key` for `count`, in the current language, with `%{count}` replaced by `count`.
///
/// The current language's CLDR cardinal category of `count` picks the key's suffix, so `sidebar.exportImage` at 21 is
/// `sidebar.exportImage_one` in Russian and `_other` in English. A category the catalogue has no form for falls back to
/// `<key>_other`.
pub fn t_plural(key: &str, count: usize) -> String {
    t_plural_with(key, count, &[])
}

/// [`t_plural`] with further `%{name}` placeholders replaced by `args`.
pub fn t_plural_with(key: &str, count: usize, args: &[(&str, &str)]) -> String {
    t_plural_with_in(&rust_i18n::locale(), key, count, args)
}

/// [`t_plural_with`] in `language` rather than the current one.
pub fn t_plural_with_in(language: &str, key: &str, count: usize, args: &[(&str, &str)]) -> String {
    let category = category(language, count);

    // `_rust_i18n_try_translate` is what `t!` itself calls; it is the only way to ask whether a key exists without
    // getting the key back as the value. It falls back to `en` like `t!`.
    let form = crate::_rust_i18n_try_translate(language, format!("{key}_{}", suffix(category)))
        .or_else(|| crate::_rust_i18n_try_translate(language, format!("{key}_other")));

    match form {
        Some(text) => substitute(&text, count, args),
        None => format!("{language}.{key}"),
    }
}

/// `template` with each `%{name}` replaced in one pass: `%{count}` by `count`, any other by its value in `args`. A
/// placeholder with no value is left as written.
///
/// One pass, so a value that itself contains `%{...}` (a file or model name) is written as it is rather than read as a
/// placeholder by the next replacement.
fn substitute(template: &str, count: usize, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("%{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some((name, tail)) = after.split_once('}') else {
            // An opening with no close: the rest is text.
            out.push_str(&rest[start..]);
            return out;
        };
        match (name == "count").then(|| count.to_string()) {
            Some(count) => out.push_str(&count),
            None => match args.iter().find(|(each, _)| *each == name) {
                Some((_, value)) => out.push_str(value),
                None => {
                    out.push_str("%{");
                    out.push_str(name);
                    out.push('}');
                }
            },
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
thread_local! {
    /// The languages [`apply`] was asked for on this thread, in place of switching to them. In a test it never switches:
    /// the locale is process-wide, every test running beside it draws in it, and one left in German moves what those
    /// tests measure.
    static APPLIED: std::cell::RefCell<Vec<Language>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The languages [`apply`] has been asked for on this thread, in order.
#[cfg(test)]
pub fn test_applied() -> Vec<Language> {
    APPLIED.with_borrow(Vec::clone)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use rust_i18n::t;

    use super::*;

    #[test]
    fn placeholders_are_replaced_in_one_pass_and_a_value_is_never_read_as_one() {
        let args = [("name", "%{count} %{other}"), ("other", "x")];

        assert_eq!(substitute("%{count} of %{name}, %{other}", 3, &args), "3 of %{count} %{other}, x");
        assert_eq!(substitute("%{missing} and %{unclosed", 1, &[]), "%{missing} and %{unclosed");
        assert_eq!(substitute("no placeholders", 1, &[]), "no placeholders");
    }

    /// Every key of a catalogue, flattened to its dotted path, with its value.
    type Catalogue = BTreeMap<String, String>;

    /// Reads `locales/<language>.yml` from disk rather than through `rust-i18n`, so a missing key is seen as missing
    /// instead of being filled from `en` by the runtime fallback.
    fn catalogue(language: &str) -> Catalogue {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales").join(format!("{language}.yml"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let value: serde_json::Value =
            serde_saphyr::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

        let mut out = Catalogue::new();
        flatten("", &value, &mut out);
        out
    }

    fn flatten(prefix: &str, value: &serde_json::Value, out: &mut Catalogue) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                    flatten(&path, value, out);
                }
            }
            serde_json::Value::String(text) => {
                out.insert(prefix.to_string(), text.clone());
            }
            other => panic!("{prefix} is {other}, not a string"),
        }
    }

    /// The CLDR plural suffixes, which mark a key as one form of a plural.
    const SUFFIXES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

    /// Splits `sidebar.exportImage_one` into `("sidebar.exportImage", "one")`; `None` for a key that is not a form.
    fn plural_form(key: &str) -> Option<(&str, &str)> {
        let (base, suffix) = key.rsplit_once('_')?;
        SUFFIXES.contains(&suffix).then_some((base, suffix))
    }

    /// The `%{name}` placeholders of a string.
    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.match_indices("%{")
            .filter_map(|(at, _)| text[at + 2..].split_once('}').map(|(name, _)| name))
            .collect()
    }

    /// Every category `language`'s cardinal rules can return.
    fn categories(language: &str) -> BTreeSet<&'static str> {
        rules(language)
            .expect("ICU4X has cardinal rules for every shipped language")
            .categories()
            .map(suffix)
            .collect()
    }

    #[test]
    fn every_shipped_language_has_a_catalogue_and_nothing_else_does() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        files.sort();

        assert_eq!(files, LANGUAGES);
    }

    /// Each of `keys` is in every language's catalogue, not empty, and carries the same `%{name}` placeholders as `en`.
    fn assert_in_every_locale(keys: &[&str]) {
        let en = catalogue(DEFAULT_LANGUAGE);
        let mut problems = Vec::new();

        for language in LANGUAGES {
            let ours = catalogue(language);
            for key in keys {
                match (ours.get(*key), en.get(*key)) {
                    (Some(text), Some(english)) if !text.trim().is_empty() => {
                        if placeholders(text) != placeholders(english) {
                            problems.push(format!("{language}: {key} has other placeholders than en: {text}"));
                        }
                    }
                    (text, _) => problems.push(format!("{language}: {key} is {text:?}")),
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// The Crop/Rotate dialog's strings (`gui-crop-3`) are in every language.
    #[test]
    fn the_crop_strings_are_in_every_locale() {
        assert_in_every_locale(&[
            "crop.title",
            "crop.aspectRatio",
            "crop.zoomHint",
            "crop.ratio.free",
            "crop.ratio.square",
            "crop.width",
            "crop.height",
            "crop.open",
            "crop.rotate",
            "crop.flipHorizontal",
            "crop.flipVertical",
            "crop.swap",
            "common.apply",
            "common.reset",
            "navbar.dimensions.title",
        ]);
    }

    /// The location screen's strings (screen 02a) are in every language, for a new user and for a missing location, with
    /// and without the download size, and with every message.
    #[test]
    fn the_location_strings_are_in_every_locale_with_their_placeholders() {
        assert_in_every_locale(&[
            "setup.location.title",
            "setup.location.description",
            "setup.location.descriptionSized",
            "setup.location.label",
            "setup.location.browse",
            "setup.location.free",
            "setup.location.useDefault",
            "setup.location.continue",
            "setup.location.missing.title",
            "setup.location.missing.path",
            "setup.location.missing.unknown",
            "setup.location.missing.advice",
            "setup.location.missing.adviceSized",
            "setup.location.error.notWritable",
            "setup.location.error.notAFolder",
            "setup.location.error.insideApplication",
            "setup.location.error.alreadyRunning",
            "setup.location.error.other",
        ]);

        let en = catalogue(DEFAULT_LANGUAGE);
        let named = |key: &str| placeholders(&en[key]).into_iter().collect::<Vec<_>>();
        assert_eq!(named("setup.location.descriptionSized"), ["size"]);
        assert_eq!(named("setup.location.missing.path"), ["path"]);
        assert_eq!(named("setup.location.missing.adviceSized"), ["size"]);
        assert_eq!(named("setup.location.free"), ["size"]);
    }

    /// The Object Removal strings (`gui-object-removal`) are in every language, the coverage line with its percentage.
    /// The zoom hint, Cancel and Apply are the Crop/Rotate dialog's and the common ones, reused.
    #[test]
    fn the_object_removal_strings_are_in_every_locale() {
        assert_in_every_locale(&[
            "removal.title",
            "removal.covers",
            "removal.coversLittle",
            "removal.mode",
            "removal.paint",
            "removal.erase",
            "removal.tool",
            "removal.brush",
            "removal.auto",
            "removal.autoFailed",
            "removal.preparing",
            "removal.clickToAdd",
            "removal.clickToErase",
            "removal.brushSize",
            "removal.hintPaintBrush",
            "removal.hintEraseBrush",
            "removal.hintPaintAuto",
            "removal.hintEraseAuto",
            "removal.mask",
            "removal.colour",
            "removal.opacity",
            "removal.clear",
            "removal.undoHint",
            "removal.ctrlKey",
            "removal.zoomHint",
            "removal.maskHelp",
            "removal.editMask",
            "common.cancel",
            "common.apply",
        ]);
    }

    /// The Export page's metadata strings (`gui-settings`, screen 18d) are in every language.
    #[test]
    fn the_export_metadata_strings_are_in_every_locale() {
        assert_in_every_locale(&[
            "settings.pages.export.description",
            "settings.export.metadata.title",
            "settings.export.metadata.description",
            "settings.export.metadata.keep",
            "settings.export.metadata.none",
            "settings.export.location.title",
            "settings.export.location.description",
            "settings.export.location.removed",
        ]);
    }

    /// The Mask block's help (screen 20a) keeps the design's line break in every language, as the Faces help does.
    #[test]
    fn the_mask_help_is_two_lines_in_every_locale() {
        for language in LANGUAGES {
            let help = catalogue(language).get("removal.maskHelp").cloned().unwrap_or_default();
            assert_eq!(help.matches('\n').count(), 1, "{language}: removal.maskHelp is {help:?}");
        }
    }

    /// The export results' strings (`gui-export-3`) are in every language, and the write failure names its file and
    /// folder in `en`, `de` and `ja`.
    #[test]
    fn the_export_result_strings_are_in_every_locale_and_interpolate() {
        assert_in_every_locale(&[
            "export.queue.writeFailed",
            "export.queue.enhanceFailed",
            "export.queue.unreadable",
            "export.queue.analysisFailed",
            "export.queue.copied",
            "errors.revealFailed",
        ]);

        for language in ["en", "de", "ja"] {
            let written =
                rust_i18n::t!("export.queue.writeFailed", locale = language, name = "photo.webp", folder = "/exports");
            assert!(
                written.contains("photo.webp") && written.contains("/exports") && !written.contains("%{"),
                "{language}: {written}"
            );
        }
    }

    /// The About dialog's strings are in every language, and the version line names its version.
    #[test]
    fn the_about_dialog_strings_are_in_every_locale_and_interpolate() {
        assert_in_every_locale(&["navbar.about_dialog.version", "navbar.about_dialog.iconAlt"]);

        assert_eq!(t!("navbar.about_dialog.version", locale = "en", version = "1.2.3"), "Version 1.2.3");
        assert_eq!(t!("navbar.about_dialog.version", locale = "de", version = "1.2.3"), "Version 1.2.3");
        assert_eq!(t!("navbar.about_dialog.version", locale = "pt", version = "1.2.3"), "Versão 1.2.3");
    }

    /// The keyboard shortcuts' strings, in their dialog and in the macOS menu bar, are in every language.
    #[test]
    fn the_shortcut_strings_are_in_every_locale() {
        assert_in_every_locale(&[
            "shortcuts.title",
            "shortcuts.fit",
            "shortcuts.actual",
            "shortcuts.toggleZoom",
            "shortcuts.showOriginal",
            "shortcuts.previous",
            "shortcuts.next",
            "shortcuts.undo",
            "shortcuts.redo",
            "shortcuts.cycleMode",
            "shortcuts.pan",
            "shortcuts.drawer",
            "shortcuts.autopilot",
            "shortcuts.options",
            "appMenu.drawer",
            "appMenu.settings",
            "appMenu.file",
            "appMenu.addImages",
            "appMenu.export",
            "appMenu.closeImage",
            "appMenu.closeAll",
            "appMenu.view",
            "appMenu.zoomIn",
            "appMenu.zoomOut",
            "appMenu.fit",
            "appMenu.actual",
            "appMenu.help",
            "appMenu.shortcuts",
        ]);
    }

    #[test]
    fn locales_are_complete() {
        let en = catalogue(DEFAULT_LANGUAGE);
        let singular: BTreeSet<&str> = en.keys().map(String::as_str).filter(|k| plural_form(k).is_none()).collect();
        let plurals: BTreeSet<&str> = en.keys().filter_map(|k| plural_form(k).map(|(base, _)| base)).collect();
        let mut problems = Vec::new();

        for language in LANGUAGES {
            let catalogue = catalogue(language);

            // The same non-plural keys as `en`: none missing, none extra.
            let ours: BTreeSet<&str> =
                catalogue.keys().map(String::as_str).filter(|k| plural_form(k).is_none()).collect();
            for key in singular.difference(&ours) {
                problems.push(format!("{language}: missing {key}"));
            }
            for key in ours.difference(&singular) {
                problems.push(format!("{language}: {key} is not in en"));
            }

            // Every plural has `_other` and a form for each category this language's rules can return.
            for base in &plurals {
                let mut needed = categories(language);
                needed.insert("other");
                for category in needed {
                    if !catalogue.contains_key(&format!("{base}_{category}")) {
                        problems.push(format!("{language}: missing {base}_{category}"));
                    }
                }
            }

            // Every string carries the placeholders `en`'s does. A plural form is compared with `en`'s `_other`, less
            // `%{count}`, which a form for one may leave unsaid ("The file \"a.txt\" is not supported.").
            for (key, text) in &catalogue {
                let reference = match plural_form(key) {
                    Some((base, _)) => en.get(&format!("{base}_other")),
                    None => en.get(key),
                };
                let Some(reference) = reference else { continue };
                let (mut ours, mut theirs) = (placeholders(text), placeholders(reference));
                if plural_form(key).is_some() {
                    ours.remove("count");
                    theirs.remove("count");
                }
                if ours != theirs {
                    problems.push(format!(
                        "{language}: {key} has {:?}, en has {:?}",
                        placeholders(text),
                        placeholders(reference)
                    ));
                }
            }
        }

        assert!(problems.is_empty(), "the catalogues disagree:\n{}", problems.join("\n"));
    }

    #[test]
    fn the_tensorrt_question_is_in_every_locale_with_balanced_emphasis() {
        const KEYS: [&str; 8] = [
            "dialogs.tensorRT.title",
            "dialogs.tensorRT.logoAlt",
            "dialogs.tensorRT.intro",
            "dialogs.tensorRT.optimization",
            "dialogs.tensorRT.question",
            "dialogs.tensorRT.footer",
            "common.yes",
            "common.no",
        ];
        let mut problems = Vec::new();

        for language in LANGUAGES {
            let catalogue = catalogue(language);
            for key in KEYS {
                let Some(text) = catalogue.get(key) else {
                    problems.push(format!("{language}: missing {key}"));
                    continue;
                };
                // Through `rust-i18n` too, so a key the YAML loader reads differently (`yes` as a boolean) is caught.
                let runtime = crate::_rust_i18n_try_translate(language, key).map(|text| text.into_owned());
                if runtime.as_deref() != Some(text.as_str()) {
                    problems.push(format!("{language}: {key} resolves to {runtime:?}"));
                }
                // Every tag paired, so none is drawn as literal angle brackets.
                let (drawn, _) = crate::ui::rich::parse(text, None);
                if ["<b>", "</b>", "<u>", "</u>"].iter().any(|tag| drawn.contains(tag)) {
                    problems.push(format!("{language}: {key} has an unbalanced tag: {text}"));
                }
            }
            // The design's emphasis: one bold clause in the second paragraph, Settings and the AI processor
            // in the footnote.
            for (key, bold, underlined) in [("dialogs.tensorRT.optimization", 1, 0), ("dialogs.tensorRT.footer", 1, 1)]
            {
                let text = catalogue.get(key).map(String::as_str).unwrap_or_default();
                let (_, runs) = crate::ui::rich::parse(text, None);
                let count = |f: fn(&gpui_kit::HighlightStyle) -> bool| runs.iter().filter(|(_, s)| f(s)).count();
                if count(|s| s.font_weight.is_some()) != bold || count(|s| s.underline.is_some()) != underlined {
                    problems.push(format!("{language}: {key} does not carry the design's emphasis: {text}"));
                }
            }
        }

        assert!(problems.is_empty(), "the TensorRT strings are wrong:\n{}", problems.join("\n"));
    }

    #[test]
    fn the_enhancement_row_strings_are_in_every_locale_with_rust_i18n_placeholders() {
        const KEYS: [&str; 4] =
            ["enhancements.info", "enhancements.infoModel", "enhancements.infoScale", "enhancements.remove"];
        let mut problems = Vec::new();

        for language in LANGUAGES {
            // Read from the file, so a key reached only through the fallback to `en` is seen as missing.
            let catalogue = catalogue(language);
            for key in KEYS {
                let Some(text) = catalogue.get(key) else {
                    problems.push(format!("{language}: missing {key}"));
                    continue;
                };
                if text.contains("{{") || text.contains("}}") {
                    problems.push(format!("{language}: {key} keeps a double-brace placeholder: {text}"));
                }
            }
        }

        assert!(problems.is_empty(), "the enhancement row strings are wrong:\n{}", problems.join("\n"));
        assert_eq!(
            t!("enhancements.info", locale = "en", name = "Paris", intensity = 50, quality = "HD"),
            "Paris, 50%, HD"
        );
        assert_eq!(
            t!("enhancements.infoScale", locale = "en", name = "Kyoto", scale = 2, quality = "HD"),
            "Kyoto, 2x, HD"
        );
    }

    #[test]
    fn the_face_strings_are_in_every_locale_with_every_plural_form() {
        const KEYS: [&str; 7] = [
            "enhancements.infoFaces",
            "enhancements.faceSelector.title",
            "enhancements.faceSelector.help",
            "enhancements.faceSelector.button",
            "faces.selectFaces",
            "faces.toggleFace",
            "faces.hint",
        ];
        const PLURALS: [&str; 3] = ["enhancements.faces", "enhancements.faces_partial", "faces.apply"];
        let mut problems = Vec::new();

        for language in LANGUAGES {
            // Read from the file, so a key reached only through the fallback to `en` is seen as missing.
            let catalogue = catalogue(language);
            let forms = PLURALS.iter().flat_map(|base| {
                categories(language)
                    .into_iter()
                    .chain(["other"])
                    .map(move |category| format!("{base}_{category}"))
            });
            for key in KEYS.iter().map(ToString::to_string).chain(forms) {
                let Some(text) = catalogue.get(&key) else {
                    problems.push(format!("{language}: missing {key}"));
                    continue;
                };
                if text.contains("{{") || text.contains("}}") || text.contains("<br") {
                    problems.push(format!("{language}: {key} keeps double-brace or <br> markup: {text}"));
                }
            }
        }

        assert!(problems.is_empty(), "the face strings are wrong:\n{}", problems.join("\n"));
        assert_eq!(
            t!("enhancements.faceSelector.help", locale = "en"),
            "You can select individual\nfaces that you want to enhance."
        );
        assert_eq!(t!("faces.toggleFace", locale = "en", number = 2), "Toggle face 2");
    }

    #[test]
    fn the_partial_face_count_is_a_plural_of_the_total() {
        let partial = |language, enabled: &str, count| {
            t_plural_with_in(language, "enhancements.faces_partial", count, &[("enabled", enabled)])
        };
        assert_eq!(partial("en", "1", 2), "1/2 Faces");
        assert_eq!(partial("en", "0", 1), "0/1 Face");
        // Russian picks the form by the total's category: 1 and 21 are `one`, 3 is `few`, 5 is `many`.
        assert_eq!(partial("ru", "0", 21), "0/21 лицо");
        assert_eq!(partial("ru", "1", 3), "1/3 лица");
        assert_eq!(partial("ru", "2", 5), "2/5 лиц");
        assert_eq!(t_plural_with_in("en", "faces.apply", 3, &[("enabled", "2")]), "Apply to 2 of 3 faces");
    }

    #[test]
    fn the_options_strings_and_every_model_description_are_in_every_locale() {
        use crate::enhancements::model_tray::description_key;
        use crate::settings::enhancements::PRESENTED;

        let descriptions: Vec<String> = PRESENTED
            .iter()
            .flat_map(|enhancement| {
                opai::catalogue()
                    .iter()
                    .filter(move |entry| entry.family == enhancement.family)
                    .flat_map(|entry| entry.variants.iter())
                    .map(move |variant| description_key(enhancement.family, variant.codename).unwrap())
            })
            .collect();
        assert_eq!(descriptions.len(), 21, "the catalogue publishes {descriptions:?}");
        let keys = [
            "enhancements.modelSelector",
            "enhancements.bias",
            "enhancements.strength",
            "enhancements.scale.title",
            "enhancements.scale.max",
            "enhancements.scale.custom",
            "enhancements.scale.shortcut",
        ]
        .into_iter()
        .map(String::from)
        .chain(descriptions);
        let keys: Vec<String> = keys.collect();
        let mut problems = Vec::new();

        for language in LANGUAGES {
            // Read from the file, so a key reached only through the fallback to `en` is seen as missing.
            let catalogue = catalogue(language);
            for key in &keys {
                let Some(text) = catalogue.get(key) else {
                    problems.push(format!("{language}: missing {key}"));
                    continue;
                };
                if text.contains("{{") || text.contains("}}") {
                    problems.push(format!("{language}: {key} keeps a double-brace placeholder: {text}"));
                }
            }
            let shortcut = catalogue.get("enhancements.scale.shortcut").map(String::as_str).unwrap_or("");
            if placeholders(shortcut) != BTreeSet::from(["scale"]) {
                problems.push(format!("{language}: enhancements.scale.shortcut does not carry %{{scale}}"));
            }
        }

        assert!(problems.is_empty(), "the options strings are wrong:\n{}", problems.join("\n"));
        assert_eq!(t!("enhancements.scale.shortcut", locale = "en", scale = 2), "2x");
        assert_eq!(t!("enhancements.scale.shortcut", locale = "en", scale = ""), "x");
    }

    #[test]
    fn the_run_strings_are_in_every_locale_with_rust_i18n_placeholders() {
        const KEYS: [&str; 12] = [
            "preview.progress.downloading",
            "preview.progress.objectRemoval",
            "preview.progress.denoise",
            "preview.progress.faceRecovery",
            "preview.progress.colorization",
            "preview.progress.lightAdjustment",
            "preview.progress.colorBalance",
            "preview.progress.upscale",
            "preview.progress.sharpen",
            "preview.progress.enhancing",
            "errors.enhanceFailed",
            "errors.faceDetectFailed",
        ];
        let mut problems = Vec::new();

        for language in LANGUAGES {
            // Read from the file, so a key reached only through the fallback to `en` is seen as missing.
            let catalogue = catalogue(language);
            for key in KEYS {
                let Some(text) = catalogue.get(key) else {
                    problems.push(format!("{language}: missing {key}"));
                    continue;
                };
                if text.contains("{{") || text.contains("}}") {
                    problems.push(format!("{language}: {key} keeps a double-brace placeholder: {text}"));
                }
            }
            let downloading = catalogue.get("preview.progress.downloading").map(String::as_str).unwrap_or("");
            if placeholders(downloading) != BTreeSet::from(["percent"]) {
                problems.push(format!("{language}: preview.progress.downloading does not carry %{{percent}}"));
            }
        }

        assert!(problems.is_empty(), "the run strings are wrong:\n{}", problems.join("\n"));
        assert_eq!(t!("preview.progress.downloading", locale = "en", percent = 41), "Downloading 41%");
    }

    #[test]
    fn the_skipped_enhancement_strings_are_in_every_locale_with_their_placeholders() {
        let expected: [(&str, &[&str]); 3] = [
            ("enhancements.skipped.line", &["model"]),
            ("enhancements.skipped.tip", &["model", "family"]),
            ("export.queue.warning", &[]),
        ];
        let mut problems = Vec::new();

        for language in LANGUAGES {
            // Read from the file, so a key reached only through the fallback to `en` is seen as missing.
            let catalogue = catalogue(language);
            for (key, wanted) in expected {
                match catalogue.get(key) {
                    None => problems.push(format!("{language}: missing {key}")),
                    Some(text) if placeholders(text) != wanted.iter().copied().collect::<BTreeSet<_>>() => {
                        problems.push(format!("{language}: {key} has {:?}", placeholders(text)));
                    }
                    Some(_) => {}
                }
            }
            for base in ["export.summary.endedWarned", "export.summary.endedFailedWarned"] {
                if !catalogue.contains_key(&format!("{base}_other")) {
                    problems.push(format!("{language}: missing {base}_other"));
                }
            }
        }

        assert!(problems.is_empty(), "the skipped strings are wrong:\n{}", problems.join("\n"));
        assert_eq!(t!("enhancements.skipped.line", locale = "en", model = "Stockholm"), "Stockholm skipped");
        assert_eq!(
            t_plural_with_in(
                "en",
                "export.summary.endedFailedWarned",
                4,
                &[("written", "3"), ("failed", "1"), ("warned", "1")]
            ),
            "3 of 4 written, 1 failed, 1 with a warning"
        );
    }

    #[test]
    fn locales_translate_through_rust_i18n() {
        // Named rather than set: setting the process-wide locale would switch every test running beside this one.
        assert_eq!(t!("preview.empty.browse", locale = "en"), "Browse images");
        assert_eq!(t!("preview.empty.browse", locale = "de"), "Bilder durchsuchen");
    }

    #[test]
    fn locales_interpolate_and_break_lines() {
        assert_eq!(t!("navbar.version", locale = "en", version = "26.10.0"), "v26.10.0");
        assert_eq!(t!("preview.empty.title", locale = "en"), "Drag and drop images\nto start editing them");
    }

    #[test]
    fn the_failure_summary_takes_its_figures_as_named_arguments() {
        assert_eq!(
            t!("setup.error.summary.rest", locale = "en", finished = 1, total = 4),
            "1 of 4 finished; one stopped partway and the rest weren't reached."
        );
    }

    #[test]
    fn plurals_pick_each_languages_cldr_form() {
        // `sidebar.exportImage` at each count, in languages with different CLDR cardinal rules.
        let ru_one = "Экспортировать изображение";
        let ru_many = "Экспортировать изображения";
        let cases = [
            ("en", [(1, "Export image"), (2, "Export images"), (5, "Export images"), (21, "Export images")]),
            ("ru", [(1, ru_one), (2, ru_many), (5, ru_many), (21, ru_one)]),
            (
                "fr",
                [
                    (1, "Exporter l'image"),
                    (2, "Exporter les images"),
                    (5, "Exporter les images"),
                    (21, "Exporter les images"),
                ],
            ),
            (
                "ja",
                [(1, "画像を書き出す"), (2, "画像を書き出す"), (5, "画像を書き出す"), (21, "画像を書き出す")],
            ),
        ];

        for (language, expected) in cases {
            for (count, text) in expected {
                assert_eq!(
                    t_plural_with_in(language, "sidebar.exportImage", count, &[]),
                    text,
                    "{language} at {count}"
                );
            }
        }
    }

    #[test]
    fn plurals_take_further_named_arguments() {
        assert_eq!(
            t_plural_with_in("en", "setup.installed", 3, &[("installed", "1")]),
            "1 of 3 components installed"
        );
        assert_eq!(
            t_plural_with_in("en", "setup.installed", 1, &[("installed", "1")]),
            "1 of 1 component installed"
        );
        // Russian picks the form by the count's category: 1 and 21 are `one`, 3 is `few`, 5 is `many`.
        assert_eq!(
            t_plural_with_in("ru", "setup.installed", 21, &[("installed", "2")]),
            "Установлено 2 из 21 компонента"
        );
        assert_eq!(
            t_plural_with_in("ru", "setup.installed", 3, &[("installed", "1")]),
            "Установлено 1 из 3 компонентов"
        );
    }

    #[test]
    fn plurals_pick_the_category_and_not_just_the_string() {
        // Russian's few and many read the same, so the test above cannot tell them apart; the categories can.
        let ru = rules("ru").unwrap();
        assert_eq!(ru.category_for(2usize), PluralCategory::Few);
        assert_eq!(ru.category_for(5usize), PluralCategory::Many);
        assert_eq!(ru.category_for(21usize), PluralCategory::One);
    }

    #[test]
    fn a_missing_category_falls_back_to_other() {
        // English has no `few`; asking for it directly is what a missing form looks like.
        assert_eq!(crate::_rust_i18n_try_translate("en", "sidebar.exportImage_few").map(|s| s.into_owned()), None);
        // Japanese has only `other`, whatever the count.
        assert_eq!(t_plural_with_in("ja", "sidebar.exportImage", 1, &[]), "画像を書き出す");
    }

    #[test]
    fn a_stored_language_wins_over_whatever_the_system_asks_for() {
        let german = Language::from_tag("de").unwrap();
        assert_eq!(resolve(Some(german), ["ja-JP", "pt-BR"]), german);
    }

    #[test]
    fn no_stored_language_follows_detection() {
        assert_eq!(resolve(None, ["xx", "pt-BR"]).tag(), "pt");
        assert_eq!(resolve(None, Vec::<String>::new()).tag(), DEFAULT_LANGUAGE);
    }

    #[test]
    fn a_stored_german_starts_the_interface_in_german() {
        apply(resolve(Language::from_tag("de"), ["en-US"]));

        assert_eq!(super::test_applied(), Language::from_tag("de").into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn an_unshipped_tag_is_no_language() {
        assert_eq!(Language::from_tag("xx"), None);
        assert_eq!(Language::from_tag("pt-BR"), None);
        assert_eq!(Language::from_tag("pt").map(Language::tag), Some("pt"));
    }

    #[test]
    fn every_shipped_language_has_exactly_one_endonym() {
        let tags: Vec<&str> = ENDONYMS.iter().map(|(tag, _)| *tag).collect();
        assert_eq!(tags, LANGUAGES);
        assert!(Language::all().all(|language| language.endonym() != language.tag()));
    }

    #[test]
    fn the_picker_order_is_by_endonym_whatever_the_active_language() {
        let names: Vec<&str> = Language::by_endonym().into_iter().map(Language::endonym).collect();
        assert_eq!(
            names,
            [
                "Bahasa Indonesia",
                "Deutsch",
                "English",
                "Español",
                "Français",
                "Italiano",
                "Nederlands",
                "Português",
                "Svenska",
                "Ελληνικά",
                "Русский",
                "हिन्दी",
                "日本語",
                "简体中文",
            ]
        );
    }

    #[test]
    fn detection_takes_the_first_shipped_base_language() {
        assert_eq!(detect(["pt-BR"]), "pt");
        assert_eq!(detect(["xx", "de-AT"]), "de");
        assert_eq!(detect(["xx"]), "en");
        assert_eq!(detect(Vec::<String>::new()), "en");
    }

    #[test]
    fn detection_reads_scripts_and_posix_spellings() {
        assert_eq!(detect(["zh-Hans-CN"]), "zh");
        assert_eq!(detect(["es_ES"]), "es");
        assert_eq!(detect(["de_DE.UTF-8"]), "de");
        assert_eq!(detect(["not a tag", "ja-JP"]), "ja");
    }
}
