use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit as gpui;
use gpui_kit::TestAppContext;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use super::*;

/// Held by every test that reaches `load`'s warning: the crate's one warning lock, [`crate::test_log::WARNING`].
///
/// Tracing caches, per call site and for the whole process, whether any subscriber wants its events. A test on
/// another thread reaching the same `warn!` with no subscriber can cache "nobody is listening" while the counting
/// test's thread-local subscriber is live, and the warning is then skipped. Running those tests one at a time, and
/// refreshing the cache once the counting subscriber is installed, keeps the count from depending on scheduling.
use crate::test_log::WARNING as LOAD_WARNING;

use super::test_ordered_writes as ordered_writes;

fn temp_dir() -> rust_sak::fs::TempDir {
    rust_sak::fs::mk_temp_dir("gui-settings-test").unwrap()
}

/// Counts the `warn` events emitted while it is the default subscriber.
#[derive(Default, Clone)]
struct Warnings(Arc<AtomicUsize>);

impl Subscriber for Warnings {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        if *event.metadata().level() == Level::WARN {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// The settings with Autopilot as given and every other preference at its default.
fn autopilot(on: bool) -> Stored {
    Stored {
        settings: Settings { autopilot: on, ..Settings::default() },
        tensorrt_asked: false,
        ..Stored::default()
    }
}

#[test]
fn a_missing_file_means_autopilot_is_on() {
    let dir = temp_dir();

    assert_eq!(read(dir.path()).unwrap(), autopilot(true));
    assert!(!dir.path().join(FILE).exists(), "reading created the file");
}

#[test]
fn autopilot_off_survives_a_round_trip() {
    let dir = temp_dir();

    write(dir.path(), &autopilot(false)).unwrap();
    assert_eq!(load(dir.path()), autopilot(false));
}

#[test]
fn the_file_is_one_flat_object_in_rust_saks_spellings() {
    let dir = temp_dir();
    let stored = Stored {
        settings: Settings {
            autopilot: false,
            processor: ExecutionProvider::Cuda,
            preview_mode: PreviewMode::Split,
            language: Language::from_tag("pt"),
            background: Background::Dotted,
            analytics: false,
            ..Settings::default()
        },
        tensorrt_asked: true,
        ..Stored::default()
    };

    write(dir.path(), &stored).unwrap();
    assert_eq!(read(dir.path()).unwrap(), stored);

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "autopilot": false,
            "processor": "CUDA",
            "preview_mode": "split",
            "language": "pt",
            "remember_window": true,
            "background": "dotted",
            "analytics": false,
            "metadata": "keep",
            "remove_location": true,
            "auto_delete": true,
            "auto_delete_days": 30,
            "tensorrt_asked": true
        })
    );
}

#[test]
fn each_comparison_is_written_and_read_in_the_stored_spelling() {
    let dir = temp_dir();

    for (mode, spelling) in [(PreviewMode::Full, "full"), (PreviewMode::Side, "side"), (PreviewMode::Split, "split")] {
        let stored = Stored { settings: Settings { preview_mode: mode, ..Settings::default() }, ..Stored::default() };
        write(dir.path(), &stored).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(json["preview_mode"], spelling);
        assert_eq!(read(dir.path()).unwrap().settings.preview_mode, mode, "{spelling} did not read back");
    }
}

#[test]
fn a_file_that_predates_the_comparison_reads_side_by_side() {
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), br#"{"autopilot": false, "processor": "CUDA"}"#).unwrap();

    let stored = read(dir.path()).unwrap();
    assert_eq!(stored.settings.preview_mode, PreviewMode::Side);
    assert!(!stored.settings.autopilot);
    assert_eq!(stored.settings.processor, ExecutionProvider::Cuda);
}

