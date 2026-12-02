//! The application's asset source: its own icons under [`PREFIX`] and images under [`IMAGE_PREFIX`], ahead of Kit's.
//!
//! `gui_tauri` draws every Lucide icon at stroke 1.5 (`LucideProvider strokeWidth={1.5}`), and the empty canvas's
//! folder at 1.25. Kit ships Lucide at stroke 2, and GPUI rasterises an SVG with the stroke width written in the file, so
//! the icons this application draws are vendored with the width changed (`assets/icons/`). They live under their own
//! prefix rather than over Kit's paths, so Kit's own components keep drawing Kit's icons unchanged.
//!
//! The three preview-mode icons are the paths of `gui_tauri`'s `components/icons/preview-modes.tsx` in Lucide's 24×24
//! wrapper, which is what its `createLucideIcon` builds them into.
//!
//! The images are `gui_tauri`'s, converted once where GPUI cannot decode the original: `logo_tensorrt.webp` is
//! `gui_tauri`'s `logo_tensorrt.avif` (GPUI has no AVIF decoder) as a lossless WebP at the same 474×216, pixel for pixel
//! what the AVIF decodes to. The conversion was an authoring step, not a build one.

use std::borrow::Cow;
use std::io;

use gpui_kit::{AssetSource, Result, SharedString};

/// Where the application's own icons are served. Views draw them as `Icon::default().path(icon(NAME))`.
pub const PREFIX: &str = "icons/app/";

/// Where the application's own images are served. Views draw them as `img(NAME)`.
pub const IMAGE_PREFIX: &str = "images/app/";

/// One vendored file: its file name under its prefix and its bytes.
type Embedded = (&'static str, &'static [u8]);

/// Every image under [`IMAGE_PREFIX`].
const IMAGES: [Embedded; 1] = [("logo_tensorrt.webp", include_bytes!("../assets/images/logo_tensorrt.webp"))];

/// The names of the images this application draws, as paths for GPUI's `img`.
pub mod image {
    /// NVIDIA's TensorRT logo, 474×216: the TensorRT question's.
    pub const LOGO_TENSORRT: &str = "images/app/logo_tensorrt.webp";
}

/// Every icon under [`PREFIX`].
const ICONS: [Embedded; 35] = [
    ("chevrons-up.svg", include_bytes!("../assets/icons/chevrons-up.svg")),
    ("chevrons-down.svg", include_bytes!("../assets/icons/chevrons-down.svg")),
    ("plus.svg", include_bytes!("../assets/icons/plus.svg")),
    ("minus.svg", include_bytes!("../assets/icons/minus.svg")),
    ("upload.svg", include_bytes!("../assets/icons/upload.svg")),
    ("folder-open.svg", include_bytes!("../assets/icons/folder-open.svg")),
    ("preview-full.svg", include_bytes!("../assets/icons/preview-full.svg")),
    ("preview-side.svg", include_bytes!("../assets/icons/preview-side.svg")),
    ("preview-split.svg", include_bytes!("../assets/icons/preview-split.svg")),
    ("download.svg", include_bytes!("../assets/icons/download.svg")),
    ("info.svg", include_bytes!("../assets/icons/info.svg")),
    ("download-row.svg", include_bytes!("../assets/icons/download-row.svg")),
    ("check.svg", include_bytes!("../assets/icons/check.svg")),
    ("clock.svg", include_bytes!("../assets/icons/clock.svg")),
    ("package-open.svg", include_bytes!("../assets/icons/package-open.svg")),
    ("triangle-alert.svg", include_bytes!("../assets/icons/triangle-alert.svg")),
    ("triangle-alert-row.svg", include_bytes!("../assets/icons/triangle-alert-row.svg")),
    ("rotate-ccw.svg", include_bytes!("../assets/icons/rotate-ccw.svg")),
    ("ellipsis.svg", include_bytes!("../assets/icons/ellipsis.svg")),
    ("maximize-2.svg", include_bytes!("../assets/icons/maximize-2.svg")),
    ("chevrons-left-right.svg", include_bytes!("../assets/icons/chevrons-left-right.svg")),
    ("sliders-horizontal.svg", include_bytes!("../assets/icons/sliders-horizontal.svg")),
    ("x.svg", include_bytes!("../assets/icons/x.svg")),
    ("chevron-down.svg", include_bytes!("../assets/icons/chevron-down.svg")),
    ("check-item.svg", include_bytes!("../assets/icons/check-item.svg")),
    ("cpu.svg", include_bytes!("../assets/icons/cpu.svg")),
    ("sparkles.svg", include_bytes!("../assets/icons/sparkles.svg")),
    ("waves-horizontal.svg", include_bytes!("../assets/icons/waves-horizontal.svg")),
    ("scan-face.svg", include_bytes!("../assets/icons/scan-face.svg")),
    ("paintbrush.svg", include_bytes!("../assets/icons/paintbrush.svg")),
    ("sun.svg", include_bytes!("../assets/icons/sun.svg")),
    ("palette.svg", include_bytes!("../assets/icons/palette.svg")),
    ("triangle.svg", include_bytes!("../assets/icons/triangle.svg")),
    ("hard-drive.svg", include_bytes!("../assets/icons/hard-drive.svg")),
    ("trash-2.svg", include_bytes!("../assets/icons/trash-2.svg")),
];

