use std::time::{Duration, SystemTime};

use opai::{Family, ModelRef};
use rust_i18n::t;

use super::{
    ModelEntry, by_last_use, days_since, family_label_in, format_bytes, is_default, is_stale, last_used_label_in,
    lenient_auto_delete, lenient_auto_delete_days, parse_days, sweep_age, t_plural_with_in,
};
use crate::settings::Settings;
use crate::settings::enhancements::{default_model, model_options};

const MIB: u64 = 1024 * 1024;

#[test]
fn sizes_are_binary_megabytes_then_gigabytes_from_a_thousand() {
    assert_eq!(format_bytes(0), "0 MB");
    assert_eq!(format_bytes(512 * MIB), "512 MB");
    assert_eq!(format_bytes(999 * MIB), "999 MB");
    assert_eq!(format_bytes(1000 * MIB), "1.0 GB");
    assert_eq!(format_bytes(1843 * MIB), "1.8 GB");
}

#[test]
fn days_are_whole_24_hour_periods_and_never_negative() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
    let ago = |hours: u64| Some(now - Duration::from_secs(hours * 3600));

    assert_eq!(days_since(Some(now), now), Some(0));
    assert_eq!(days_since(ago(23), now), Some(0));
    assert_eq!(days_since(ago(25), now), Some(1));
    assert_eq!(days_since(Some(now + Duration::from_secs(3600)), now), Some(0));
    assert_eq!(days_since(None, now), None);
}

#[test]
fn the_last_use_reads_today_yesterday_or_days_ago_in_english() {
    assert_eq!(last_used_label_in(Some(0), "en"), "Today");
    assert_eq!(last_used_label_in(Some(1), "en"), "Yesterday");
    assert_eq!(last_used_label_in(Some(2), "en"), "2 days ago");
    assert_eq!(last_used_label_in(None, "en"), "—");
}

#[test]
fn a_model_is_stale_once_the_sweep_would_take_it_and_only_with_the_switch_on() {
    let on = Settings::default();
    let off = Settings { auto_delete: false, ..Settings::default() };
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * 86_400);
    let ago = |secs: u64| Some(now - Duration::from_secs(secs));

    // The sweep takes anything unused for longer than 30 × 24 h, so an hour past it is stale although the table
    // still reads "30 days ago".
    assert!(is_stale(ago(30 * 86_400 + 3600), now, &on));
    assert_eq!(days_since(ago(30 * 86_400 + 3600), now), Some(30));
    assert!(!is_stale(ago(30 * 86_400), now, &on), "exactly the age is kept, as the sweep keeps it");
    assert!(!is_stale(ago(29 * 86_400), now, &on));
    assert!(is_stale(ago(31 * 86_400), now, &on));
    assert!(!is_stale(None, now, &on), "a model with no recorded use is never stale");
    assert!(!is_stale(Some(now + Duration::from_secs(3600)), now, &on));
    assert!(!is_stale(ago(365 * 86_400), now, &off));
}

#[test]
fn the_default_follows_the_draft_and_detection_never_is() {
    let first = default_model(Family::Upscale).unwrap();
    let second = model_options(Family::Upscale)
        .into_iter()
        .map(|o| o.choice)
        .find(|c| c.codename != first.codename);
    let second = second.expect("Upscale offers a second model");
    let upscale = |codename| ModelRef { family: Family::Upscale, codename };

    let mut draft = Settings::default();
    assert!(is_default(upscale(first.codename), &draft));
    assert!(!is_default(upscale(second.codename), &draft));

    draft.models.set(Family::Upscale, Some(second));
    assert!(is_default(upscale(second.codename), &draft));
    assert!(!is_default(upscale(first.codename), &draft));

    let detection = default_model(Family::Detection).expect("the catalogue publishes a detection model");
    assert!(!is_default(ModelRef { family: Family::Detection, codename: detection.codename }, &draft));
}

#[test]
fn detection_is_named_detection() {
    assert_eq!(family_label_in(Family::Detection, "en"), "Detection");
    assert_eq!(family_label_in(Family::Upscale, "en"), "Upscale");
}