#[test]
fn an_unknown_comparison_reads_side_by_side_and_keeps_the_other_settings() {
    let dir = temp_dir();
    std::fs::write(
        dir.path().join(FILE),
        br#"{"autopilot": false, "processor": "CUDA", "preview_mode": "zoom", "tensorrt_asked": true}"#,
    )
    .unwrap();

    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let warnings = Warnings::default();
    let stored = tracing::subscriber::with_default(warnings.clone(), || {
        tracing::callsite::rebuild_interest_cache();
        read(dir.path()).unwrap()
    });

    assert_eq!(
        stored,
        Stored {
            settings: Settings {
                autopilot: false,
                processor: ExecutionProvider::Cuda,
                preview_mode: PreviewMode::Side,
                ..Settings::default()
            },
            tensorrt_asked: true,
            ..Stored::default()
        }
    );
    assert_eq!(warnings.0.load(Ordering::SeqCst), 1, "the unknown comparison was not reported");
}

/// What the file holds besides the field under test, so each test can check those survive it.
const OTHERS: &str = r#""autopilot": false, "processor": "CUDA", "preview_mode": "split", "tensorrt_asked": true"#;

/// Reads a file of [`OTHERS`] and `field`, counting the warnings the read raised.
fn read_with(field: &str) -> (Stored, usize) {
    let dir = temp_dir();
    let json = if field.is_empty() { format!("{{{OTHERS}}}") } else { format!("{{{OTHERS}, {field}}}") };
    std::fs::write(dir.path().join(FILE), json).unwrap();

    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let warnings = Warnings::default();
    let stored = tracing::subscriber::with_default(warnings.clone(), || {
        tracing::callsite::rebuild_interest_cache();
        read(dir.path()).unwrap()
    });
    (stored, warnings.0.load(Ordering::SeqCst))
}

/// The settings [`OTHERS`] spells, with the three newer preferences as given.
fn others_with(language: Option<Language>, background: Background, analytics: bool) -> Stored {
    Stored {
        settings: Settings {
            autopilot: false,
            processor: ExecutionProvider::Cuda,
            preview_mode: PreviewMode::Split,
            language,
            background,
            analytics,
            ..Settings::default()
        },
        tensorrt_asked: true,
        ..Stored::default()
    }
}

