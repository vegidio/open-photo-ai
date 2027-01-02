//! The settings surface's pages: one table read by the nav, the page header and Reset to defaults, so the three cannot
//! disagree about which page a preference is on.
//!
//! A new page is added by adding a row here and a body in [`super::dialog`]; the nav draws whatever the table
//! holds.

use super::Settings;
use crate::assets::icon;

/// Which page is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    /// Screen 17: the language, the window and analytics, the preview background, and the logs.
    General,
    /// Screen 17b: the processor the AI models run on.
    Performance,
    /// Screen 17c: each enhancement's default model, and whether Autopilot may suggest it.
    Enhancements,
    /// Screen 17e: the disk the image cache and the models take, and when unused models are deleted.
    Storage,
    /// Screen 18d: the quality each lossy export format is written at, and the metadata exported files keep.
    Export,
}

/// One page: what the nav draws for it, what its header says, and the preferences it holds.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub id: PageId,
    /// The nav's 16px icon, as an asset path.
    pub icon: &'static str,
    /// The catalogue key of the page's title, in the nav and the header.
    pub title: &'static str,
    /// The catalogue key of the header's one-line description.
    pub description: &'static str,
    /// The preferences this page holds: what Reset to defaults puts back while it is showing.
    pub fields: &'static [Field],
}

/// The pages, in the order the nav lists them. The surface opens on the first.
pub const PAGES: &[Page] = &[
    Page {
        id: PageId::General,
        icon: icon::SLIDERS_HORIZONTAL,
        title: "settings.pages.general.title",
        description: "settings.pages.general.description",
        fields: &[Field::Language, Field::RememberWindow, Field::Background, Field::Analytics],
    },
    Page {
        id: PageId::Performance,
        icon: icon::CPU,
        title: "settings.pages.performance.title",
        description: "settings.pages.performance.description",
        fields: &[Field::Processor],
    },
    Page {
        id: PageId::Enhancements,
        icon: icon::SPARKLES,
        title: "settings.pages.enhancements.title",
        description: "settings.pages.enhancements.description",
        fields: &[Field::Models, Field::AutopilotExcluded],
    },
    Page {
        id: PageId::Storage,
        icon: icon::HARD_DRIVE,
        title: "settings.pages.storage.title",
        description: "settings.pages.storage.description",
        fields: &[Field::AutoDelete, Field::AutoDeleteDays],
    },
    Page {
        id: PageId::Export,
        icon: icon::UPLOAD,
        title: "settings.pages.export.title",
        description: "settings.pages.export.description",
        fields: &[Field::Quality, Field::Metadata, Field::RemoveLocation],
    },
];

/// A preference the settings surface holds. Exhaustive: a preference added to the surface is added here, and the test
/// below fails until it is on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Language,
    RememberWindow,
    Background,
    Analytics,
    Processor,
    Models,
    AutopilotExcluded,
    Quality,
    Metadata,
    RemoveLocation,
    AutoDelete,
    AutoDeleteDays,
}

impl Field {
    /// Every field, for the check that each is on exactly one page.
    #[cfg(test)]
    pub const ALL: [Self; 12] = [
        Self::Language,
        Self::RememberWindow,
        Self::Background,
        Self::Analytics,
        Self::Processor,
        Self::Models,
        Self::AutopilotExcluded,
        Self::Quality,
        Self::Metadata,
        Self::RemoveLocation,
        Self::AutoDelete,
        Self::AutoDeleteDays,
    ];

    /// Puts this field of `settings` back to its default.
    pub fn reset(self, settings: &mut Settings) {
        self.copy(&Settings::default(), settings);
    }

    /// Copies this field from `from` into `to`.
    pub fn copy(self, from: &Settings, to: &mut Settings) {
        match self {
            Self::Language => to.language = from.language,
            Self::RememberWindow => to.remember_window = from.remember_window,
            Self::Background => to.background = from.background,
            Self::Analytics => to.analytics = from.analytics,
            Self::Processor => to.processor = from.processor,
            Self::Models => to.models = from.models,
            Self::AutopilotExcluded => to.autopilot_excluded = from.autopilot_excluded,
            Self::Quality => to.quality = from.quality,
            Self::Metadata => to.metadata = from.metadata,
            Self::RemoveLocation => to.remove_location = from.remove_location,
            Self::AutoDelete => to.auto_delete = from.auto_delete,
            Self::AutoDeleteDays => to.auto_delete_days = from.auto_delete_days,
        }
    }
}

