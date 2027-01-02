//! The GPUI-Kit front end for Open Photo AI.
//!
//! One window, on the dark theme, in the Geist typeface and the user's language.

mod about;
mod analytics;
mod app;
#[cfg(target_os = "macos")]
mod app_menu;
mod assets;
mod autopilot;
mod command;
mod crop;
mod drawer;
mod enhancements;
mod events;
mod export;
mod faces;
mod file_menu;
mod fonts;
mod i18n;
mod images;
mod links;
mod navbar;
mod placement;
mod preview;
mod removal;
mod reveal;
mod runtime;
mod settings;
mod setup;
mod shortcuts;
mod sidebar;
mod surface;
mod tensorrt;
#[cfg(test)]
mod test_log;
mod theme;
mod ui;
mod update;
mod window_controls;

// The GUI's catalogues, `locales/<lang>.yml`. Kit loads its own the same way; the locale they are read in is
// `rust-i18n`'s process-wide one, so `i18n::init` sets both.
rust_i18n::i18n!("locales", fallback = "en");

use assets::AppAssets;
use gpui_kit::*;

/// The window's title.
const TITLE: &str = "Open Photo AI";

/// The application's identifier. On Linux it is the window's Wayland
/// `app_id` and X11 `WM_CLASS`, and it must equal the `.desktop` file's stem and `StartupWMClass` in
/// `packaging/linux/` so the desktop attaches the launcher's icon to the window. It is also the macOS bundle identifier
/// in `packaging/macos/Info.plist`.
const APP_ID: &str = "io.vinicius.opai";

/// The window's default and minimum size.
const WINDOW_SIZE: Size<Pixels> = size(px(1280.0), px(720.0));