/// The names of the icons this application draws, as paths for Kit's `Icon::path`.
pub mod icon {
    /// Lucide's `chevrons-up`, at stroke 1.5.
    pub const CHEVRONS_UP: &str = "icons/app/chevrons-up.svg";
    /// Lucide's `chevrons-down`, at stroke 1.5.
    #[allow(dead_code, reason = "the unfolded drawer's toggle, which arrives with the drawer's body")]
    pub const CHEVRONS_DOWN: &str = "icons/app/chevrons-down.svg";
    /// Lucide's `plus`, at stroke 1.5.
    pub const PLUS: &str = "icons/app/plus.svg";
    /// Lucide's `minus`, at stroke 1.5.
    pub const MINUS: &str = "icons/app/minus.svg";
    /// Lucide's `upload`, at stroke 1.5.
    pub const UPLOAD: &str = "icons/app/upload.svg";
    /// Lucide's `folder-open`, at stroke 1.25: the empty canvas's, the one icon `gui_tauri` draws thinner.
    pub const FOLDER_OPEN: &str = "icons/app/folder-open.svg";
    /// The enhanced result alone.
    pub const PREVIEW_FULL: &str = "icons/app/preview-full.svg";
    /// Original and enhanced side by side.
    pub const PREVIEW_SIDE: &str = "icons/app/preview-side.svg";
    /// The two overlaid behind a handle.
    pub const PREVIEW_SPLIT: &str = "icons/app/preview-split.svg";
    /// Lucide's `download`, at stroke 1.5: the setup dialog's header tile.
    pub const DOWNLOAD: &str = "icons/app/download.svg";
    /// Lucide's `info`, at stroke 1.5: the setup dialog's note.
    pub const INFO: &str = "icons/app/info.svg";
    /// Lucide's `download`, at stroke 1.75: a setup row that is downloading. A second file because GPUI rasterises the
    /// stroke width written in the file.
    pub const DOWNLOAD_ROW: &str = "icons/app/download-row.svg";
    /// Lucide's `check`, at stroke 1.75: an installed setup row.
    pub const CHECK: &str = "icons/app/check.svg";
    /// Lucide's `clock`, at stroke 1.75: a queued setup row.
    pub const CLOCK: &str = "icons/app/clock.svg";
    /// Lucide's `package-open`, at stroke 1.75: a setup row that is extracting.
    pub const PACKAGE_OPEN: &str = "icons/app/package-open.svg";
    /// Lucide's `triangle-alert`, at stroke 1.5: the failure dialog's header tile.
    pub const TRIANGLE_ALERT: &str = "icons/app/triangle-alert.svg";
    /// Lucide's `triangle-alert`, at stroke 1.75: the setup row that stopped.
    pub const TRIANGLE_ALERT_ROW: &str = "icons/app/triangle-alert-row.svg";
    /// Lucide's `rotate-ccw`, at stroke 1.75: the failure dialog's Try again.
    pub const ROTATE_CCW: &str = "icons/app/rotate-ccw.svg";
    /// Lucide's `ellipsis`, at stroke 2.75: the file options control `gui_tauri`'s `FileMenuTrigger` draws.
    pub const ELLIPSIS: &str = "icons/app/ellipsis.svg";
    /// Lucide's `maximize-2`, at stroke 1.5: the head of the navbar's dimensions comparison.
    pub const MAXIMIZE_2: &str = "icons/app/maximize-2.svg";
    /// Lucide's `chevrons-left-right`, at stroke 1.5: the split comparison's divider handle.
    pub const CHEVRONS_LEFT_RIGHT: &str = "icons/app/chevrons-left-right.svg";
    /// Lucide's `sliders-horizontal`, at stroke 1.5: the General page's.
    pub const SLIDERS_HORIZONTAL: &str = "icons/app/sliders-horizontal.svg";
    /// Lucide's `x`, at stroke 1.75: a dialog's close control, which `gui_tauri`'s `DialogTitleBar` draws heavier than
    /// the rest.
    pub const X: &str = "icons/app/x.svg";
    /// Lucide's `chevron-down`, at stroke 1.5: a select's trigger.
    pub const CHEVRON_DOWN: &str = "icons/app/chevron-down.svg";
    /// Lucide's `check`, at stroke 1.5: the chosen item of a select's menu. A second file because the setup row's is
    /// drawn at 1.75.
    pub const CHECK_ITEM: &str = "icons/app/check-item.svg";
    /// Lucide's `cpu`, at stroke 1.5: the Performance page's.
    pub const CPU: &str = "icons/app/cpu.svg";
    /// Lucide's `sparkles`, at stroke 1.5: the Enhancements page's.
    pub const SPARKLES: &str = "icons/app/sparkles.svg";
    /// Lucide's `waves`, at stroke 1.5: Denoise's. `lucide-react`'s `Waves` is an alias of `waves-horizontal`, the
    /// name Kit ships it under.
    pub const WAVES: &str = "icons/app/waves-horizontal.svg";
    /// Lucide's `scan-face`, at stroke 1.5: Face Recovery's.
    pub const SCAN_FACE: &str = "icons/app/scan-face.svg";
    /// Lucide's `paintbrush`, at stroke 1.5: Colorization's.
    pub const PAINTBRUSH: &str = "icons/app/paintbrush.svg";
    /// Lucide's `sun`, at stroke 1.5: Light Adjustment's.
    pub const SUN: &str = "icons/app/sun.svg";
    /// Lucide's `palette`, at stroke 1.5: Color Balance's.
    pub const PALETTE: &str = "icons/app/palette.svg";
    /// Lucide's `triangle`, at stroke 1.5: Sharpen's.
    pub const TRIANGLE: &str = "icons/app/triangle.svg";
    /// Lucide's `hard-drive`, at stroke 1.5: the Storage page's.
    pub const HARD_DRIVE: &str = "icons/app/hard-drive.svg";
    /// Lucide's `trash-2`, at stroke 1.5: a model row's delete control and the delete confirmation's icon. Kit does not
    /// ship it, so it is Lucide's own file at the application's stroke.
    pub const TRASH_2: &str = "icons/app/trash-2.svg";
}

