//! The application's asset source: its own icons under [`PREFIX`] and images under [`IMAGE_PREFIX`], ahead of Kit's.
//!
//! The application draws every Lucide icon at stroke 1.5, and the empty canvas's folder at 1.25. Kit ships Lucide at
//! stroke 2, and GPUI rasterises an SVG with the stroke width written in the file, so the icons this application draws
//! are vendored with the width changed (`assets/icons/`). They live under their own prefix rather than over Kit's
//! paths, so Kit's own components keep drawing Kit's icons unchanged.
//!
//! The three preview-mode icons are the application's own paths, in Lucide's 24×24 wrapper.
//!
//! The images were converted once where GPUI cannot decode the original: `logo_tensorrt.webp` is the AVIF logo
//! (GPUI has no AVIF decoder) as a lossless WebP at the same 474×216, pixel for pixel what the AVIF decodes to.
//! `app_icon.webp` is the 907×907 AVIF icon scaled to 288×288, twice the 144px
//! the About dialog draws it at, as a lossy WebP at quality 92 with its alpha kept lossless: at that size it shows no
//! visible difference from a lossless encoding, at a quarter of the bytes. The conversions were authoring steps, not
//! build ones.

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
const IMAGES: [Embedded; 2] = [
    ("logo_tensorrt.webp", include_bytes!("../assets/images/logo_tensorrt.webp")),
    ("app_icon.webp", include_bytes!("../assets/images/app_icon.webp")),
];

/// The names of the images this application draws, as paths for GPUI's `img`.
pub mod image {
    /// NVIDIA's TensorRT logo, 474×216: the TensorRT question's.
    pub const LOGO_TENSORRT: &str = "images/app/logo_tensorrt.webp";
    /// The application's icon, 288×288 with transparency: the About dialog's.
    pub const APP_ICON: &str = "images/app/app_icon.webp";
}