/// Starts the application and blocks until it quits.
///
/// `prepared` is what `main`'s `opai::prepare_library_path` returned, reported here once the log sink exists.
pub fn run(prepared: Result<(), opai::InitError>) {
    // How long the session lasted is what its closing record says.
    let began = std::time::Instant::now();

    // A failure is reported to stderr and the app starts anyway - no log is not fatal for a GUI.
    match opai::logging::init(opai::APP_NAME, opai::GUI) {
        Ok(path) => tracing::debug!(log = %path.display(), "logging to file"),
        Err(error) => eprintln!("opai: could not install the log sink; starting without a log: {error}"),
    }

    // Not fatal: only GPU execution providers are affected, and `Opai::initialize` will report the same cause again.
    if let Err(error) = prepared {
        tracing::error!(%error, "could not establish the library search path; GPU providers will be unavailable");
    }

    // After the log sink, so a failure is logged, and after `main`'s `prepare_library_path`, which must run while no
    // other thread exists. Not fatal: the window opens and setup reports the reason.
    let runtime = runtime::Runtime::build();

    application().with_assets(AppAssets).run(move |cx| {
        gpui_kit::init(cx);
        // Before the runtime's own quit handler, which shuts the runtime the run cache writes on down: GPUI runs quit
        // handlers in the order they were registered.
        analytics::install_quit(began, cx);
        runtime.install(cx);
        // Pages open through the system's opener, which says when it could not, rather than GPUI's, which does not.
        links::install(cx);
        // Once per launch, on the runtime just installed; the window opens without waiting for the answer.
        update::start(cx);
        // Before the theme, which names the faces, and before the window, so its first frame is already in Geist.
        fonts::register(cx);
        theme::apply(cx);
        ui::tooltip::init(cx);
        ui::segmented_control::init(cx);
        file_menu::init(cx);
        enhancements::menu::init(cx);
        enhancements::options::init(cx);
        removal::dialog::init(cx);
        shortcuts::init(cx);
        // The settings first: the language they hold, if the user chose one, is the one the interface starts in.
        settings::init(cx);
        // Right after the settings that hold the choice, and before setup, so the initialization's records are sent.
        analytics::begin(settings::get(cx).analytics);
        i18n::init(settings::get(cx).language);
        #[cfg(target_os = "macos")]
        app_menu::init(cx);
        images::init(cx);
        setup::location::init(cx);

        // Kit leaves quitting to the application. One window, so closing it ends the application on every platform.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // Where it was when the application last quit, if the user wants that and it is still on a display; otherwise
        // centred at the minimum, as it always opened.
        let displays: Vec<_> = cx.displays().iter().map(|display| display.bounds()).collect();
        let opening =
            placement::opening_bounds(settings::get(cx).remember_window, settings::window(cx), &displays, WINDOW_SIZE)
                .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, WINDOW_SIZE, cx)));

        let hidden_until_zoomed = cfg!(target_os = "macos") && matches!(opening, WindowBounds::Maximized(_));

        let options = WindowOptions {
            window_bounds: Some(opening),
            window_min_size: Some(WINDOW_SIZE),
            titlebar: Some(titlebar()),
            // On macOS the navbar is the title bar and moves the window itself (`start_window_move`), so AppKit must
            // not also treat the area as a system drag region: it would handle double-clicks a second time and delay
            // clicks while it waits to tell them from one.
            app_owns_titlebar_drag: cfg!(target_os = "macos"),
            // On macOS GPUI opens a maximised window at its restore bounds and zooms it a tick later, animated: shown
            // at once, it would appear small and then grow. So it opens hidden, and is shown once the zoom has ended.
            show: !hidden_until_zoomed,
            // Ignored on macOS and Windows.
            app_id: Some(APP_ID.into()),
            ..Default::default()
        };

        let opening = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| app::Shell::new(window, cx)));
        // Detached, because dropping the task before the window is open cancels it.
        cx.spawn(async move |cx| {
            let opened = opening.await;
            cx.update(|cx| {
                let (window, shell) = match opened {
                    Ok(opened) => opened,
                    Err(error) => {
                        tracing::error!(%error, "could not open the main window");
                        cx.quit();
                        return;
                    }
                };
                if hidden_until_zoomed {
                    let _ = window.update(cx, |_, window, cx| {
                        shell.update(cx, |_, cx| placement::show_once_maximized(window, cx));
                    });
                }

                cx.activate(true);
            });
        })
        .detach();
    });
}

/// Where the window controls sit on macOS, measured from the window's top-left corner to the leftmost control's.
///
/// The value was set visually: the controls centred vertically in the 48px navbar.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHTS: Point<Pixels> = point(px(9.0), px(16.0));

/// The title bar: on macOS, none of the system's own - it is transparent and untitled, and the window controls are drawn
/// over the navbar. Elsewhere the system's decorations with the title; where it has none to give, as GNOME on Wayland, the
/// application draws the controls itself (see [`window_controls`]).
fn titlebar() -> TitlebarOptions {
    #[cfg(target_os = "macos")]
    return TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: Some(TRAFFIC_LIGHTS) };

    #[cfg(not(target_os = "macos"))]
    TitlebarOptions { title: Some(TITLE.into()), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::APP_ID;
    use std::path::Path;

    /// The launcher entry the Linux packages install. The desktop attaches its icon to the running window only when
    /// the file's name and its `StartupWMClass` are the window's application id.
    #[test]
    fn the_desktop_entry_is_named_after_the_app_id() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/linux");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
            .map(|entry| entry.expect("a directory entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "desktop"))
            .collect();
        let [path] = entries.as_slice() else {
            panic!("expected one .desktop file in {}, found {entries:?}", dir.display())
        };
        let entry = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));

        assert_eq!(path.file_stem().and_then(|stem| stem.to_str()), Some(APP_ID));
        let class = entry.lines().find_map(|line| line.strip_prefix("StartupWMClass=")).map(str::trim);
        assert_eq!(class, Some(APP_ID), "StartupWMClass in {}", path.display());
    }
}