/// The application's own files, each prefix with what it serves.
const OURS: [(&str, &[Embedded]); 2] = [(PREFIX, &ICONS), (IMAGE_PREFIX, &IMAGES)];

/// Answers [`PREFIX`] and [`IMAGE_PREFIX`] from the embedded files and every other path from Kit's
/// [`gpui_kit::assets::Assets`].
#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let Some((name, files)) = OURS.iter().find_map(|(prefix, files)| Some((path.strip_prefix(prefix)?, *files)))
        else {
            return gpui_kit::assets::Assets.load(path);
        };
        match files.iter().find(|(file, _)| *file == name) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            // An error rather than `Ok(None)`, as Kit's own source answers a path it does not have.
            None => {
                Err(io::Error::new(io::ErrorKind::NotFound, format!("could not find asset at path \"{path}\"")).into())
            }
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let ours = OURS
            .iter()
            .flat_map(|(prefix, files)| files.iter().map(move |(file, _)| format!("{prefix}{file}")))
            .filter(|full| full.starts_with(path));
        let mut paths: Vec<SharedString> = ours.map(Into::into).collect();
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{AssetSource, DevicePixels, Image, ImageFormat, SvgRenderer, size};

    use super::{AppAssets, ICONS, IMAGE_PREFIX, IMAGES, PREFIX, icon, image};

    /// The stroke width written into an SVG's root element.
    fn stroke_width(svg: &str) -> &str {
        let start = svg.find("stroke-width=\"").expect("the icon sets a stroke width") + "stroke-width=\"".len();
        let end = svg[start..].find('"').unwrap();
        &svg[start..start + end]
    }

    #[test]
    fn every_icon_loads_and_parses_as_svg() {
        let renderer = SvgRenderer::new(Arc::new(AppAssets));

        for path in [
            icon::CHEVRONS_UP,
            icon::CHEVRONS_DOWN,
            icon::PLUS,
            icon::MINUS,
            icon::UPLOAD,
            icon::FOLDER_OPEN,
            icon::PREVIEW_FULL,
            icon::PREVIEW_SIDE,
            icon::PREVIEW_SPLIT,
            icon::DOWNLOAD,
            icon::INFO,
            icon::DOWNLOAD_ROW,
            icon::CHECK,
            icon::CLOCK,
            icon::PACKAGE_OPEN,
            icon::TRIANGLE_ALERT,
            icon::TRIANGLE_ALERT_ROW,
            icon::ROTATE_CCW,
            icon::CHEVRONS_LEFT_RIGHT,
            icon::SLIDERS_HORIZONTAL,
            icon::X,
            icon::CHEVRON_DOWN,
            icon::CHECK_ITEM,
            icon::CPU,
            icon::SPARKLES,
            icon::WAVES,
            icon::SCAN_FACE,
            icon::PAINTBRUSH,
            icon::SUN,
            icon::PALETTE,
            icon::TRIANGLE,
            icon::HARD_DRIVE,
            icon::TRASH_2,
        ] {
            let bytes = AppAssets.load(path).unwrap().unwrap_or_else(|| panic!("{path} is not served"));
            assert!(renderer.parse_svg(&bytes).is_ok(), "{path} does not parse as SVG");
        }
    }

    #[test]
    fn listing_the_prefix_returns_every_icon() {
        let mut listed: Vec<String> = AppAssets.list(PREFIX).unwrap().into_iter().map(|p| p.to_string()).collect();
        listed.sort();

        let mut expected: Vec<String> = ICONS.iter().map(|(file, _)| format!("{PREFIX}{file}")).collect();
        expected.sort();

        assert_eq!(listed, expected);
    }

    #[test]
    fn the_tensorrt_logo_is_served_and_decodes_as_a_474_by_216_webp() {
        let bytes = AppAssets.load(image::LOGO_TENSORRT).unwrap().expect("the logo is served");
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WEBPVP8L", "not a lossless WebP");

        let decoded = Image::from_bytes(ImageFormat::Webp, bytes.into_owned())
            .to_image_data(SvgRenderer::new(Arc::new(AppAssets)))
            .expect("the logo decodes");
        assert_eq!(decoded.size(0), size(DevicePixels(474), DevicePixels(216)));
    }

    #[test]
    fn listing_the_image_prefix_returns_every_image() {
        let listed: Vec<String> = AppAssets.list(IMAGE_PREFIX).unwrap().into_iter().map(|p| p.to_string()).collect();
        let expected: Vec<String> = IMAGES.iter().map(|(file, _)| format!("{IMAGE_PREFIX}{file}")).collect();
        assert_eq!(listed, expected);
    }

    #[test]
    fn an_unknown_app_image_is_an_error() {
        assert!(AppAssets.load("images/app/nope.webp").is_err());
    }

    #[test]
    fn a_kit_path_still_loads() {
        let check = AppAssets.load("icons/check.svg").unwrap().expect("Kit's check icon");
        assert_eq!(check, gpui_kit::assets::Assets.load("icons/check.svg").unwrap().unwrap());
    }

    #[test]
    fn an_unknown_app_icon_is_an_error() {
        assert!(AppAssets.load("icons/app/nope.svg").is_err());
    }

    #[test]
    fn each_lucide_copy_differs_from_kit_only_in_stroke_width() {
        for (file, width) in [
            ("chevrons-up.svg", "1.5"),
            ("chevrons-down.svg", "1.5"),
            ("plus.svg", "1.5"),
            ("minus.svg", "1.5"),
            ("upload.svg", "1.5"),
            ("folder-open.svg", "1.25"),
            ("download.svg", "1.5"),
            ("info.svg", "1.5"),
            ("check.svg", "1.75"),
            ("clock.svg", "1.75"),
            ("package-open.svg", "1.75"),
            // The row's copy of `download`, under its own name.
            ("download-row.svg", "1.75"),
            ("triangle-alert.svg", "1.5"),
            ("triangle-alert-row.svg", "1.75"),
            ("rotate-ccw.svg", "1.75"),
            ("ellipsis.svg", "2.75"),
            ("maximize-2.svg", "1.5"),
            ("chevrons-left-right.svg", "1.5"),
            ("sliders-horizontal.svg", "1.5"),
            ("x.svg", "1.75"),
            ("chevron-down.svg", "1.5"),
            // The select's copy of `check`, under its own name.
            ("check-item.svg", "1.5"),
            ("cpu.svg", "1.5"),
            ("sparkles.svg", "1.5"),
            ("waves-horizontal.svg", "1.5"),
            ("scan-face.svg", "1.5"),
            ("paintbrush.svg", "1.5"),
            ("sun.svg", "1.5"),
            ("palette.svg", "1.5"),
            ("triangle.svg", "1.5"),
            ("hard-drive.svg", "1.5"),
        ] {
            let ours =
                String::from_utf8(AppAssets.load(&format!("{PREFIX}{file}")).unwrap().unwrap().into_owned()).unwrap();
            let kit_file = file.replace("-row", "").replace("-item", "");
            let kit = gpui_kit::assets::AllAssets.load(&format!("icons/{kit_file}")).unwrap().unwrap();
            let kit = String::from_utf8(kit.into_owned()).unwrap();

            assert_eq!(stroke_width(&ours), width, "{file}");
            assert_eq!(stroke_width(&kit), "2", "{file}: Kit's stroke changed");
            assert_eq!(
                ours.replacen(&format!("stroke-width=\"{width}\""), "stroke-width=\"2\"", 1),
                kit,
                "{file} differs from Kit's in more than its stroke width"
            );
        }
    }

    #[test]
    fn the_preview_icons_are_lucide_shaped_at_stroke_one_and_a_half() {
        for file in ["preview-full.svg", "preview-side.svg", "preview-split.svg"] {
            let svg =
                String::from_utf8(AppAssets.load(&format!("{PREFIX}{file}")).unwrap().unwrap().into_owned()).unwrap();

            assert_eq!(stroke_width(&svg), "1.5", "{file}");
            for attribute in [
                "viewBox=\"0 0 24 24\"",
                "fill=\"none\"",
                "stroke=\"currentColor\"",
                "stroke-linecap=\"round\"",
                "stroke-linejoin=\"round\"",
            ] {
                assert!(svg.contains(attribute), "{file} lacks {attribute}");
            }
        }
    }
}