#[test]
fn the_page_reads_in_german_without_falling_back_to_english() {
    assert_eq!(last_used_label_in(Some(3), "de"), "Vor 3 Tagen");
    assert_eq!(family_label_in(Family::Detection, "de"), "Erkennung");
    for key in [
        "settings.pages.storage.title",
        "settings.storage.cache.title",
        "settings.storage.models.title",
        "settings.storage.autoDelete.before",
        "settings.storage.columns.lastUsed",
        "dialogs.deleteModel.confirm",
    ] {
        let (de, en) = (t!(key, locale = "de").to_string(), t!(key, locale = "en").to_string());
        assert!(de != key && de != en, "{key} is not translated: {de}");
    }
    let total = t_plural_with_in("de", "settings.storage.modelsTotal", 3, &[("size", "2.6 GB")]);
    assert_eq!(total, "2.6 GB · 3 heruntergeladen");
}

#[test]
fn typed_days_are_rounded_and_clamped_or_refused() {
    for (text, expected) in [
        ("42", Some(42)),
        ("500", Some(365)),
        ("0", Some(1)),
        ("7.6", Some(8)),
        ("", None),
        ("abc", None),
    ] {
        assert_eq!(parse_days(text), expected, "{text:?}");
    }
}

#[test]
fn unusable_stored_values_read_as_the_defaults() {
    for value in [serde_json::json!("yes"), serde_json::json!(0), serde_json::json!(null)] {
        assert!(lenient_auto_delete(value.clone()).unwrap(), "{value}");
    }
    assert!(!lenient_auto_delete(serde_json::json!(false)).unwrap());

    for value in [
        serde_json::json!("yes"),
        serde_json::json!(0),
        serde_json::json!(366),
        serde_json::json!(-1),
        serde_json::json!(null),
    ] {
        assert_eq!(lenient_auto_delete_days(value.clone()).unwrap(), 30, "{value}");
    }
    assert_eq!(lenient_auto_delete_days(serde_json::json!(29.6)).unwrap(), 30);
    assert_eq!(lenient_auto_delete_days(serde_json::json!(90)).unwrap(), 90);
}

#[test]
fn the_sweep_age_is_none_while_off_and_the_days_while_on() {
    assert_eq!(sweep_age(&Settings { auto_delete: false, ..Settings::default() }), None);
    assert_eq!(sweep_age(&Settings::default()), Some(Duration::from_secs(30 * 86_400)));
}

/// Entries named `0..n`, last used at `uses[i]` seconds after the epoch, or never.
fn used(uses: &[Option<u64>]) -> Vec<ModelEntry> {
    const LABELS: [&str; 6] = ["0", "1", "2", "3", "4", "5"];
    uses.iter()
        .enumerate()
        .map(|(index, secs)| ModelEntry {
            model: ModelRef { family: Family::Upscale, codename: LABELS[index] },
            label: LABELS[index],
            bytes: 0,
            last_used: secs.map(|secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs)),
        })
        .collect()
}

fn sorted(uses: &[Option<u64>]) -> Vec<&'static str> {
    let mut models = used(uses);
    by_last_use(&mut models);
    models.iter().map(|entry| entry.label).collect()
}

#[test]
fn models_are_ordered_most_recently_used_first() {
    let day = 86_400;
    let today = 100 * day;
    // Ten days ago, today, yesterday.
    assert_eq!(sorted(&[Some(today - 10 * day), Some(today), Some(today - day)]), ["1", "2", "0"]);
}

#[test]
fn models_never_used_keep_their_order() {
    assert_eq!(sorted(&[None, None, None]), ["0", "1", "2"]);
}

#[test]
fn models_never_used_come_last_in_their_order() {
    assert_eq!(sorted(&[None, Some(5), None, Some(9), None]), ["3", "1", "0", "2", "4"]);
}

#[test]
fn models_used_at_the_same_time_keep_their_order() {
    assert_eq!(sorted(&[Some(5), Some(9), Some(5), Some(9)]), ["1", "3", "0", "2"]);
}
