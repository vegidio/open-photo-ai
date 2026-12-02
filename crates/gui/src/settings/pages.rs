//! The settings surface's pages: one table read by the nav, the page header and Reset to defaults, so the three cannot
//! disagree about which page a preference is on. `gui_tauri`'s `features/settings/pages.ts`.
//!
//! A later slice adds a page by adding a row here and a body in [`super::dialog`]; the nav draws whatever the table
//! holds.

use super::Settings;
use crate::assets::icon;

/// Which page is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    /// Screen 17: the language and analytics, the preview background, and the logs.
    General,
    /// A second page for the tests that move between pages, which this slice's table has only one of.
    #[cfg(test)]
    Test,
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
pub const PAGES: &[Page] = &[Page {
    id: PageId::General,
    icon: icon::SLIDERS_HORIZONTAL,
    title: "settings.pages.general.title",
    description: "settings.pages.general.description",
    fields: &[Field::Language, Field::Background, Field::Analytics],
}];

/// [`PAGES`] with a second, empty page after General, for the tests that move between pages.
#[cfg(test)]
pub const TEST_PAGES: &[Page] = &[
    PAGES[0],
    Page {
        id: PageId::Test,
        icon: icon::SLIDERS_HORIZONTAL,
        title: "settings.title",
        description: "settings.title",
        fields: &[],
    },
];

/// A preference the settings surface holds. Exhaustive: a preference added to the surface is added here, and the test
/// below fails until it is on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Language,
    Background,
    Analytics,
}

impl Field {
    /// Every field, for the check that each is on exactly one page.
    #[cfg(test)]
    pub const ALL: [Self; 3] = [Self::Language, Self::Background, Self::Analytics];

    /// Puts this field of `settings` back to its default.
    pub fn reset(self, settings: &mut Settings) {
        self.copy(&Settings::default(), settings);
    }

    /// Copies this field from `from` into `to`.
    pub fn copy(self, from: &Settings, to: &mut Settings) {
        match self {
            Self::Language => to.language = from.language,
            Self::Background => to.background = from.background,
            Self::Analytics => to.analytics = from.analytics,
        }
    }
}

/// `applied` with every field the surface holds taken from `draft`, and nothing else.
///
/// So a preference outside the surface that changed while the dialog was open (Autopilot, which the TensorRT question
/// can also change) is not overwritten by the stale copy the draft was taken from.
pub fn merge(applied: Settings, draft: &Settings) -> Settings {
    PAGES.iter().flat_map(|page| page.fields).fold(applied, |mut merged, field| {
        field.copy(draft, &mut merged);
        merged
    })
}

/// The page with `id` in `pages`, or the first if it is not there.
pub fn page(pages: &'static [Page], id: PageId) -> &'static Page {
    pages.iter().find(|page| page.id == id).unwrap_or(&pages[0])
}

#[cfg(test)]
mod tests {
    use opai::ExecutionProvider;

    use super::*;
    use crate::i18n::Language;
    use crate::preview::PreviewMode;
    use crate::settings::Background;

    /// Settings with every field away from its default.
    fn changed() -> Settings {
        Settings {
            autopilot: false,
            processor: ExecutionProvider::Cuda,
            preview_mode: PreviewMode::Split,
            language: Language::from_tag("de"),
            background: Background::Dotted,
            analytics: false,
        }
    }

    #[test]
    fn every_field_is_on_exactly_one_page() {
        for field in Field::ALL {
            let pages = PAGES.iter().filter(|page| page.fields.contains(&field)).count();
            assert_eq!(pages, 1, "{field:?} is on {pages} pages");
        }
    }

    #[test]
    fn the_surface_opens_on_general() {
        assert_eq!(PAGES[0].id, PageId::General);
    }

    #[test]
    fn resetting_general_restores_its_defaults_and_nothing_else() {
        let mut settings = changed();
        for field in page(PAGES, PageId::General).fields {
            field.reset(&mut settings);
        }

        assert_eq!(
            settings,
            Settings { language: None, background: Background::Particles, analytics: true, ..changed() }
        );
    }

    #[test]
    fn merge_copies_only_the_surfaces_fields() {
        let draft = changed();
        let applied = Settings::default();

        assert_eq!(
            merge(applied, &draft),
            Settings { language: draft.language, background: draft.background, analytics: draft.analytics, ..applied }
        );
    }
}