/// `applied` with every field the surface holds taken from `draft`, and nothing else.
///
/// So a preference outside the surface that changed while the dialog was open (Autopilot, or the comparison the canvas
/// keeps) is not overwritten by the stale copy the draft was taken from.
pub fn merge(applied: Settings, draft: &Settings) -> Settings {
    PAGES.iter().flat_map(|page| page.fields).fold(applied, |mut merged, field| {
        field.copy(draft, &mut merged);
        merged
    })
}

/// The page with `id`.
pub fn page(id: PageId) -> &'static Page {
    PAGES.iter().find(|page| page.id == id).unwrap_or(&PAGES[0])
}

#[cfg(test)]
mod tests {
    use opai::export::{ExportFormat, MetadataChoice};
    use opai::{ExecutionProvider, Family};

    use super::*;
    use crate::i18n::Language;
    use crate::preview::PreviewMode;
    use crate::settings::Background;
    use crate::settings::enhancements::{AutopilotExcluded, ModelChoices, default_model};
    use crate::settings::export::ExportQualities;

    /// Settings with every field away from its default.
    fn changed() -> Settings {
        let mut models = ModelChoices::default();
        models.set(Family::Sharpen, default_model(Family::Sharpen));
        let mut autopilot_excluded = AutopilotExcluded::default();
        autopilot_excluded.set(Family::Upscale, true);
        let mut quality = ExportQualities::default();
        quality.set(ExportFormat::Jpeg, Some(42));

        Settings {
            autopilot: false,
            processor: ExecutionProvider::Cuda,
            preview_mode: PreviewMode::Split,
            language: Language::from_tag("de"),
            remember_window: false,
            background: Background::Dotted,
            analytics: false,
            models,
            autopilot_excluded,
            quality,
            metadata: MetadataChoice::None,
            remove_location: false,
            auto_delete: false,
            auto_delete_days: 90,
            object_removal: crate::removal::prefs::RemovalPrefs {
                brush: 90,
                ..crate::removal::prefs::RemovalPrefs::default()
            },
        }
    }

    /// `settings` with `page`'s fields reset.
    fn reset(page_id: PageId, mut settings: Settings) -> Settings {
        for field in page(page_id).fields {
            field.reset(&mut settings);
        }
        settings
    }

    #[test]
    fn every_field_is_on_exactly_one_page() {
        for field in Field::ALL {
            let pages = PAGES.iter().filter(|page| page.fields.contains(&field)).count();
            assert_eq!(pages, 1, "{field:?} is on {pages} pages");
        }
    }

    #[test]
    fn the_surface_opens_on_general_then_lists_performance_enhancements_storage_and_export() {
        assert_eq!(
            PAGES.iter().map(|page| page.id).collect::<Vec<_>>(),
            [PageId::General, PageId::Performance, PageId::Enhancements, PageId::Storage, PageId::Export]
        );
    }

    #[test]
    fn resetting_general_restores_its_defaults_and_nothing_else() {
        assert_eq!(
            reset(PageId::General, changed()),
            Settings {
                language: None,
                remember_window: true,
                background: Background::Particles,
                analytics: true,
                ..changed()
            }
        );
    }

    #[test]
    fn resetting_performance_restores_only_the_automatic_processor() {
        assert_eq!(
            reset(PageId::Performance, changed()),
            Settings { processor: ExecutionProvider::Auto, ..changed() }
        );
    }

    #[test]
    fn resetting_enhancements_restores_only_the_empty_models_and_exclusions() {
        assert_eq!(
            reset(PageId::Enhancements, changed()),
            Settings { models: ModelChoices::default(), autopilot_excluded: AutopilotExcluded::default(), ..changed() }
        );
    }

    #[test]
    fn resetting_export_empties_the_qualities_and_keeps_metadata_without_the_location() {
        assert_eq!(
            reset(PageId::Export, changed()),
            Settings {
                quality: ExportQualities::default(),
                metadata: MetadataChoice::Keep,
                remove_location: true,
                ..changed()
            }
        );
    }

    #[test]
    fn resetting_storage_restores_only_auto_delete_on_after_30_days() {
        assert_eq!(
            reset(PageId::Storage, changed()),
            Settings { auto_delete: true, auto_delete_days: 30, ..changed() }
        );
    }

    #[test]
    fn merge_copies_exactly_the_twelve_surface_fields() {
        let draft = changed();
        let applied = Settings::default();

        assert_eq!(
            merge(applied, &draft),
            Settings {
                language: draft.language,
                remember_window: draft.remember_window,
                background: draft.background,
                analytics: draft.analytics,
                processor: draft.processor,
                models: draft.models,
                autopilot_excluded: draft.autopilot_excluded,
                quality: draft.quality,
                metadata: draft.metadata,
                remove_location: draft.remove_location,
                auto_delete: draft.auto_delete,
                auto_delete_days: draft.auto_delete_days,
                ..applied
            }
        );
    }
}