/// Declares every vendored icon once: its constant in [`icon`], its bytes in [`ICONS`], and, for the tests, the list of
/// every constant. Kept in one place so the three can never disagree.
macro_rules! icons {
    ($($(#[$attr:meta])* $name:ident = $file:literal;)*) => {
        /// Every icon under [`PREFIX`].
        const ICONS: &[Embedded] = &[$(($file, include_bytes!(concat!("../assets/icons/", $file)))),*];

        /// The names of the icons this application draws, as paths for Kit's `Icon::path`.
        pub mod icon {
            $($(#[$attr])* pub const $name: &str = concat!("icons/app/", $file);)*
        }

        /// Every constant of [`icon`].
        #[cfg(test)]
        const ALL_ICONS: &[&str] = &[$(icon::$name),*];
    };
}

icons! {
    /// Lucide's `chevrons-up`, at stroke 1.5.
    CHEVRONS_UP = "chevrons-up.svg";
    /// Lucide's `chevrons-down`, at stroke 1.5.
    CHEVRONS_DOWN = "chevrons-down.svg";
    /// Lucide's `plus`, at stroke 1.5.
    PLUS = "plus.svg";
    /// Lucide's `minus`, at stroke 1.5.
    MINUS = "minus.svg";
    /// Lucide's `upload`, at stroke 1.5.
    UPLOAD = "upload.svg";
    /// Lucide's `folder`, at stroke 1.5: the export queue's reveal control.
    FOLDER = "folder.svg";
    /// Lucide's `folder-open`, at stroke 1.25: the empty canvas's, the one icon drawn thinner.
    FOLDER_OPEN = "folder-open.svg";
    /// The enhanced result alone.
    PREVIEW_FULL = "preview-full.svg";
    /// Original and enhanced side by side.
    PREVIEW_SIDE = "preview-side.svg";
    /// The two overlaid behind a handle.
    PREVIEW_SPLIT = "preview-split.svg";
    /// Lucide's `download`, at stroke 1.5: the setup dialog's header tile.
    DOWNLOAD = "download.svg";
    /// Lucide's `info`, at stroke 1.5: the setup dialog's note.
    INFO = "info.svg";
    /// Lucide's `download`, at stroke 1.75: a setup row that is downloading. A second file because GPUI rasterises the
    /// stroke width written in the file.
    DOWNLOAD_ROW = "download-row.svg";
    /// Lucide's `check`, at stroke 1.75: an installed setup row.
    CHECK = "check.svg";
    /// Lucide's `clock`, at stroke 1.75: a queued setup row.
    CLOCK = "clock.svg";
    /// Lucide's `package-open`, at stroke 1.75: a setup row that is extracting.
    PACKAGE_OPEN = "package-open.svg";
    /// Lucide's `triangle-alert`, at stroke 1.5: the failure dialog's header tile.
    TRIANGLE_ALERT = "triangle-alert.svg";
    /// Lucide's `triangle-alert`, at stroke 1.75: the setup row that stopped.
    TRIANGLE_ALERT_ROW = "triangle-alert-row.svg";
    /// Lucide's `rotate-ccw`, at stroke 1.75: the failure dialog's Try again.
    ROTATE_CCW = "rotate-ccw.svg";
    /// Lucide's `ellipsis`, at stroke 2.75: the file options control.
    ELLIPSIS = "ellipsis.svg";
    /// Lucide's `maximize-2`, at stroke 1.5: the head of the navbar's dimensions comparison.
    MAXIMIZE_2 = "maximize-2.svg";
    /// Lucide's `chevrons-left-right`, at stroke 1.5: the split comparison's divider handle.
    CHEVRONS_LEFT_RIGHT = "chevrons-left-right.svg";
    /// Lucide's `sliders-horizontal`, at stroke 1.5: the General page's.
    SLIDERS_HORIZONTAL = "sliders-horizontal.svg";
    /// Lucide's `x`, at stroke 1.75: a dialog's close control, drawn heavier than the rest.
    X = "x.svg";
    /// Lucide's `chevron-down`, at stroke 1.5: a select's trigger.
    CHEVRON_DOWN = "chevron-down.svg";
    /// Lucide's `check`, at stroke 1.5: the chosen item of a select's menu. A second file because the setup row's is
    /// drawn at 1.75.
    CHECK_ITEM = "check-item.svg";
    /// Lucide's `cpu`, at stroke 1.5: the Performance page's.
    CPU = "cpu.svg";
    /// Lucide's `sparkles`, at stroke 1.5: the Enhancements page's.
    SPARKLES = "sparkles.svg";
    /// Lucide's `waves`, at stroke 1.5: Denoise's. `waves` is an alias of `waves-horizontal`, the name Kit ships it
    /// under.
    WAVES = "waves-horizontal.svg";
    /// Lucide's `scan-face`, at stroke 1.5: Face Recovery's.
    SCAN_FACE = "scan-face.svg";
    /// Lucide's `paintbrush`, at stroke 1.5: Colorization's.
    PAINTBRUSH = "paintbrush.svg";
    /// Lucide's `sun`, at stroke 1.5: Light Adjustment's.
    SUN = "sun.svg";
    /// Lucide's `palette`, at stroke 1.5: Color Balance's.
    PALETTE = "palette.svg";
    /// Lucide's `triangle`, at stroke 1.5: Sharpen's.
    TRIANGLE = "triangle.svg";
    /// Lucide's `hard-drive`, at stroke 1.5: the Storage page's.
    HARD_DRIVE = "hard-drive.svg";
    /// Lucide's `trash-2`, at stroke 1.5: a model row's delete control and the delete confirmation's icon. Kit does not
    /// ship it, so it is Lucide's own file at the application's stroke.
    TRASH_2 = "trash-2.svg";
    /// The analysing row's ring: a 22px circle stroked 2px inside its
    /// box. GPUI paints one border colour per element and an SVG in one colour, so the ring is three files drawn over
    /// each other: this whole circle in `border`, and the two edges below, each in its own colour.
    ANALYSING_RING = "analysing-ring.svg";
    /// The ring's top edge, in `success-bright`: the quarter between the diagonals a box border's corners join on.
    ANALYSING_TOP = "analysing-top.svg";
    /// The ring's right edge, in `activity`: the next quarter clockwise.
    ANALYSING_RIGHT = "analysing-right.svg";
    /// Lucide's `crop`, at stroke 1.5: the miniature's Crop/Rotate button.
    CROP = "crop.svg";
    /// Lucide's `rotate-cw`, at stroke 1.5: the Crop/Rotate dialog's quarter turn.
    ROTATE_CW = "rotate-cw.svg";
    /// Lucide's `flip-horizontal`, at stroke 1.5: the dialog's left-to-right mirror. `flip-horizontal`
    /// is an alias of `square-centerline-dashed-horizontal`, the name Kit ships it under.
    FLIP_HORIZONTAL = "square-centerline-dashed-horizontal.svg";
    /// Lucide's `flip-vertical`, at stroke 1.5: the dialog's top-to-bottom mirror. An alias of
    /// `square-centerline-dashed-vertical`, as `FLIP_HORIZONTAL` is.
    FLIP_VERTICAL = "square-centerline-dashed-vertical.svg";
    /// Lucide's `arrow-left-right`, at stroke 1.5: the dialog's swap between the width and the height.
    ARROW_LEFT_RIGHT = "arrow-left-right.svg";
    /// Lucide's `eraser` as the design draws it (screen 10a), at stroke 1.5: Object Removal's, in the add menu and its
    /// row.
    ERASER = "eraser.svg";
    /// The same eraser at stroke 1.6: the Object Removal dialog's Erase mode (screen 20a).
    REMOVAL_ERASE = "removal-erase.svg";
    /// Lucide's `paintbrush` as screen 20a draws it, at stroke 1.6: the dialog's Paint mode.
    REMOVAL_PAINT = "removal-paint.svg";
    /// Two concentric circles, at stroke 1.6: the dialog's Brush tool (screen 20a).
    REMOVAL_BRUSH = "removal-brush.svg";
    /// A pointer with a tail, at stroke 1.6: the dialog's Auto tool (screen 20a).
    REMOVAL_AUTO = "removal-auto.svg";
    /// A trash can as screen 20a draws it, at stroke 1.6: the dialog's Clear mask.
    REMOVAL_CLEAR = "removal-clear.svg";
}

/// The application's own files, each prefix with what it serves.
const OURS: [(&str, &[Embedded]); 2] = [(PREFIX, ICONS), (IMAGE_PREFIX, &IMAGES)];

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

    use super::{ALL_ICONS, AppAssets, ICONS, IMAGE_PREFIX, IMAGES, PREFIX, image};

    /// The stroke width written into an SVG's root element.
    fn stroke_width(svg: &str) -> &str {
        let start = svg.find("stroke-width=\"").expect("the icon sets a stroke width") + "stroke-width=\"".len();
        let end = svg[start..].find('"').unwrap();
        &svg[start..start + end]
    }

    #[test]
    fn every_icon_loads_and_parses_as_svg() {
        let renderer = SvgRenderer::new(Arc::new(AppAssets));

        for &path in ALL_ICONS {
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
    fn the_app_icon_is_served_and_decodes_as_a_288_by_288_webp_with_alpha() {
        let bytes = AppAssets.load(image::APP_ICON).unwrap().expect("the icon is served");
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WEBPVP8X", "not an extended WebP");
        assert_ne!(bytes[20] & 0x10, 0, "the WebP declares no alpha");

        let decoded = Image::from_bytes(ImageFormat::Webp, bytes.into_owned())
            .to_image_data(SvgRenderer::new(Arc::new(AppAssets)))
            .expect("the icon decodes");
        assert_eq!(decoded.size(0), size(DevicePixels(288), DevicePixels(288)));
        // BGRA: the corners are outside the rounded square, so transparent; the centre is opaque.
        let pixels = decoded.as_bytes(0).expect("one frame");
        let alpha = |x: usize, y: usize| pixels[(y * 288 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "the corner is not transparent");
        assert_eq!(alpha(144, 144), 255, "the centre is not opaque");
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
            ("crop.svg", "1.5"),
            ("rotate-cw.svg", "1.5"),
            ("square-centerline-dashed-horizontal.svg", "1.5"),
            ("square-centerline-dashed-vertical.svg", "1.5"),
            ("arrow-left-right.svg", "1.5"),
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
