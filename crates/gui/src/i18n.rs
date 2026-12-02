//! The GUI's language: which catalogue is shown, and the plural selection `rust-i18n` does not have.
//!
//! The catalogues are `locales/<lang>.yml`, loaded by the `i18n!` call in the crate root, and the locale is
//! `rust-i18n`'s process-wide one, which Kit shares - one [`gpui_kit::component::set_locale`] switches both. Keys keep
//! `gui_tauri`'s dotted paths so the two can be compared line by line.

use icu_locale_core::{LanguageIdentifier, Locale};
use icu_plurals::{PluralCategory, PluralRules};

/// The languages the application ships, as base language tags sorted by tag - `gui_tauri`'s `LANGUAGE_TAGS`. Every
/// regional variant of a language shares one catalogue: `pt` serves pt-BR and pt-PT, `zh` serves every Chinese.
pub const LANGUAGES: [&str; 14] = ["de", "el", "en", "es", "fr", "hi", "id", "it", "ja", "nl", "pt", "ru", "sv", "zh"];

/// The language everything falls back to: the one catalogue every other is translated from.
pub const DEFAULT_LANGUAGE: &str = "en";

/// Sets the UI language to the one this machine asks for. Call once at startup, before the first window opens.
///
/// Detection runs on every launch, as `gui_tauri` does on a first launch: nothing stores a choice yet. Once Settings
/// lets the user choose a language, a stored choice takes precedence over this.
pub fn init() {
    let language = detect(sys_locale::get_locales());
    gpui_kit::component::set_locale(language);
    tracing::debug!(language, "UI language");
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
/// its place. `gui_tauri` splits on both for the same reason.
fn parse(tag: &str) -> Option<LanguageIdentifier> {
    let tag = tag.split(['.', '@']).next().unwrap_or(tag).replace('_', "-");
    LanguageIdentifier::try_from_str(&tag).ok()
}

/// The CLDR cardinal category's name, as i18next spells it in a key's plural suffix.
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
/// What i18next does with `t(key, { count })`: the current language's CLDR cardinal category of `count` picks the
/// key's suffix, so `sidebar.exportImage` at 21 is `sidebar.exportImage_one` in Russian and `_other` in English. A
/// category the catalogue has no form for falls back to `<key>_other`. The catalogue suffixes are `gui_tauri`'s,
/// unchanged.
pub fn t_plural(key: &str, count: usize) -> String {
    t_plural_with(key, count, &[])
}

/// [`t_plural`] with further `%{name}` placeholders replaced by `args`, as i18next's `t(key, { count, ...args })`.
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
        Some(text) => args.iter().fold(text.replace("%{count}", &count.to_string()), |text, (name, value)| {
            text.replace(&format!("%{{{name}}}"), value)
        }),
        None => format!("{language}.{key}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;
    use std::sync::Mutex;

    use rust_i18n::t;

    use super::*;

    /// Serialises the tests that set the process-wide locale.
    static LOCALE: Mutex<()> = Mutex::new(());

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

    /// The plural suffixes i18next uses, which mark a key as one form of a plural.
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
            // `%{count}`, which a form for one may leave unsaid ("The file \"a.txt\" is not supported."), as i18next
            // allows.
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
            // The emphasis `gui_tauri` draws: one bold clause in the second paragraph, Settings and the AI processor
            // in the footnote.
            for (key, bold, underlined) in [("dialogs.tensorRT.optimization", 1, 0), ("dialogs.tensorRT.footer", 1, 1)]
            {
                let text = catalogue.get(key).map(String::as_str).unwrap_or_default();
                let (_, runs) = crate::ui::rich::parse(text, None);
                let count = |f: fn(&gpui_kit::HighlightStyle) -> bool| runs.iter().filter(|(_, s)| f(s)).count();
                if count(|s| s.font_weight.is_some()) != bold || count(|s| s.underline.is_some()) != underlined {
                    problems.push(format!("{language}: {key} does not carry the reference's emphasis: {text}"));
                }
            }
        }

        assert!(problems.is_empty(), "the TensorRT strings are wrong:\n{}", problems.join("\n"));
    }

    #[test]
    fn locales_translate_through_rust_i18n_when_each_is_set() {
        let _guard = LOCALE.lock().unwrap();
        let before = rust_i18n::locale().to_string();

        rust_i18n::set_locale("en");
        assert_eq!(t!("preview.empty.browse"), "Browse images");
        rust_i18n::set_locale("de");
        assert_eq!(t!("preview.empty.browse"), "Bilder durchsuchen");

        rust_i18n::set_locale(&before);
    }

    #[test]
    fn locales_interpolate_and_break_lines_as_gui_tauri_does() {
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
    fn plurals_match_what_i18next_produces() {
        // i18next's output for `t("sidebar.exportImage", { count })` in each language, from `gui_tauri`'s catalogues.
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
