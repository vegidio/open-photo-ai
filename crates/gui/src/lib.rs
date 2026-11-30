//! The GPUI-Kit front end for Open Photo AI.
//!
//! A scaffold: one window showing the application's name and `opai`'s version, on the dark theme the Tauri version
//! (`gui_tauri`) draws. Screens are ported in later changes.

mod app;
mod theme;

use gpui_kit::assets::Assets;
use gpui_kit::*;

/// The window's title, as `tauri.conf.json` names it in `gui_tauri`.
const TITLE: &str = "Open Photo AI";

/// The window's default and minimum size, matching `tauri.conf.json` in `gui_tauri`.
const WINDOW_SIZE: Size<Pixels> = size(px(1280.0), px(720.0));

/// Starts the application and blocks until it quits.
///
/// `prepared` is what `main`'s `opai::prepare_library_path` returned, reported here once the log sink exists.
pub fn run(prepared: Result<(), opai::InitError>) {
    // A failure is reported to stderr and the app starts anyway - no log is not fatal for a GUI.
    match opai::logging::init(opai::APP_NAME, opai::GUI) {
        Ok(path) => tracing::debug!(log = %path.display(), "logging to file"),
        Err(error) => eprintln!("opai: could not install the log sink; starting without a log: {error}"),
    }

    // Not fatal: only GPU execution providers are affected, and `Opai::initialize` will report the same cause again.
    if let Err(error) = prepared {
        tracing::error!(%error, "could not establish the library search path; GPU providers will be unavailable");
    }

    application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        theme::apply(cx);

        // Kit leaves quitting to the application. One window, so closing it ends the application on every platform,
        // as the Tauri version does.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, WINDOW_SIZE, cx))),
            window_min_size: Some(WINDOW_SIZE),
            titlebar: Some(TitlebarOptions { title: Some(TITLE.into()), ..Default::default() }),
            ..Default::default()
        };

        if let Err(error) = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| app::Scaffold)) {
            tracing::error!(%error, "could not open the main window");
            cx.quit();
            return;
        }

        cx.activate(true);
    });
}
