//! Sizes, relative dates and names as the Storage page labels them.

use super::*;

/// A byte count as the design labels it (`fmtMB`): binary megabytes, `"684 MB"` under 1000 of them, and `"1.8 GB"`
/// from there, the megabytes over 1024. The design labels binary units "MB" and "GB", and so does this; the `.` is
/// drawn in every language.
pub fn format_bytes(bytes: u64) -> String {
    let mib = (bytes as f64 / (1024.0 * 1024.0)).round();
    if mib >= 1000.0 { format!("{:.1} GB", mib / 1024.0) } else { format!("{mib} MB") }
}

/// Whole 24-hour periods from `last_used` to `now`, floored; a time after `now` is 0. `None` stays `None`: a model with
/// no recorded use.
pub fn days_since(last_used: Option<SystemTime>, now: SystemTime) -> Option<u64> {
    let last_used = last_used?;
    Some(now.duration_since(last_used).map_or(0, |elapsed| elapsed.as_secs() / DAY))
}

/// Orders `models` as the table lists them: by last use, the most recent first, and those with no recorded use after
/// all the others. Stable, so models with the same last use, and those with none among themselves, keep the order they
/// came in, the catalogue's.
pub fn by_last_use(models: &mut [ModelEntry]) {
    models.sort_by(|a, b| match (a.last_used, b.last_used) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
}

/// The last use as the table shows it: "Today", "Yesterday", "N days ago", or a dash where none is recorded.
pub fn last_used_label(days: Option<u64>) -> String {
    last_used_label_in(days, &rust_i18n::locale())
}

/// [`last_used_label`] in `locale`.
pub(super) fn last_used_label_in(days: Option<u64>, locale: &str) -> String {
    match days {
        None => "—".to_string(),
        Some(0) => t!("settings.storage.today", locale = locale).to_string(),
        Some(1) => t!("settings.storage.yesterday", locale = locale).to_string(),
        Some(days) => t_plural_with_in(locale, "settings.storage.daysAgo", days as usize, &[]),
    }
}

/// The confirmation's "Used …", in a form that reads mid-sentence in each language, or `None` where no use is
/// recorded and the strip leaves the segment out.
pub(super) fn used_label(days: Option<u64>) -> Option<String> {
    Some(match days? {
        0 => t!("dialogs.deleteModel.usedToday").to_string(),
        1 => t!("dialogs.deleteModel.usedYesterday").to_string(),
        days => t_plural("dialogs.deleteModel.usedDaysAgo", days as usize),
    })
}

/// Whether the next sweep, as `draft` has it, would take a model last used at `last_used`: auto-delete on, and unused
/// for longer than [`sweep_age`] at `now`. The same comparison `opai`'s sweep makes, on the exact time rather than the
/// whole days the table shows, so a model 30 days and some hours old is amber at 30 days, as the sweep takes it. Reads
/// the draft, so the amber follows the switch and the box before Save. A model with no recorded use is never stale.
pub fn is_stale(last_used: Option<SystemTime>, now: SystemTime, draft: &Settings) -> bool {
    sweep_age(draft)
        .zip(last_used)
        .is_some_and(|(age, last_used)| now.duration_since(last_used).is_ok_and(|elapsed| elapsed > age))
}

/// Whether `model` is the one its enhancement starts with, as the draft's Enhancements page has it. Face detection is
/// not a choice, so it is never the default.
pub fn is_default(model: ModelRef, draft: &Settings) -> bool {
    crate::settings::enhancements::choice_position(model.family).is_some()
        && resolved(&draft.models, model.family).is_some_and(|choice| choice.codename == model.codename)
}

/// What `family` is called in the table: its enhancement's name, or "Detection", the family of the model that finds
/// faces.
pub fn family_label(family: Family) -> String {
    family_label_in(family, &rust_i18n::locale())
}

/// [`family_label`] in `locale`.
pub(super) fn family_label_in(family: Family, locale: &str) -> String {
    match presented(family) {
        Some(enhancement) => t!(enhancement.name, locale = locale).to_string(),
        None => t!("settings.storage.detection", locale = locale).to_string(),
    }
}

/// What a typed number of days commits as: rounded and brought into `1..=365`, or `None` for empty or non-numeric
/// text, which the box answers by going back to the number it held.
pub fn parse_days(text: &str) -> Option<u16> {
    parse_clamped(text, f64::from(DAYS_MIN), f64::from(DAYS_MAX)).map(|days| days as u16)
}