#[test]
fn a_missing_unknown_or_mistyped_language_is_no_choice_and_keeps_the_rest() {
    for (field, warned) in [
        ("", 0),
        (r#""language": null"#, 0),
        (r#""language": "xx""#, 1),
        (r#""language": "pt-BR""#, 1),
        (r#""language": 7"#, 1),
    ] {
        let (stored, warnings) = read_with(field);
        assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
        assert_eq!(warnings, warned, "{field}");
    }

    let (stored, _) = read_with(r#""language": "de""#);
    assert_eq!(stored, others_with(Language::from_tag("de"), Background::Particles, true));
}

#[test]
fn a_missing_unknown_or_mistyped_background_is_the_particle_field_and_keeps_the_rest() {
    for (field, warned) in [
        ("", 0),
        (r#""background": "stars""#, 1),
        (r#""background": true"#, 1),
        (r#""background": null"#, 1),
    ] {
        let (stored, warnings) = read_with(field);
        assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
        assert_eq!(warnings, warned, "{field}");
    }

    let (stored, _) = read_with(r#""background": "dotted""#);
    assert_eq!(stored, others_with(None, Background::Dotted, true));
}

#[test]
fn a_missing_or_mistyped_analytics_choice_is_on_and_keeps_the_rest() {
    for (field, warned) in [("", 0), (r#""analytics": "no""#, 1), (r#""analytics": 0"#, 1)] {
        let (stored, warnings) = read_with(field);
        assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
        assert_eq!(warnings, warned, "{field}");
    }

    let (stored, _) = read_with(r#""analytics": false"#);
    assert_eq!(stored, others_with(None, Background::Particles, false));
}

#[test]
fn each_background_and_analytics_choice_is_written_in_the_stored_spelling() {
    let dir = temp_dir();

    for (background, spelling) in [(Background::Particles, "particles"), (Background::Dotted, "dotted")] {
        for analytics in [true, false] {
            let stored =
                Stored { settings: Settings { background, analytics, ..Settings::default() }, ..Stored::default() };
            write(dir.path(), &stored).unwrap();

            let json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
            assert_eq!(json["background"], spelling);
            assert_eq!(json["analytics"], analytics);
            assert_eq!(read(dir.path()).unwrap(), stored);
        }
    }
}

#[test]
fn no_language_chosen_writes_none() {
    let dir = temp_dir();
    write(dir.path(), &Stored::default()).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert!(json.get("language").is_none(), "an unchosen language was written: {json}");
}

#[test]
fn a_file_that_predates_the_processor_keeps_autopilot_and_was_never_asked() {
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), br#"{"autopilot": false}"#).unwrap();

    let stored = read(dir.path()).unwrap();
    assert!(!stored.settings.autopilot);
    assert_eq!(stored.settings.processor, ExecutionProvider::Auto);
    assert!(!stored.tensorrt_asked);
}

#[test]
fn a_missing_unknown_or_mistyped_processor_is_automatic_and_keeps_the_rest() {
    // `OTHERS` spells the processor as CUDA, so each case here writes the file without it.
    let others = r#""autopilot": false, "preview_mode": "split", "language": "de", "background": "dotted", "analytics": false, "tensorrt_asked": true"#;
    for (field, warned) in [
        ("", 0),
        (r#", "processor": "Abacus""#, 1),
        (r#", "processor": 7"#, 1),
        (r#", "processor": null"#, 1),
    ] {
        let dir = temp_dir();
        std::fs::write(dir.path().join(FILE), format!("{{{others}{field}}}")).unwrap();

        let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let warnings = Warnings::default();
        let stored = tracing::subscriber::with_default(warnings.clone(), || {
            tracing::callsite::rebuild_interest_cache();
            read(dir.path()).unwrap()
        });

        assert_eq!(
            stored,
            Stored {
                settings: Settings {
                    autopilot: false,
                    processor: ExecutionProvider::Auto,
                    preview_mode: PreviewMode::Split,
                    language: Language::from_tag("de"),
                    background: Background::Dotted,
                    analytics: false,
                    ..Settings::default()
                },
                tensorrt_asked: true,
                ..Stored::default()
            },
            "{field}"
        );
        assert_eq!(warnings.0.load(Ordering::SeqCst), warned, "{field}");
    }
}

#[test]
fn unreadable_model_choices_and_exclusions_keep_the_rest_of_the_file() {
    use opai::{Family, Precision};

    let others = r#""autopilot": false, "processor": "CUDA", "preview_mode": "split", "language": "de", "background": "dotted", "analytics": false, "tensorrt_asked": true"#;
    let dir = temp_dir();
    std::fs::write(
            dir.path().join(FILE),
            format!(
                r#"{{{others}, "models": {{"denoise": "gothenburg_fp16", "sharpen": "abacus_fp32", "detection": "newyork_fp32"}}, "autopilot_excluded": ["upscale", "detection", 7]}}"#
            ),
        )
        .unwrap();

    let stored = read(dir.path()).unwrap();
    let settings = stored.settings;
    assert_eq!(
        (settings.autopilot, settings.processor, settings.preview_mode, settings.language),
        (false, ExecutionProvider::Cuda, PreviewMode::Split, Language::from_tag("de"))
    );
    assert_eq!(
        (settings.background, settings.analytics, stored.tensorrt_asked),
        (Background::Dotted, false, true)
    );

    let denoise = settings.models.get(Family::Denoise).expect("the readable choice was dropped");
    assert_eq!((denoise.codename, denoise.precision), ("gothenburg", Precision::Fp16));
    assert_eq!(settings.models.get(Family::Sharpen), None);
    assert_eq!(settings.autopilot_excluded.iter().collect::<Vec<_>>(), [Family::Upscale]);

    // And a field of the wrong shape costs only itself.
    std::fs::write(
        dir.path().join(FILE),
        format!(r#"{{{others}, "models": ["denoise"], "autopilot_excluded": "upscale"}}"#),
    )
    .unwrap();
    let stored = read(dir.path()).unwrap();
    assert!(stored.settings.models.is_empty() && stored.settings.autopilot_excluded.is_empty());
    assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
}

#[test]
fn export_qualities_round_trip_and_an_unusable_one_keeps_the_rest_of_the_file() {
    use opai::export::ExportFormat;

    let dir = temp_dir();
    let mut stored = autopilot(false);
    stored.settings.quality.set(ExportFormat::Jpeg, Some(42));
    stored.tensorrt_asked = true;
    write(dir.path(), &stored).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!(json["quality"], serde_json::json!({"jpeg": 42}));
    assert_eq!(read(dir.path()).unwrap(), stored);

    let others = r#""autopilot": false, "processor": "CUDA", "language": "de", "tensorrt_asked": true"#;
    for bad in [
        r#""bogus": 50"#,
        r#""png": 50"#,
        r#""webp": "90""#,
        r#""webp": 0"#,
        r#""webp": 101"#,
        r#""webp": -5"#,
        r#""webp": null"#,
    ] {
        std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "quality": {{"jpeg": 42, {bad}}}}}"#)).unwrap();

        let stored = read(dir.path()).unwrap();
        let settings = stored.settings;
        assert_eq!(export::quality_for(&settings.quality, ExportFormat::Jpeg), Some(42), "{bad}");
        assert_eq!(export::quality_for(&settings.quality, ExportFormat::Webp), Some(75), "{bad}");
        assert_eq!(
            (settings.autopilot, settings.processor, settings.language, stored.tensorrt_asked),
            (false, ExecutionProvider::Cuda, Language::from_tag("de"), true),
            "{bad}"
        );
    }

    // A record of the wrong shape costs only itself.
    std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "quality": [42]}}"#)).unwrap();
    let stored = read(dir.path()).unwrap();
    assert!(stored.settings.quality.is_empty());
    assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
}

#[test]
fn the_metadata_preferences_round_trip_and_a_file_without_them_keeps_all_but_the_location() {
    use opai::export::MetadataChoice;

    let dir = temp_dir();
    let stored = Stored {
        settings: Settings { metadata: MetadataChoice::None, remove_location: false, ..Settings::default() },
        ..Stored::default()
    };
    write(dir.path(), &stored).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!((json["metadata"].clone(), json["remove_location"].clone()), ("none".into(), false.into()));
    assert_eq!(read(dir.path()).unwrap(), stored);

    let (stored, warnings) = read_with("");
    assert_eq!(
        (stored.settings.metadata, stored.settings.remove_location, warnings),
        (MetadataChoice::Keep, true, 0)
    );
}

#[test]
fn unusable_metadata_preferences_read_as_the_defaults_and_keep_the_rest() {
    use opai::export::MetadataChoice;

    for bad in ["\"gps\"", "3", "null", "[false]"] {
        let (stored, warnings) = read_with(&format!(r#""metadata": {bad}, "remove_location": {bad}"#));
        let settings = stored.settings;
        assert_eq!((settings.metadata, settings.remove_location), (MetadataChoice::Keep, true), "{bad}");
        assert_eq!(warnings, 2, "{bad}");
        assert_eq!((settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true), "{bad}");
    }
}

#[test]
fn the_auto_delete_preferences_round_trip_and_a_file_without_them_reads_on_and_30() {
    let dir = temp_dir();
    let stored = Stored {
        settings: Settings { auto_delete: false, auto_delete_days: 90, ..Settings::default() },
        tensorrt_asked: true,
        ..Stored::default()
    };
    write(dir.path(), &stored).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!((json["auto_delete"].clone(), json["auto_delete_days"].clone()), (false.into(), 90.into()));
    assert_eq!(read(dir.path()).unwrap(), stored);

    let (stored, warnings) = read_with("");
    assert_eq!((stored.settings.auto_delete, stored.settings.auto_delete_days, warnings), (true, 30, 0));
}

#[test]
fn unusable_auto_delete_preferences_read_as_the_defaults_and_keep_the_rest() {
    let others = r#""autopilot": false, "processor": "CUDA", "models": {"denoise": "gothenburg_fp16"}, "quality": {"jpeg": 42}, "tensorrt_asked": true"#;
    for bad in ["\"yes\"", "0", "366", "-1", "null"] {
        let dir = temp_dir();
        std::fs::write(
            dir.path().join(FILE),
            format!(r#"{{{others}, "auto_delete": {bad}, "auto_delete_days": {bad}}}"#),
        )
        .unwrap();

        let stored = read(dir.path()).unwrap();
        let settings = stored.settings;
        assert_eq!((settings.auto_delete, settings.auto_delete_days), (true, 30), "{bad}");
        assert!(stored.tensorrt_asked, "{bad}");
        assert_eq!(settings.processor, ExecutionProvider::Cuda, "{bad}");
        assert!(settings.models.get(opai::Family::Denoise).is_some(), "{bad}: the models were dropped");
        assert_eq!(
            export::quality_for(&settings.quality, opai::export::ExportFormat::Jpeg),
            Some(42),
            "{bad}: the qualities were dropped"
        );
    }

    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), format!(r#"{{{others}, "auto_delete_days": 29.6}}"#)).unwrap();
    assert_eq!(read(dir.path()).unwrap().settings.auto_delete_days, 30);
}

#[test]
fn no_export_quality_chosen_writes_none() {
    let dir = temp_dir();
    write(dir.path(), &Stored::default()).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert!(json.get("quality").is_none(), "an empty record was written: {json}");
}

#[test]
fn every_processor_round_trips_in_its_stable_spelling() {
    let dir = temp_dir();

    for processor in ExecutionProvider::ALL {
        let stored = Stored { settings: Settings { processor, ..Settings::default() }, ..Stored::default() };
        write(dir.path(), &stored).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(json["processor"], processor.as_str(), "{processor:?}");
        assert_eq!(read(dir.path()).unwrap(), stored, "{processor:?}");
    }
}

#[test]
fn a_malformed_file_gives_the_defaults_and_a_warning() {
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), b"{\"autopilot\": fal").unwrap();

    assert_eq!(read(dir.path()).unwrap_err().kind(), io::ErrorKind::InvalidData);

    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let warnings = Warnings::default();
    let stored = tracing::subscriber::with_default(warnings.clone(), || {
        tracing::callsite::rebuild_interest_cache();
        load(dir.path())
    });

    assert_eq!(stored, Stored::default());
    assert_eq!(warnings.0.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{\"autopilot\": fal", "the file was rewritten");
}

#[test]
fn a_file_of_the_wrong_shape_is_malformed() {
    // Not an object: no field can be read leniently out of it. (A single mistyped field is read leniently: see
    // `a_mistyped_boolean_costs_only_itself`.)
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), b"[]").unwrap();

    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    assert_eq!(load(dir.path()), Stored::default());
}

#[test]
fn unknown_fields_are_ignored_and_absent_ones_default() {
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), br#"{"autopilot": false, "watermark": {"text": "x"}}"#).unwrap();
    assert_eq!(read(dir.path()).unwrap(), autopilot(false));

    std::fs::write(dir.path().join(FILE), b"{}").unwrap();
    assert_eq!(read(dir.path()).unwrap(), autopilot(true));
}

#[test]
fn a_write_leaves_only_the_settings_file() {
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), br#"{"autopilot": true}"#).unwrap();

    write(dir.path(), &autopilot(false)).unwrap();

    let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(entries, [FILE]);
    assert_eq!(read(dir.path()).unwrap(), autopilot(false));
}

#[test]
fn a_failed_write_leaves_the_previous_file_and_no_temp_file() {
    let dir = temp_dir();
    let target = dir.path().join(FILE);
    // A directory where the file should be: the rename over it fails on every platform.
    std::fs::create_dir(&target).unwrap();

    assert!(write(dir.path(), &autopilot(false)).is_err());

    let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(entries, [FILE]);
    assert!(target.is_dir());
}

#[test]
fn only_the_newest_queued_value_is_written() {
    let _serial = ordered_writes();
    let dir = temp_dir();

    queue_write(dir.path().to_path_buf(), autopilot(true));
    queue_write(dir.path().to_path_buf(), autopilot(false));
    flush_writes();

    assert_eq!(read(dir.path()).unwrap(), autopilot(false));
}

#[test]
fn a_failed_write_is_superseded_by_the_next_one() {
    let _serial = ordered_writes();
    let dir = temp_dir();
    let missing = dir.path().join("not-yet");

    queue_write(missing.clone(), autopilot(false));
    flush_writes();
    assert!(!missing.join(FILE).exists());

    std::fs::create_dir(&missing).unwrap();
    queue_write(missing.clone(), autopilot(false));
    flush_writes();
    assert_eq!(read(&missing).unwrap(), autopilot(false));
}

#[test]
fn a_mistyped_boolean_costs_only_itself() {
    // Reaches `lenient_or`'s warning, which the counting tests share.
    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir();
    let json = r#"{ "autopilot": "yes", "analytics": false, "tensorrt_asked": 1, "background": "dotted" }"#;
    std::fs::write(dir.path().join(FILE), json).unwrap();

    let stored = read(dir.path()).unwrap();
    assert!(stored.settings.autopilot);
    assert!(!stored.settings.analytics, "the rest of the file was lost");
    assert_eq!(stored.settings.background, Background::Dotted);
    assert!(!stored.tensorrt_asked);
}

#[test]
fn a_malformed_file_is_backed_up_before_the_defaults_replace_it() {
    let _serial = LOAD_WARNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = temp_dir();
    std::fs::write(dir.path().join(FILE), "{ not json").unwrap();

    assert_eq!(load(dir.path()), Stored::default());
    assert_eq!(std::fs::read_to_string(dir.path().join(BACKUP)).unwrap(), "{ not json");
}

#[test]
fn a_file_without_export_choices_reads_the_defaults_and_writes_none() {
    let (stored, warnings) = read_with("");
    assert_eq!((stored.export, warnings), (ExportChoices::default(), 0));

    let dir = temp_dir();
    write(dir.path(), &Stored::default()).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert!(json.get("export").is_none(), "default export choices were written: {json}");
}

#[test]
fn export_choices_round_trip_and_an_unusable_one_keeps_the_rest_of_the_file() {
    use opai::export::{ExportFormat, FormatChoice};

    let (stored, _) = read_with(r#""export": {"format": "webp", "suffix": "-opai"}"#);
    let expected = ExportChoices {
        suffix: "-opai".into(),
        format: FormatChoice::Format(ExportFormat::Webp),
        ..ExportChoices::default()
    };
    assert_eq!(stored.export, expected);
    assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));

    let dir = temp_dir();
    write(dir.path(), &stored).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!(
        json["export"],
        serde_json::json!({"prefix": "", "suffix": "-opai", "overwrite": false, "format": "webp"})
    );
    assert_eq!(read(dir.path()).unwrap(), stored);

    // A malformed field costs only itself, and a record of the wrong shape only the record.
    let (stored, warnings) = read_with(r#""export": {"format": "bogus", "suffix": "-opai", "overwrite": "yes"}"#);
    assert_eq!(stored.export, ExportChoices { suffix: "-opai".into(), ..ExportChoices::default() });
    assert_eq!(warnings, 2);
    // The metadata choices an earlier export dialog kept here are ignored: they are the Settings dialog's now.
    let (stored, warnings) =
        read_with(r#""export": {"suffix": "-opai", "metadata": "none", "remove_location": false}"#);
    assert_eq!(stored.export, ExportChoices { suffix: "-opai".into(), ..ExportChoices::default() });
    assert_eq!((stored.settings.metadata, stored.settings.remove_location), (Default::default(), true));
    assert_eq!(warnings, 0);
    let (stored, warnings) = read_with(r#""export": 5"#);
    assert_eq!((stored.export, warnings), (ExportChoices::default(), 1));
    assert_eq!((stored.settings.processor, stored.tensorrt_asked), (ExecutionProvider::Cuda, true));
}

#[test]
fn a_missing_or_mistyped_window_choice_is_on_and_keeps_the_rest() {
    for (field, warned) in [("", 0), (r#""remember_window": "no""#, 1), (r#""remember_window": 0"#, 1)] {
        let (stored, warnings) = read_with(field);
        assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
        assert!(stored.settings.remember_window, "{field}");
        assert_eq!(warnings, warned, "{field}");
    }
}

#[test]
fn the_window_choice_round_trips() {
    let dir = temp_dir();
    for remember_window in [false, true] {
        let stored = Stored { settings: Settings { remember_window, ..Settings::default() }, ..Stored::default() };
        write(dir.path(), &stored).unwrap();

        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(json["remember_window"], remember_window);
        assert_eq!(read(dir.path()).unwrap(), stored);
    }
}

const PLACED: WindowPlacement = WindowPlacement { x: -40, y: 25, width: 1600, height: 900, maximized: true };

#[test]
fn the_window_placement_round_trips_and_none_writes_nothing() {
    let dir = temp_dir();
    let stored = Stored { window: Some(PLACED), ..autopilot(false) };
    write(dir.path(), &stored).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert_eq!(
        json["window"],
        serde_json::json!({"x": -40, "y": 25, "width": 1600, "height": 900, "maximized": true})
    );
    assert_eq!(read(dir.path()).unwrap(), stored);

    write(dir.path(), &Stored::default()).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert!(json.get("window").is_none(), "no placement was written as something: {json}");
}

#[test]
fn a_file_without_a_window_placement_loads_unchanged() {
    let (stored, warnings) = read_with("");
    assert_eq!((stored.window, warnings), (None, 0));
    assert_eq!(stored, others_with(None, Background::Particles, true));
}

#[test]
fn a_malformed_window_placement_is_none_and_keeps_the_rest() {
    for field in [
        r#""window": 5"#,
        r#""window": {"x": 1, "y": 2}"#,
        r#""window": {"x": "1", "y": 2, "width": 1600, "height": 900, "maximized": false}"#,
        r#""window": {"x": 1.5, "y": 2, "width": 1600, "height": 900, "maximized": false}"#,
    ] {
        let (stored, warnings) = read_with(field);
        assert_eq!(stored, others_with(None, Background::Particles, true), "{field}");
        assert_eq!(warnings, 1, "{field}");
    }
    let (stored, warnings) = read_with(r#""window": null"#);
    assert_eq!((stored.window, warnings), (None, 0));
}

/// The settings loaded from a fresh directory, with what was written there readable after each step.
fn store(cx: &mut TestAppContext) -> rust_sak::fs::TempDir {
    let dir = temp_dir();
    let path = dir.path().to_path_buf();
    cx.update(|cx| init_in(cx, Some(path)));
    dir
}

#[gpui::test]
fn yes_records_the_automatic_processor_and_the_answer_even_when_already_automatic(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = store(cx);
    assert_eq!(cx.update(|cx| get(cx).processor), ExecutionProvider::Auto);

    cx.update(|cx| answer_tensorrt(cx, true));
    cx.run_until_parked();

    assert!(cx.update(|cx| tensorrt_asked(cx)));
    let written = read(dir.path()).unwrap();
    assert_eq!(written.settings.processor, ExecutionProvider::Auto);
    assert!(written.tensorrt_asked, "the answer was not written");
}

#[gpui::test]
fn no_records_cuda_and_the_answer(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = store(cx);

    cx.update(|cx| answer_tensorrt(cx, false));
    cx.run_until_parked();

    assert_eq!(cx.update(|cx| get(cx).processor), ExecutionProvider::Cuda);
    let written = read(dir.path()).unwrap();
    assert_eq!(written.settings.processor, ExecutionProvider::Cuda);
    assert!(written.tensorrt_asked);
}

#[gpui::test]
fn resetting_the_preferences_leaves_the_answer_recorded(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = store(cx);
    cx.update(|cx| answer_tensorrt(cx, false));
    cx.run_until_parked();

    // What "Reset to defaults" will do: the preferences replaced by their defaults.
    cx.update(|cx| update(cx, |settings| *settings = Settings::default()));
    cx.run_until_parked();

    assert!(cx.update(|cx| tensorrt_asked(cx)), "the reset cleared the answer");
    let written = read(dir.path()).unwrap();
    assert_eq!(written.settings, Settings::default());
    assert!(written.tensorrt_asked, "the reset cleared the answer on disk");
}

#[gpui::test]
fn export_choices_are_written_as_they_change_and_a_settings_save_leaves_them(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = store(cx);

    cx.update(|cx| update_export(cx, |choices| choices.prefix = "new-".into()));
    cx.run_until_parked();
    assert_eq!(read(dir.path()).unwrap().export.prefix, "new-", "the choice was not written as it changed");

    // What the Settings dialog's Save does: the whole of `Settings` replaced.
    cx.update(|cx| update(cx, |settings| *settings = Settings { autopilot: false, ..Settings::default() }));
    cx.run_until_parked();

    assert_eq!(
        cx.update(|cx| export_choices(cx)).prefix,
        "new-",
        "a Settings save rolled the export choices back"
    );
    let written = read(dir.path()).unwrap();
    assert_eq!((written.export.prefix.as_str(), written.settings.autopilot), ("new-", false));
}

#[gpui::test]
fn a_settings_save_leaves_the_window_placement(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = temp_dir();
    write(dir.path(), &Stored { window: Some(PLACED), ..Stored::default() }).unwrap();
    let path = dir.path().to_path_buf();
    cx.update(|cx| init_in(cx, Some(path)));

    // What the Settings dialog's Save does, and its General page's Reset: the whole of `Settings` replaced.
    cx.update(|cx| update(cx, |settings| *settings = Settings { remember_window: false, ..Settings::default() }));
    cx.run_until_parked();
    cx.update(|cx| update(cx, |settings| *settings = Settings::default()));
    cx.run_until_parked();

    assert_eq!(cx.update(|cx| window(cx)), Some(PLACED));
    assert_eq!(read(dir.path()).unwrap().window, Some(PLACED), "a Settings save touched the placement");
}

/// A view that does nothing but track its window's placement, as the shell does.
struct Tracked(#[allow(dead_code)] Subscription);

impl gpui_kit::Render for Tracked {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

#[gpui::test]
fn the_window_placement_is_recorded_on_quit_and_not_before(cx: &mut TestAppContext) {
    let _serial = ordered_writes();
    let dir = store(cx);
    let (_, window) = cx.add_window_view(|window, cx| Tracked(crate::placement::track(window, cx)));
    window.simulate_resize(gpui_kit::size(gpui_kit::px(1500.0), gpui_kit::px(840.0)));
    window.run_until_parked();
    assert_eq!(read(dir.path()).unwrap().window, None, "the placement was written before the quit");

    cx.quit();

    let written = read(dir.path()).unwrap().window.expect("the quit recorded no placement");
    assert_eq!((written.width, written.height, written.maximized), (1500, 840, false));
}

#[gpui::test]
fn a_fullscreen_window_is_recorded_at_its_restore_bounds_not_maximised(cx: &mut TestAppContext) {
    use gpui_kit::{Bounds, WindowBounds, point, px, size};

    let _serial = ordered_writes();
    let dir = store(cx);
    // The test platform's window reports only `Windowed`, so the fullscreen report is fed to the same tracker the
    // shell's bounds observer feeds, and its note passed on as the observer passes it: only GPUI's callback is
    // left out. The window first settles windowed elsewhere, so the record must come from the fullscreen report.
    let restore = Bounds::new(point(px(200.0), px(120.0)), size(px(1400.0), px(800.0)));
    let mut tracker = crate::placement::Tracker::new(None);
    let (before, turn) = tracker
        .changed(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size(px(1280.0), px(720.0)))), false);
    tracker.settled(turn.unwrap());
    cx.update(|cx| note_window(cx, before));
    let (fullscreen, turn) = tracker.changed(WindowBounds::Fullscreen(restore), false);
    assert_eq!(turn, None, "a fullscreen report waited to settle as a normal placement");
    cx.update(|cx| note_window(cx, fullscreen));

    cx.quit();

    assert_eq!(
        read(dir.path()).unwrap().window,
        Some(WindowPlacement { x: 200, y: 120, width: 1400, height: 800, maximized: false })
    );
}
