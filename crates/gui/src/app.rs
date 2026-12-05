//! The root view: the window's four regions, as `gui_tauri`'s `App.tsx` arranges them.
//!
//! The navbar over `main`, a row of the canvas region and the sidebar. The canvas region positions both the canvas,
//! inset 48px from its bottom, and the drawer drawn over that inset, so the canvas keeps its size whatever the drawer
//! does. All four regions are present whatever is loaded: what they contain changes, where each one sits does not.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use opai::SupportedProviders;
use rust_i18n::t;

use crate::autopilot::{self, AutopilotEvent};
use crate::crop::OpenCrop;
use crate::crop::dialog::CropDialog;
use crate::drawer::{self, Drawer};
use crate::enhancements::run::{self, RunEvent};
use crate::export::OpenExport;
use crate::export::dialog::ExportDialog;
use crate::faces::OpenPicker;
use crate::faces::dialog::SelectFaces;
use crate::navbar::{self, Navbar, OpenAbout, OpenSettings};
use crate::preview::{CanvasBackground, Preview};
use crate::settings;
use crate::settings::dialog::{Closed, SettingsDialog};
use crate::setup::state::Status;
use crate::setup::{Setup, dialog};
use crate::sidebar::{self, Sidebar};
use crate::tensorrt;
use crate::update::{UpdateButton, UpdateCheck};

/// How long "Copied!" stays up: long enough to read, short enough not to sit over the row.
const COPIED_FOR: Duration = Duration::from_millis(1600);

/// The dialog drawn over the frame. At most one is up, and which one is derived, never held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modal {
    /// Screen 02 or 02b, while the application installs what it needs or after an attempt failed.
    Setup,
    /// Screen 03: the once-only TensorRT question.
    TensorRt,
    /// Screen 17: the Settings dialog, while the user has it open.
    Settings,
    /// Screen 14b: the Select faces dialog, while the user has it open.
    Faces,
    /// Screen 19: the Crop/Rotate dialog, while the user has it open.
    Crop,
    /// Screens 17a and 17b: the export dialog, while the user has it open.
    Export,
    /// Screen 20: the About dialog, while the user has it open.
    About,
}

impl Modal {
    /// Which dialog is up, from the setup's status, what the ready application offers and whether the TensorRT
    /// question was answered.
    ///
    /// The setup dialog while installing or failed. The TensorRT question only once ready, on a machine that offers
    /// TensorRT, until it is answered. So a failed setup never asks, a retry that succeeds asks as a first attempt would,
    /// and the two are never up together. The Settings dialog next, while it is open and neither of the others is up,
    /// then the Select faces dialog, the Crop/Rotate dialog, the export dialog and the About dialog last. The last five
    /// never meet: each refuses to open over another dialog.
    #[allow(clippy::too_many_arguments)]
    fn of(
        status: Status,
        providers: Option<&SupportedProviders>,
        tensorrt_asked: bool,
        settings_open: bool,
        faces_open: bool,
        crop_open: bool,
        export_open: bool,
        about_open: bool,
    ) -> Option<Self> {
        if status.shows_dialog() {
            return Some(Self::Setup);
        }
        let offers_tensorrt = providers.is_some_and(|providers| providers.tensorrt);
        if status == Status::Ready && offers_tensorrt && !tensorrt_asked {
            return Some(Self::TensorRt);
        }
        if settings_open {
            return Some(Self::Settings);
        }
        if faces_open {
            return Some(Self::Faces);
        }
        if crop_open {
            return Some(Self::Crop);
        }
        if export_open {
            return Some(Self::Export);
        }
        about_open.then_some(Self::About)
    }
}

/// The window's content.
///
/// Each region is its own view, drawn as a cached view: the shell redraws every frame while the particle field animates,
/// and reuses what the navbar, the canvas, the drawer and the sidebar drew last unless they were notified.
pub struct Shell {
    navbar: Entity<Navbar>,
    /// Whether a newer release is published, which decides whether [`UpdateButton`] is drawn.
    update: Entity<UpdateCheck>,
    /// "Update Available", drawn here over the navbar's slot for it rather than by the navbar, so its pulse never
    /// redraws the cached navbar (see [`crate::update`]).
    update_button: Entity<UpdateButton>,
    /// What the canvas draws behind everything on it, the one region drawn afresh every frame while it animates.
    background: Entity<CanvasBackground>,
    preview: Entity<Preview>,
    drawer: Entity<Drawer>,
    sidebar: Entity<Sidebar>,
    /// The application's start-up, which this view starts and draws the setup dialog for.
    setup: Entity<Setup>,
    /// Whichever dialog is up, drawn as a cached view: the shell redraws every frame while the particle field animates,
    /// and a dialog rebuilt each time (the Select faces dialog shapes its footer's text to size itself) would cost that
    /// work at the display's refresh rate. Notified whenever the shell is, which is whenever a dialog's state changes.
    modal_layer: Entity<ModalLayer>,
    /// Held by whichever dialog is up, so no key reaches anything behind it.
    dialog_focus: FocusHandle,
    /// The timer that takes the failure dialog's "Copied!" down, while it is up. View state, not setup state: dropping
    /// it cancels the timer, which is what Try again does.
    copied: Option<Task<()>>,
    /// The Settings dialog while it is open, which holds its draft; dropped when it closes.
    settings: Option<(Entity<SettingsDialog>, Subscription)>,
    /// The Select faces dialog while it is open, which holds its working copy; dropped when it closes.
    faces: Option<(Entity<SelectFaces>, [Subscription; 2])>,
    /// The Crop/Rotate dialog while it is open, which holds its cropper; dropped when it closes.
    crop: Option<(Entity<CropDialog>, [Subscription; 2])>,
    /// The export dialog while it is open, which holds its queue and its quality draft; dropped when it closes.
    export: Option<(Entity<ExportDialog>, [Subscription; 2])>,
    /// Whether the About dialog is open. It holds no state of its own, so a flag is all the shell keeps.
    about_open: bool,
    /// Whether `app_ready` was sent: once per launch, at the first success of setup.
    announced_ready: bool,
    /// The navbar's Settings button.
    _open_settings: Subscription,
    /// The navbar's About button.
    _open_about: Subscription,
    _setup: Subscription,
    /// Answering the TensorRT question is a settings change, which takes its dialog down.
    _settings: Subscription,
    /// What an enhancement run that ended has to tell the user.
    _run: Subscription,
    /// What an Autopilot analysis that failed has to tell the user.
    _autopilot: Subscription,
    /// A face recovery's Select faces button.
    _open_faces: Subscription,
    /// The miniature's Crop/Rotate button.
    _open_crop: Subscription,
    /// The sidebar's Export button.
    _open_export: Subscription,
    /// Passes the shell's notifications on to [`Self::modal_layer`].
    _modal_layer: Subscription,
    /// Notes the window's placement as it changes, for the settings to record on quit.
    _placement: Subscription,
    _update: Subscription,
}

/// The view the shell draws its dialog in. It holds nothing: what it draws is the shell's, and it is redrawn when the
/// shell is notified, or when a view inside it is.
struct ModalLayer {
    shell: WeakEntity<Shell>,
    #[cfg(test)]
    renders: usize,
}

impl Render for ModalLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let modal = self
            .shell
            .upgrade()
            .and_then(|shell| shell.update(cx, |shell, cx| shell.modal_overlay(window, cx)));
        div().size_full().children(modal)
    }
}

impl Shell {
    /// The shell, which starts the application: `Opai::initialize` begins as soon as the window exists, with no prompt.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let setup = cx.new(|_| Setup::default());
        let subscription = cx.observe_in(&setup, window, |this, _, window, cx| {
            this.announce_ready(window, cx);
            this.follow_modal(window, cx);
        });
        let settings = settings::observe_in(window, cx, |this, window, cx| this.follow_modal(window, cx));
        // Runs start once setup is ready, on the processors it found.
        run::follow_setup(&setup, cx);
        let run_events = cx.subscribe_in(&run::run(cx), window, |_, _, event: &RunEvent, window, cx| {
            announce(*event, window, cx);
        });
        // Photographs are analysed once setup is ready, as runs start.
        autopilot::follow_setup(&setup, cx);
        let autopilot_events =
            cx.subscribe_in(&autopilot::autopilot(cx), window, |_, _, event: &AutopilotEvent, window, cx| {
                announce_autopilot(*event, window, cx);
            });
        setup.update(cx, |setup, cx| setup.start(cx));

        let open_faces =
            cx.subscribe_in(&crate::faces::faces(cx), window, |this, _, event: &OpenPicker, window, cx| {
                this.open_faces(&event.0, window, cx);
            });

        let open_crop = cx.subscribe_in(&crate::crop::requests(cx), window, |this, _, event: &OpenCrop, window, cx| {
            this.open_crop(&event.0, window, cx);
        });

        let shell = cx.weak_entity();
        let modal_layer = cx.new(|_| ModalLayer {
            shell,
            #[cfg(test)]
            renders: 0,
        });
        let follow_layer = cx.observe_self(|this, cx| this.modal_layer.update(cx, |_, cx| cx.notify()));

        let navbar = cx.new(Navbar::new);
        let update = crate::update::check(cx);
        let update_changed = cx.observe(&update, |_, _, cx| cx.notify());
        let update_button = cx.new(|cx| UpdateButton::new(cx));
        let open_settings =
            cx.subscribe_in(&navbar, window, |this, _, _: &OpenSettings, window, cx| this.open_settings(window, cx));
        let open_about =
            cx.subscribe_in(&navbar, window, |this, _, _: &OpenAbout, window, cx| this.open_about(window, cx));

        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        let open_export =
            cx.subscribe_in(&sidebar, window, |this, _, _: &OpenExport, window, cx| this.open_export(window, cx));

        Self {
            navbar,
            update,
            update_button,
            _update: update_changed,
            background: cx.new(CanvasBackground::new),
            preview: cx.new(Preview::new),
            drawer: cx.new(Drawer::new),
            sidebar,
            setup,
            modal_layer,
            dialog_focus: cx.focus_handle(),
            copied: None,
            settings: None,
            faces: None,
            crop: None,
            export: None,
            about_open: false,
            announced_ready: false,
            _open_settings: open_settings,
            _open_about: open_about,
            _setup: subscription,
            _settings: settings,
            _run: run_events,
            _autopilot: autopilot_events,
            _open_faces: open_faces,
            _open_crop: open_crop,
            _open_export: open_export,
            _modal_layer: follow_layer,
            _placement: crate::placement::track(window, cx),
        }
    }

    /// The dialog that is up, if any.
    fn modal(&self, cx: &App) -> Option<Modal> {
        let setup = self.setup.read(cx);
        Modal::of(
            setup.status(),
            setup.providers(),
            settings::tensorrt_asked(cx),
            self.settings.is_some(),
            self.faces.is_some(),
            self.crop.is_some(),
            self.export.is_some(),
            self.about_open,
        )
    }

    /// Opens the Select faces dialog over the image at `path`, its working copy seeded from the stored choice. Not over
    /// another dialog, and not for an image with no faces to choose among.
    fn open_faces(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let found = crate::faces::faces(cx).read(cx).counts(path).map_or(0, |(found, _)| found);
        if self.modal(cx).is_some() || found == 0 {
            return;
        }
        let dialog = cx.new(|cx| SelectFaces::new(path, cx));
        let subscriptions = [
            cx.subscribe_in(&dialog, window, |this, _, _: &crate::faces::dialog::Closed, window, cx| {
                this.faces = None;
                this.follow_modal(window, cx);
            }),
            // A toggle, or the photograph landing, redraws the dialog, which is drawn here.
            cx.observe(&dialog, |_, _, cx| cx.notify()),
        ];
        self.faces = Some((dialog, subscriptions));
        self.follow_modal(window, cx);
    }

    /// Opens the Crop/Rotate dialog over the image at `path`, on the framing recorded for it. Not over another dialog,
    /// and not for an image that is not open or whose dimensions could not be read: there is nothing to frame against.
    fn open_crop(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let record = crate::images::files::files(cx).read(cx).record(path).cloned();
        let Some(record) = record.filter(|record| record.dimensions.is_some()) else { return };
        if self.modal(cx).is_some() {
            return;
        }
        let framing = crate::images::framings::get(path, cx);
        let focus = self.dialog_focus.clone();
        let dialog = cx.new(|cx| CropDialog::new(&record, framing, focus, window, cx));
        let subscriptions = [
            cx.subscribe_in(&dialog, window, |this, _, _: &crate::crop::dialog::Closed, window, cx| {
                this.crop = None;
                this.follow_modal(window, cx);
            }),
            // The image closed behind the dialog, from the menu bar a dialog does not block: the dialog goes without
            // writing, rather than staying up over a photograph that no longer exists.
            cx.observe_in(&crate::images::files::files(cx), window, |this, files, window, cx| {
                let closed = this
                    .crop
                    .as_ref()
                    .is_some_and(|(dialog, _)| files.read(cx).record(dialog.read(cx).path()).is_none());
                if closed {
                    this.crop = None;
                    this.follow_modal(window, cx);
                }
            }),
        ];
        self.crop = Some((dialog, subscriptions));
        self.follow_modal(window, cx);
    }

    /// Opens the export dialog over the photographs picked now. Not over another dialog, and not with nothing picked, for
    /// which the button is unavailable.
    fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() || crate::images::files::files(cx).read(cx).picked_count() == 0 {
            return;
        }
        let dialog = cx.new(|cx| ExportDialog::new(window, cx));
        let subscriptions = [
            cx.subscribe_in(&dialog, window, |this, _, _: &crate::export::dialog::Closed, window, cx| {
                this.export = None;
                this.follow_modal(window, cx);
            }),
            // A row landing its thumbnail, or a choice changing, redraws the dialog, which is drawn here.
            cx.observe(&dialog, |_, _, cx| cx.notify()),
        ];
        self.export = Some((dialog, subscriptions));
        self.follow_modal(window, cx);
    }

    /// Opens the Settings dialog with a fresh draft, on its first page. Not over another dialog: those have to be
    /// answered first.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() {
            return;
        }
        // Setup has reported by now: the dialog cannot open before it is idle.
        let providers = self.setup.read(cx).providers().copied();
        let dialog = cx.new(|cx| SettingsDialog::new(providers, window, cx));
        let closed = cx.subscribe_in(&dialog, window, |this, _, _: &Closed, window, cx| {
            this.settings = None;
            this.follow_modal(window, cx);
        });
        self.settings = Some((dialog, closed));
        self.follow_modal(window, cx);
    }

    /// Opens the About dialog, with or without an image open. Not over another dialog.
    fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() {
            return;
        }
        self.about_open = true;
        self.follow_modal(window, cx);
    }

    /// Closes the About dialog: its close control, Escape and a press on the backdrop. Nothing else changes.
    fn close_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.about_open = false;
        self.follow_modal(window, cx);
    }

    /// Sends `app_ready` the first time setup is ready: what this launch runs with, counting every user rather than
    /// those who changed something, and the window's size.
    fn announce_ready(&mut self, window: &Window, cx: &App) {
        if self.announced_ready || self.setup.read(cx).status() != Status::Ready {
            return;
        }
        self.announced_ready = true;

        let settings = settings::get(cx);
        let size = window.viewport_size();
        crate::events::app_ready(
            settings.processor,
            settings.language.unwrap_or_else(crate::i18n::Language::detected),
            settings.background,
            settings.autopilot,
            f32::from(size.width).round() as u32,
            f32::from(size.height).round() as u32,
        );
    }

    /// Moves focus with the dialogs, which have no "is open" flag of their own: into whichever is up, and out when the
    /// last goes.
    fn follow_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() {
            // Not taken back from a control inside the dialog that already has it.
            if !self.dialog_focus.contains_focused(window, cx) {
                self.dialog_focus.focus(window, cx);
            }
        } else if self.dialog_focus.contains_focused(window, cx) {
            // Gone with the dialog, as Radix gives focus back when its dialog closes: a handle that is no longer drawn
            // keeps every key, Tab included, from reaching the window. Also when a control inside it had focus, as
            // an answer pressed from the keyboard does.
            window.blur(cx);
        }
        cx.notify();
    }

    /// Writes the whole failure message to the clipboard and holds "Copied!" up for [`COPIED_FOR`]. A second copy
    /// restarts the timer.
    fn copy(&mut self, message: SharedString, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(message.to_string()));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Try again: the bubble goes with the failure state, and the setup begins a new attempt.
    fn retry(&mut self, cx: &mut Context<Self>) {
        self.copied = None;
        self.setup.update(cx, |setup, cx| setup.start(cx));
        cx.notify();
    }

    /// What the failure state's reason line and Try again call back into.
    fn failure_actions(&self, cx: &mut Context<Self>) -> dialog::FailureActions {
        let shell = cx.entity().downgrade();
        let retry = shell.clone();
        dialog::FailureActions {
            copied: self.copied.is_some(),
            on_copy: Rc::new(move |message, _, cx| {
                let _ = shell.update(cx, |shell, cx| shell.copy(message, cx));
            }),
            on_retry: Rc::new(move |_, cx| {
                let _ = retry.update(cx, |shell, cx| shell.retry(cx));
            }),
        }
    }
}

/// Raises the notice for a run that ended with something to say, in the window's language as it is now: an error notice
/// for a run that failed, and another for a face detection that failed inside a run that still landed. A stopped run says
/// nothing and never gets here.
fn announce(event: RunEvent, window: &mut Window, cx: &mut App) {
    let (selector, message) = match event {
        RunEvent::Failed => ("enhance-failed-notice", t!("errors.enhanceFailed")),
        RunEvent::FacesFailed => ("face-detect-failed-notice", t!("errors.faceDetectFailed")),
    };
    settings::notify_failure(selector, message.to_string(), window, cx);
}

/// Raises the notice for an analysis that failed, as [`announce`] does for a run: one that does not interrupt, in the
/// window's language as it is now. A stopped analysis says nothing and never gets here.
fn announce_autopilot(event: AutopilotEvent, window: &mut Window, cx: &mut App) {
    match event {
        AutopilotEvent::Failed => {
            settings::notify_failure("autopilot-failed-notice", t!("errors.autopilotFailed").to_string(), window, cx);
        }
    }
}

impl Shell {
    /// The dialog that is up, over its backdrop, for [`ModalLayer`] to draw.
    fn modal_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.modal(cx).map(|modal| match modal {
            Modal::Setup => {
                let actions = self.failure_actions(cx);
                let setup = self.setup.clone();
                cx.update_entity(&setup, |setup, cx| dialog::overlay(setup, &self.dialog_focus, actions, cx))
            }
            Modal::TensorRt => tensorrt::overlay(&self.dialog_focus, cx),
            Modal::Settings => match &self.settings {
                Some((dialog, _)) => settings::dialog::overlay(dialog, &self.dialog_focus, cx),
                None => div().into_any_element(),
            },
            Modal::Faces => match &self.faces {
                Some((dialog, _)) => crate::faces::dialog::overlay(dialog, &self.dialog_focus, window, cx),
                None => div().into_any_element(),
            },
            Modal::Crop => match &self.crop {
                Some((dialog, _)) => crate::crop::dialog::overlay(dialog, &self.dialog_focus, window, cx),
                None => div().into_any_element(),
            },
            Modal::Export => match &self.export {
                Some((dialog, _)) => crate::export::dialog::overlay(dialog, &self.dialog_focus, window, cx),
                None => div().into_any_element(),
            },
            Modal::About => {
                let shell = cx.entity().downgrade();
                let close: crate::ui::modal::OnDismiss = Rc::new(move |window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.close_about(window, cx));
                });
                crate::about::overlay(&self.dialog_focus, close, cx)
            }
        })
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Last, so it is drawn over everything, the navbar included.
        let modal = self
            .modal(cx)
            .map(|_| self.modal_layer.clone().cached(StyleRefinement::default().absolute().inset_0()));
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.navbar.clone().cached(navbar::place()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    // The positioning context for both the inset canvas and the drawer over it.
                    .child(
                        div()
                            .debug_selector(|| "canvas-region".into())
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(self.background.clone())
                            .child(self.preview.clone().cached(crate::preview::place()))
                            .child(self.drawer.clone().cached(drawer::place())),
                    )
                    .child(self.sidebar.clone().cached(sidebar::place())),
            )
            // Over the navbar's right end, where the navbar keeps the slot it would sit in: `pr-3` from the edge and
            // centred in the strip. Occluding, so a press on it is never also a press on the navbar behind it.
            .when(*self.update.read(cx) == UpdateCheck::Outdated, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_3()
                        .h(navbar::HEIGHT)
                        .flex()
                        .items_center()
                        .child(div().occlude().child(self.update_button.clone())),
                )
            })
            .children(modal)
    }
}

/// A window drawing the shell inside Kit's `Root` (which notices are drawn by), at the window's default size, and the
/// shell. The globals the shell reads must be installed first.
#[cfg(test)]
fn test_root_shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    use std::cell::RefCell;

    let shell = Rc::new(RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let shell = shell.clone();
        move |window, cx| {
            let view = cx.new(|cx| Shell::new(window, cx));
            *shell.borrow_mut() = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        }
    });
    cx.simulate_resize(size(px(1280.0), px(720.0)));
    let shell = shell.take().expect("the shell is built");
    (shell, cx)
}

/// The whole window as it is once set up, for a GPUI test of what it draws with images open: the shell inside Kit's
/// `Root` (which notices are drawn by) at the window's default size, setup ready on a machine with no TensorRT so no
/// dialog is up, and a scripted backend the test controls.
#[cfg(test)]
pub(crate) fn test_frame(
    cx: &mut TestAppContext,
) -> (crate::images::backend::scripted::Scripted, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, None);
    });
    let scripted = cx.update(crate::images::test_init);
    let (shell, cx) = test_root_shell(cx);
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    cx.update(|_, cx| {
        setup.update(cx, |setup, cx| {
            setup.ready(SupportedProviders::detect(false, false));
            cx.notify();
        })
    });
    cx.run_until_parked();
    (scripted, cx)
}

/// The canvas of the window [`test_frame`] opened, for a test that reads or sets its own state.
#[cfg(test)]
pub(crate) fn test_preview(cx: &mut VisualTestContext) -> Entity<Preview> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        shell.read(cx).preview.clone()
    })
}

/// The export dialog open in the window [`test_frame`] opened, if any.
#[cfg(test)]
pub(crate) fn test_export_dialog(cx: &mut VisualTestContext) -> Option<Entity<ExportDialog>> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        shell.read(cx).export.as_ref().map(|(dialog, _)| dialog.clone())
    })
}

/// The Crop/Rotate dialog open in the window [`test_frame`] opened, if any.
#[cfg(test)]
pub(crate) fn test_crop_dialog(cx: &mut VisualTestContext) -> Option<Entity<CropDialog>> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        shell.read(cx).crop.as_ref().map(|(dialog, _)| dialog.clone())
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit as gpui;
    use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

    use opai::SupportedProviders;

    use super::{COPIED_FOR, Modal, Shell};
    use crate::drawer::DRAWER_BLEEDING;
    use crate::navbar;
    use crate::settings;
    use crate::setup::fixtures::{plan, progress};
    use crate::setup::state::SetupRow;
    use crate::setup::state::{RowState, Status};
    use crate::setup::{Report, SetupError};

    /// The shell at the window's default size. Its own `start` fails at once in a test, which has no runtime.
    fn shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx);
        });
        let (shell, cx) = cx.add_window_view(Shell::new);
        cx.simulate_resize(size(px(1280.0), px(720.0)));
        cx.run_until_parked();
        (shell, cx)
    }

    /// The shell inside Kit's `Root`, as `gpui_kit::open_window` puts it: the root is what turns Tab into a focus move
    /// and keeps it inside a focus trap.
    fn shell_in_root(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, None);
            crate::images::test_init(cx);
        });
        let (shell, cx) = super::test_root_shell(cx);
        cx.run_until_parked();
        (shell, cx)
    }

    /// Puts the shell's setup at `status` with `reports` applied, and draws the frame.
    fn replay(shell: &Entity<Shell>, status: Status, reports: Vec<Report>, cx: &mut VisualTestContext) {
        let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
        cx.update(|_, cx| {
            setup.update(cx, |setup, cx| {
                setup.replay(status, reports);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    /// Ends the shell's setup with `error`, and draws the frame.
    fn fail(shell: &Entity<Shell>, error: SetupError, cx: &mut VisualTestContext) {
        let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
        cx.update(|_, cx| {
            setup.update(cx, |setup, cx| {
                setup.fail(error);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    /// What a machine with an RTX card offers: CUDA, and TensorRT on it.
    fn rtx() -> SupportedProviders {
        SupportedProviders { cpu: true, coreml: false, cuda: true, tensorrt: true, webgpu: false }
    }

    /// Ends the shell's setup in success with `providers` offered, and draws the frame.
    fn ready(shell: &Entity<Shell>, providers: SupportedProviders, cx: &mut VisualTestContext) {
        let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
        cx.update(|_, cx| {
            setup.update(cx, |setup, cx| {
                setup.ready(providers);
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    fn tensorrt_up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("tensorrt-overlay").is_some()
    }

    fn dialog_holds_focus(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| shell.read(cx).dialog_focus.contains_focused(window, cx))
    }

    /// The failure `opai` reports for a transfer cut short, with the long reason a real one carries.
    fn transfer() -> SetupError {
        SetupError::Initialize(opai::InitError::Transfer {
            dependency: "NVIDIA CUDA",
            reason: "error sending request for url (https://github.com/vegidio/open-photo-ai/releases/download/cuda/\
                     12.9.1/cuda-12.9.1-linux-x64.7z): connection closed before message completed"
                .into(),
        })
    }

    fn unrecoverable() -> SetupError {
        SetupError::Initialize(opai::InitError::UnsupportedPlatform {
            dependency: "ONNX Runtime",
            os: "plan9",
            arch: "mips",
        })
    }

    fn other() -> SetupError {
        SetupError::Initialize(opai::InitError::AlreadyRunning { holder: None })
    }

    /// The four-row plan with the runtime installed and CUDA part way through its download.
    fn downloading_cuda() -> Vec<Report> {
        vec![
            plan(),
            progress("ONNX Runtime", RowState::Installed, 1.0),
            progress("NVIDIA CUDA", RowState::Downloading, 0.4),
        ]
    }

    fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
        cx.read_from_clipboard().and_then(|item| item.text())
    }

    fn status(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Status {
        cx.update(|_, cx| shell.read(cx).setup.read(cx).status())
    }

    /// Each row's height and whether it has a track.
    fn rows(cx: &mut VisualTestContext) -> Vec<(f32, bool)> {
        const ROWS: [&str; 4] = ["setup-row-0", "setup-row-1", "setup-row-2", "setup-row-3"];
        const TRACKS: [&str; 4] = ["setup-row-0-track", "setup-row-1-track", "setup-row-2-track", "setup-row-3-track"];

        ROWS.iter()
            .zip(TRACKS)
            .map(|(row, track)| {
                let row = cx.debug_bounds(row).expect("every plan row is drawn");
                (f32::from(row.size.height), cx.debug_bounds(track).is_some())
            })
            .collect()
    }

    #[gpui::test]
    fn the_canvas_fills_below_the_navbar_and_stops_above_the_drawer(cx: &mut TestAppContext) {
        let (_, cx) = shell(cx);

        let window = cx.update(|window, _| window.viewport_size());
        let region = cx.debug_bounds("canvas-region").expect("the canvas region is drawn");
        let preview = cx.debug_bounds("preview").expect("the canvas is drawn");

        assert_eq!(region.origin.y, navbar::HEIGHT);
        assert_eq!(region.size.height, window.height - navbar::HEIGHT);
        assert_eq!(preview.origin, region.origin);
        assert_eq!(preview.bottom(), window.height - DRAWER_BLEEDING);
        assert_eq!(region.size.width, window.width - crate::sidebar::WIDTH);
    }

    #[gpui::test]
    fn the_setup_dialog_is_up_only_while_running_or_failed(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);

        for (state, shown) in
            [(Status::Idle, false), (Status::Running, true), (Status::Failed, true), (Status::Ready, false)]
        {
            replay(&shell, state, vec![plan()], cx);
            assert_eq!(cx.debug_bounds("setup-overlay").is_some(), shown, "{state:?}");
        }
    }

    #[gpui::test]
    fn the_setup_dialog_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, vec![plan(), progress("NVIDIA CUDA", RowState::Downloading, 0.4)], cx);

        let card = cx.debug_bounds("setup-card").expect("the dialog is up");
        assert_eq!(card.size.width, crate::setup::dialog::WIDTH);
        assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog holds focus");

        cx.simulate_keystrokes("escape");
        cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(status(&shell, cx), Status::Running);
        assert!(cx.debug_bounds("setup-overlay").is_some());

        let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
        let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
        cx.simulate_click(switch.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
    }

    #[gpui::test]
    fn the_dialog_gives_focus_back_when_it_closes_so_tab_moves_through_the_frame(cx: &mut TestAppContext) {
        let (shell, cx) = shell_in_root(cx);
        replay(&shell, Status::Running, vec![plan()], cx);
        assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog holds focus");

        replay(&shell, Status::Ready, vec![], cx);
        assert!(!cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog kept focus");

        crate::ui::test_press("tab", cx);
        let first = cx.update(|window, cx| window.focused(cx));
        crate::ui::test_press("tab", cx);
        let second = cx.update(|window, cx| window.focused(cx));
        assert!(first.is_some() && first != second, "Tab does not move through the frame");
    }

    #[gpui::test]
    fn the_keyboard_cannot_reach_the_switch_behind_the_setup_dialog(cx: &mut TestAppContext) {
        let (shell, cx) = shell_in_root(cx);
        replay(&shell, Status::Running, vec![plan(), progress("NVIDIA CUDA", RowState::Downloading, 0.4)], cx);
        let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);

        for _ in 0..3 {
            crate::ui::test_press("tab", cx);
            crate::ui::test_press("space", cx);
        }
        cx.run_until_parked();

        assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "a key reached the switch");
        assert!(
            cx.update(|window, cx| shell.read(cx).dialog_focus.contains_focused(window, cx)),
            "Tab took focus out of the dialog"
        );
    }

    #[gpui::test]
    fn only_working_rows_have_a_track_and_the_hand_off_is_one_frame(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        // The design's 40px and 54px rows, as the browser lays `ComponentRow` out: `py-2.5`, the 13px name on the
        // inherited 1.5 line (19.5px), the 14px slot while working, and the 1px `border-b`.
        let (resting, working) = (40.5, 54.5);

        replay(
            &shell,
            Status::Running,
            vec![
                plan(),
                progress("ONNX Runtime", RowState::Installed, 1.0),
                progress("NVIDIA CUDA", RowState::Downloading, 0.4),
            ],
            cx,
        );
        assert_eq!(rows(cx), [(resting, false), (working, true), (resting, false), (resting, false)]);

        // CUDA has finished and cuDNN has not started: CUDA is held in its working state, track and all.
        replay(&shell, Status::Running, vec![progress("NVIDIA CUDA", RowState::Extracting, 1.0)], cx);
        assert_eq!(rows(cx), [(resting, false), (working, true), (resting, false), (resting, false)]);

        // cuDNN's first report: CUDA settles and cuDNN starts in the same frame.
        replay(&shell, Status::Running, vec![progress("NVIDIA cuDNN", RowState::Downloading, 0.0)], cx);
        assert_eq!(rows(cx), [(resting, false), (resting, false), (working, true), (resting, false)]);
    }

    #[gpui::test]
    fn a_transfer_failure_keeps_the_card_height_and_marks_the_row_that_stopped(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        let (resting, working) = (40.5, 54.5);

        // The card's height, on the one-row plan every macOS launch has. One row because a test lays text out with no
        // real glyph widths, so a longer summary would wrap to a third line here that it does not on screen (checked
        // by screenshot for every shape).
        let runtime = Report::Plan(vec![SetupRow::queued("ONNX Runtime", 184_000_000)]);
        replay(&shell, Status::Running, vec![runtime, progress("ONNX Runtime", RowState::Downloading, 0.3)], cx);
        let before = cx.debug_bounds("setup-card").expect("the dialog is up").size.height;
        fail(&shell, transfer(), cx);
        let after = cx.debug_bounds("setup-card").expect("the failure dialog is up").size.height;
        assert_eq!(after, before, "the card changed height when the attempt failed");
        assert_eq!(f32::from(cx.debug_bounds("setup-row-0").unwrap().size.height), working);

        // The four-row plan, failed on CUDA.
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);
        // The stopped row keeps its height with the reason in the track's place, and no row has a track.
        assert_eq!(rows(cx), [(resting, false), (working, false), (resting, false), (resting, false)]);
        let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
        let stopped = cx.debug_bounds("setup-row-1").unwrap();
        assert!(stopped.contains(&reason.center()), "the reason is not in the stopped row");
    }

    #[gpui::test]
    fn try_again_is_withheld_only_where_a_second_attempt_cannot_succeed(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);

        for (error, offered) in [(transfer(), true), (other(), true), (unrecoverable(), false)] {
            let kind = error.failure();
            fail(&shell, error, cx);
            assert_eq!(cx.debug_bounds("setup-retry").is_some(), offered, "{kind:?}");
        }
    }

    #[gpui::test]
    fn the_throttling_note_is_shown_only_for_transfers(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);

        for (error, shown) in [(transfer(), true), (other(), false), (unrecoverable(), false)] {
            let kind = error.failure();
            fail(&shell, error, cx);
            assert_eq!(cx.debug_bounds("setup-note").is_some(), shown, "{kind:?}");
        }
    }

    #[gpui::test]
    fn a_failure_with_no_stopped_row_puts_the_reason_under_the_list(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        // The hand-off: CUDA finished and cuDNN has not reported.
        replay(
            &shell,
            Status::Running,
            vec![
                plan(),
                progress("ONNX Runtime", RowState::Installed, 1.0),
                progress("NVIDIA CUDA", RowState::Extracting, 1.0),
            ],
            cx,
        );
        fail(&shell, other(), cx);

        let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
        let last = cx.debug_bounds("setup-row-3").unwrap();
        assert!(reason.top() > last.bottom(), "the reason is not under the list");
        assert_eq!(rows(cx), [(40.5, false); 4]);
    }

    #[gpui::test]
    fn a_failure_after_every_row_installed_puts_the_reason_under_the_list(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        // `failure-none`: every component finished, then a failure that belongs to none of them.
        let mut reports = vec![plan(), progress("ONNX Runtime", RowState::Installed, 1.0)];
        reports.extend(
            ["NVIDIA CUDA", "NVIDIA cuDNN", "NVIDIA TensorRT"].map(|name| progress(name, RowState::Extracting, 1.0)),
        );
        replay(&shell, Status::Running, reports, cx);
        fail(&shell, other(), cx);

        let reason = cx.debug_bounds("setup-error-reason").expect("the reason is drawn");
        let last = cx.debug_bounds("setup-row-3").unwrap();
        assert!(reason.top() > last.bottom(), "the reason is not under the list");
        assert_eq!(rows(cx), [(40.5, false); 4]);
        assert!(
            cx.debug_bounds("setup-note").is_none(),
            "the throttling note is shown for a failure of another kind"
        );
    }

    #[gpui::test]
    fn the_failure_dialog_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);

        cx.simulate_keystrokes("escape");
        cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
        assert_eq!(status(&shell, cx), Status::Failed);
        assert!(cx.debug_bounds("setup-overlay").is_some());

        let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
        let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
        cx.simulate_click(switch.center(), Modifiers::default());
        assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
    }

    #[gpui::test]
    fn a_click_copies_the_whole_reason_and_confirms_it_for_a_while(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);
        let reason = cx.debug_bounds("setup-error-reason").unwrap().center();

        cx.simulate_click(reason, Modifiers::default());
        // The whole message, including the part the ellipsis hides.
        assert_eq!(clipboard(cx), Some(transfer().to_string()));
        assert!(cx.debug_bounds("setup-error-copied").is_some(), "Copied! is not up");

        // A second copy restarts the timer.
        cx.executor().advance_clock(COPIED_FOR - Duration::from_millis(400));
        cx.run_until_parked();
        cx.simulate_click(reason, Modifiers::default());
        cx.executor().advance_clock(COPIED_FOR - Duration::from_millis(400));
        cx.run_until_parked();
        assert!(cx.debug_bounds("setup-error-copied").is_some(), "the second copy did not restart the timer");

        cx.executor().advance_clock(Duration::from_millis(400));
        cx.run_until_parked();
        assert!(cx.debug_bounds("setup-error-copied").is_none(), "Copied! outlived its timer");
    }

    #[gpui::test]
    fn a_drag_across_the_reason_does_not_copy(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);
        let reason = cx.debug_bounds("setup-error-reason").unwrap();

        let from = point(reason.left() + px(4.0), reason.center().y);
        let to = point(reason.left() + px(120.0), reason.center().y);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());

        assert_ne!(clipboard(cx), Some(transfer().to_string()));
        assert!(cx.debug_bounds("setup-error-copied").is_none());
    }

    #[gpui::test]
    fn try_again_returns_to_progress_with_the_previous_rows_and_draws_a_second_failure(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);
        let at = cx.debug_bounds("setup-error-reason").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        assert!(cx.debug_bounds("setup-error-copied").is_some());

        // Every state the setup passes through on the way.
        let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
        let seen = Rc::new(RefCell::new(Vec::new()));
        let _observer = cx.update(|_, cx| {
            let seen = seen.clone();
            cx.observe(&setup, move |setup, cx| {
                let setup = setup.read(cx);
                seen.borrow_mut().push((setup.status(), setup.rows().len()));
            })
        });

        let at = cx.debug_bounds("setup-retry").unwrap().center();
        cx.simulate_click(at, Modifiers::default());

        // Back to Running with the previous plan's rows - and then, since a test has no async runtime, a second
        // failure of its own.
        assert_eq!(seen.borrow().first(), Some(&(Status::Running, 4)));
        assert_eq!(status(&shell, cx), Status::Failed);
        assert!(cx.debug_bounds("setup-overlay").is_some());
        assert!(cx.update(|window, cx| shell.read(cx).dialog_focus.is_focused(window)), "the dialog lost focus");
        assert!(cx.debug_bounds("setup-error-copied").is_none(), "Copied! survived Try again");

        // The second failure's reason is what is drawn and copied.
        let at = cx.debug_bounds("setup-error-reason").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(clipboard(cx).as_deref(), Some("the async runtime was never started"));
    }

    #[test]
    fn the_rule_derives_at_most_one_dialog() {
        let none = SupportedProviders::detect(false, false);
        let cuda_only = SupportedProviders { tensorrt: false, ..rtx() };

        for providers in [None, Some(&none), Some(&cuda_only), Some(&rtx())] {
            for asked in [false, true] {
                // Installing or failed: the setup dialog, whatever else is true.
                for settings_open in [false, true] {
                    assert_eq!(
                        Modal::of(Status::Running, providers, asked, settings_open, false, false, false, false),
                        Some(Modal::Setup)
                    );
                    assert_eq!(
                        Modal::of(Status::Failed, providers, asked, settings_open, false, false, false, false),
                        Some(Modal::Setup)
                    );
                }
                // Before anything has reported work: nothing but Settings, if it is open.
                assert_eq!(Modal::of(Status::Idle, providers, asked, false, false, false, false, false), None);
                assert_eq!(
                    Modal::of(Status::Idle, providers, asked, true, false, false, false, false),
                    Some(Modal::Settings)
                );
            }
        }

        // Ready: the question only where TensorRT is offered and it has not been answered, over Settings.
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), false, false, false, false, false, false),
            Some(Modal::TensorRt)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), false, true, false, false, false, false),
            Some(Modal::TensorRt)
        );
        assert_eq!(Modal::of(Status::Ready, Some(&rtx()), true, false, false, false, false, false), None);
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), true, true, false, false, false, false),
            Some(Modal::Settings)
        );
        assert_eq!(Modal::of(Status::Ready, Some(&cuda_only), false, false, false, false, false, false), None);
        assert_eq!(Modal::of(Status::Ready, Some(&none), false, false, false, false, false, false), None);
        assert_eq!(Modal::of(Status::Ready, None, false, false, false, false, false, false), None);

        // The Select faces dialog last: setup, the TensorRT question and Settings all take precedence.
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, true, false, false, false),
            Some(Modal::Faces)
        );
        assert_eq!(
            Modal::of(Status::Running, Some(&none), false, false, true, false, false, false),
            Some(Modal::Setup)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), false, false, true, false, false, false),
            Some(Modal::TensorRt)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, true, true, false, false, false),
            Some(Modal::Settings)
        );

        // The Crop/Rotate dialog after every other.
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, false, true, false, false),
            Some(Modal::Crop)
        );
        assert_eq!(
            Modal::of(Status::Running, Some(&none), false, false, false, true, false, false),
            Some(Modal::Setup)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), false, false, false, true, false, false),
            Some(Modal::TensorRt)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, true, false, true, false, false),
            Some(Modal::Settings)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, true, true, false, false),
            Some(Modal::Faces)
        );

        // The export dialog after every other.
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, false, false, true, false),
            Some(Modal::Export)
        );
        assert_eq!(
            Modal::of(Status::Running, Some(&none), false, false, false, false, true, false),
            Some(Modal::Setup)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, true, false, false, true, false),
            Some(Modal::Settings)
        );
        assert_eq!(Modal::of(Status::Ready, Some(&none), false, false, false, true, true, false), Some(Modal::Crop));

        // The About dialog after every other.
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, false, false, false, true),
            Some(Modal::About)
        );
        assert_eq!(
            Modal::of(Status::Idle, Some(&none), false, false, false, false, false, true),
            Some(Modal::About)
        );
        assert_eq!(
            Modal::of(Status::Running, Some(&none), false, false, false, false, false, true),
            Some(Modal::Setup)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&rtx()), false, false, false, false, false, true),
            Some(Modal::TensorRt)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, true, false, false, false, true),
            Some(Modal::Settings)
        );
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, true, false, false, true),
            Some(Modal::Faces)
        );
        assert_eq!(Modal::of(Status::Ready, Some(&none), false, false, false, true, false, true), Some(Modal::Crop));
        assert_eq!(
            Modal::of(Status::Ready, Some(&none), false, false, false, false, true, true),
            Some(Modal::Export)
        );
    }

    #[gpui::test]
    fn the_tensorrt_question_is_up_only_when_ready_with_tensorrt_and_unanswered(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        // A test's own start fails at once: the setup dialog, never the question.
        assert!(cx.debug_bounds("setup-overlay").is_some());
        assert!(!tensorrt_up(cx));

        // Ready without TensorRT.
        ready(&shell, SupportedProviders { tensorrt: false, ..rtx() }, cx);
        assert!(!tensorrt_up(cx));

        // Ready with it, and unanswered.
        ready(&shell, rtx(), cx);
        assert!(tensorrt_up(cx));
        assert!(cx.debug_bounds("setup-overlay").is_none(), "both dialogs are up");
        let card = cx.debug_bounds("tensorrt-card").expect("the card is drawn");
        assert_eq!(card.size.width, crate::tensorrt::WIDTH);

        // Answered on an earlier launch.
        cx.update(|_, cx| settings::answer_tensorrt(cx, true));
        cx.run_until_parked();
        assert!(!tensorrt_up(cx));
    }

    #[gpui::test]
    fn the_tensorrt_question_is_never_up_while_the_setup_dialog_is(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);

        for status in [Status::Running, Status::Failed] {
            replay(&shell, status, downloading_cuda(), cx);
            assert!(cx.debug_bounds("setup-overlay").is_some(), "{status:?}");
            assert!(!tensorrt_up(cx), "{status:?}");
        }
    }

    #[gpui::test]
    fn the_tensorrt_question_cannot_be_dismissed_and_blocks_what_is_behind_it(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        ready(&shell, rtx(), cx);
        assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");

        cx.simulate_keystrokes("escape");
        cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(tensorrt_up(cx), "dismissed without an answer");
        assert!(!cx.update(|_, cx| settings::tensorrt_asked(cx)), "a dismissal was recorded as an answer");

        let autopilot = cx.update(|_, cx| settings::get(cx).autopilot);
        let switch = cx.debug_bounds("autopilot-switch").expect("the switch is drawn behind the dialog");
        cx.simulate_click(switch.center(), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| settings::get(cx).autopilot), autopilot, "the click reached the switch");
    }

    #[gpui::test]
    fn tab_stays_inside_the_tensorrt_question(cx: &mut TestAppContext) {
        let (shell, cx) = shell_in_root(cx);
        ready(&shell, rtx(), cx);
        assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");

        for press in 0..4 {
            crate::ui::test_press("tab", cx);
            assert!(dialog_holds_focus(&shell, cx), "Tab {press} took focus out of the question");
        }
        assert!(tensorrt_up(cx));
    }

    /// Answers the question with the button `answer` and checks it is down with `processor` recorded.
    fn answer_sets(answer: &'static str, processor: opai::ExecutionProvider, cx: &mut TestAppContext) {
        let (shell, cx) = shell_in_root(cx);
        // A processor neither answer sets, so each answer is seen to write its own.
        cx.update(|_, cx| settings::update(cx, |settings| settings.processor = opai::ExecutionProvider::CoreMl));
        ready(&shell, rtx(), cx);

        let at = cx.debug_bounds(answer).expect("the answer is drawn").center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();

        assert!(!tensorrt_up(cx), "{answer} left the question up");
        assert_eq!(cx.update(|_, cx| settings::get(cx).processor), processor, "{answer}");
        assert!(cx.update(|_, cx| settings::tensorrt_asked(cx)), "{answer} was not recorded");
        assert!(!dialog_holds_focus(&shell, cx), "{answer}: the question kept focus");
    }

    #[gpui::test]
    fn yes_takes_the_question_down_and_sets_the_automatic_processor(cx: &mut TestAppContext) {
        answer_sets("tensorrt-yes", opai::ExecutionProvider::Auto, cx);
    }

    #[gpui::test]
    fn no_takes_the_question_down_and_sets_cuda(cx: &mut TestAppContext) {
        answer_sets("tensorrt-no", opai::ExecutionProvider::Cuda, cx);
    }

    #[gpui::test]
    fn a_retry_that_succeeds_after_a_failure_asks_the_question(cx: &mut TestAppContext) {
        let (shell, cx) = shell(cx);
        replay(&shell, Status::Running, downloading_cuda(), cx);
        fail(&shell, transfer(), cx);
        assert!(cx.debug_bounds("setup-overlay").is_some());
        assert!(!tensorrt_up(cx));

        ready(&shell, rtx(), cx);
        assert!(cx.debug_bounds("setup-overlay").is_none());
        assert!(tensorrt_up(cx));
        assert!(dialog_holds_focus(&shell, cx), "the question does not hold focus");
    }

    /// The shell in Kit's `Root`, set up on a machine without TensorRT, with its settings in `dir` (or this session's
    /// only).
    fn settings_shell(
        dir: Option<std::path::PathBuf>,
        cx: &mut TestAppContext,
    ) -> (Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::test_init(cx);
            settings::init_in(cx, dir);
            crate::images::test_init(cx);
        });
        let (shell, cx) = super::test_root_shell(cx);
        ready(&shell, SupportedProviders::detect(false, false), cx);
        (shell, cx)
    }

    /// GPUI 0.3.14 lays out a deferred draw after a re-rendering parent has stopped forcing its cached children to
    /// redraw, so a cached view inside the overlay would replay a range saved in an older frame: the wrong output, or
    /// a panic in `Scene` (the crash this guards against). The dialog is drawn uncached there, so it is rebuilt every
    /// time the modal layer is.
    #[gpui::test]
    fn the_dialog_is_rebuilt_every_time_the_modal_layer_is(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        press("navbar-settings", cx);
        let (navbar, modal_layer, dialog) = cx.update(|_, cx| {
            let shell = shell.read(cx);
            (shell.navbar.clone(), shell.modal_layer.clone(), shell.settings.as_ref().unwrap().0.clone())
        });
        let frame = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            })
        };
        let renders =
            |cx: &mut VisualTestContext| cx.update(|_, cx| (modal_layer.read(cx).renders, dialog.read(cx).renders));
        frame(cx);
        let before = renders(cx);
        // Frames in which other views change, then one in which the modal layer alone redraws, the dialog unchanged.
        for _ in 0..3 {
            cx.update(|_, cx| navbar.update(cx, |_, cx| cx.notify()));
            frame(cx);
        }
        cx.update(|_, cx| modal_layer.update(cx, |_, cx| cx.notify()));
        frame(cx);
        frame(cx);

        let after = renders(cx);
        let (layer, dialog) = (after.0 - before.0, after.1 - before.1);
        assert!(layer > 0, "the modal layer never redrew");
        assert_eq!(
            dialog, layer,
            "the dialog replayed an older frame instead of being rebuilt with the modal layer"
        );
        assert!(settings_up(cx), "the dialog is not drawn");
    }

    fn settings_up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("settings-overlay").is_some()
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    /// The open dialog's draft, edited with every preference General holds away from its default.
    fn edit_general(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
        let dialog = cx.update(|_, cx| shell.read(cx).settings.as_ref().expect("the dialog is open").0.clone());
        cx.update(|_, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.edit(
                    |draft| {
                        draft.language = crate::i18n::Language::from_tag("de");
                        draft.background = settings::Background::Dotted;
                        draft.analytics = false;
                    },
                    cx,
                )
            })
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_settings_button_opens_the_dialog_on_general(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        assert!(!settings_up(cx));

        press("navbar-settings", cx);

        assert!(settings_up(cx), "the button did not open the dialog");
        let card = cx.debug_bounds("settings-card").expect("the card is drawn");
        assert_eq!(card.size, size(super::settings::dialog::WIDTH, super::settings::dialog::HEIGHT));
        assert!(
            cx.debug_bounds("settings-page-title").is_some() && cx.debug_bounds("settings-page-description").is_some()
        );
        assert!(cx.debug_bounds("settings-language-trigger").is_some(), "General is not the page showing");
        assert!(dialog_holds_focus(&shell, cx), "the dialog does not hold focus");
    }

    #[gpui::test]
    fn a_backdrop_press_leaves_the_dialog_up_and_escape_and_the_close_control_discard_it(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);

        press("navbar-settings", cx);
        edit_general(&shell, cx);
        cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(settings_up(cx), "a backdrop press closed the dialog");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!settings_up(cx), "Escape did not close the dialog");
        assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default(), "Escape kept the draft");
        assert!(!dialog_holds_focus(&shell, cx), "the closed dialog kept focus");

        press("navbar-settings", cx);
        edit_general(&shell, cx);
        press("settings-close", cx);
        assert!(!settings_up(cx), "the close control did not close the dialog");
        assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default(), "closing kept the draft");
    }

    #[gpui::test]
    fn reopening_starts_on_general_with_a_fresh_draft(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        press("navbar-settings", cx);
        edit_general(&shell, cx);
        press("settings-cancel", cx);

        press("navbar-settings", cx);
        let dialog = cx.update(|_, cx| shell.read(cx).settings.as_ref().unwrap().0.clone());
        assert_eq!(cx.update(|_, cx| dialog.read(cx).draft()), settings::Settings::default());
    }

    #[gpui::test]
    fn cancel_after_changing_all_three_leaves_the_store_and_the_file_unchanged(cx: &mut TestAppContext) {
        let _serial = settings::test_ordered_writes();
        let dir = rust_sak::fs::mk_temp_dir("gui-settings-cancel").unwrap();
        let (shell, cx) = settings_shell(Some(dir.path().to_path_buf()), cx);

        press("navbar-settings", cx);
        edit_general(&shell, cx);
        press("settings-cancel", cx);

        assert!(!settings_up(cx));
        assert_eq!(cx.update(|_, cx| settings::get(cx)), settings::Settings::default());
        assert!(!dir.path().join(settings::FILE).exists(), "Cancel wrote the settings file");
    }

    #[gpui::test]
    fn save_writes_all_three_and_switches_the_interface_language(cx: &mut TestAppContext) {
        let _serial = settings::test_ordered_writes();
        // `apply` records rather than switches in a test: the locale is process-wide, and the tests beside this one draw
        // in it.
        let dir = rust_sak::fs::mk_temp_dir("gui-settings-save").unwrap();
        let (shell, cx) = settings_shell(Some(dir.path().to_path_buf()), cx);

        press("navbar-settings", cx);
        edit_general(&shell, cx);
        press("settings-save", cx);

        assert!(!settings_up(cx), "Save did not close the dialog");
        let saved = cx.update(|_, cx| settings::get(cx));
        assert_eq!(saved.language.map(crate::i18n::Language::tag), Some("de"));
        assert_eq!(saved.background, settings::Background::Dotted);
        assert!(!saved.analytics);
        assert_eq!(
            crate::i18n::test_applied(),
            crate::i18n::Language::from_tag("de").into_iter().collect::<Vec<_>>(),
            "the interface was not switched to German"
        );

        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(settings::FILE)).unwrap()).unwrap();
        assert_eq!(written["language"], "de");
        assert_eq!(written["background"], "dotted");
        assert_eq!(written["analytics"], false);
    }

    // ── Usage events ──

    #[gpui::test]
    fn the_application_becomes_ready_once_with_what_it_runs_with_and_the_windows_size(cx: &mut TestAppContext) {
        let recording = crate::test_log::Recording::start();
        let (shell, cx) = shell(cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));
        assert!(recording.recorded().sent("app_ready").is_empty(), "sent before setup was ready");

        ready(&shell, SupportedProviders::detect(false, false), cx);
        ready(&shell, SupportedProviders::detect(false, false), cx);

        let sent = recording.recorded().sent("app_ready");
        let [ready] = sent.as_slice() else { panic!("expected one app_ready: {sent:#?}") };
        let expected = settings::Settings::default();
        assert_eq!(ready.field("processor"), Some("auto"));
        assert_eq!(ready.field("background"), Some("dotted"));
        assert_eq!(ready.field("autopilot"), Some(expected.autopilot.to_string().as_str()));
        assert_eq!(ready.field("language"), Some(crate::i18n::Language::detected().tag()));
        assert_eq!((ready.field("window_width"), ready.field("window_height")), (Some("1280"), Some("720")));
    }

    #[gpui::test]
    fn a_save_that_changes_nothing_sends_nothing(cx: &mut TestAppContext) {
        let (_, cx) = settings_shell(None, cx);
        let recording = crate::test_log::Recording::start();

        press("navbar-settings", cx);
        press("settings-save", cx);

        assert!(!settings_up(cx));
        assert!(recording.recorded().sent_names().is_empty(), "{:?}", recording.recorded().sent_names());
    }

    #[gpui::test]
    fn a_save_that_turns_analytics_on_and_changes_the_language_names_only_the_language(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.analytics = false));
        let recording = crate::test_log::Recording::start();

        press("navbar-settings", cx);
        let dialog = cx.update(|_, cx| shell.read(cx).settings.as_ref().expect("the dialog is open").0.clone());
        cx.update(|_, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.edit(
                    |draft| {
                        draft.analytics = true;
                        draft.language = crate::i18n::Language::from_tag("de");
                    },
                    cx,
                )
            })
        });
        press("settings-save", cx);

        let sent = recording.recorded().sent("settings_saved");
        let [saved] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!(saved.field("changed"), Some("language"));
        assert!(cx.update(|_, cx| settings::get(cx).analytics));
    }

    #[gpui::test]
    fn a_save_that_turns_analytics_off_sends_no_event_and_still_saves(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        let recording = crate::test_log::Recording::start();

        press("navbar-settings", cx);
        edit_general(&shell, cx);
        press("settings-save", cx);

        assert!(recording.recorded().sent_names().is_empty(), "{:?}", recording.recorded().sent_names());
        let saved = cx.update(|_, cx| settings::get(cx));
        assert!(!saved.analytics);
        assert_eq!(saved.background, settings::Background::Dotted);
    }

    #[gpui::test]
    fn answering_the_tensorrt_question_sends_the_answer(cx: &mut TestAppContext) {
        let recording = crate::test_log::Recording::start();

        answer_sets("tensorrt-no", opai::ExecutionProvider::Cuda, cx);

        let sent = recording.recorded().sent("tensorrt_prompt_answered");
        let [answered] = sent.as_slice() else { panic!("{sent:#?}") };
        assert_eq!(answered.field("accepted"), Some("false"));
    }

    #[gpui::test]
    fn save_keeps_a_preference_outside_the_surface_that_changed_while_it_was_open(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        press("navbar-settings", cx);
        edit_general(&shell, cx);

        // Autopilot, behind the dialog, changed by another writer.
        cx.update(|_, cx| settings::update(cx, |settings| settings.autopilot = false));
        press("settings-save", cx);

        assert!(!cx.update(|_, cx| settings::get(cx).autopilot), "the stale draft overwrote Autopilot");
    }

    #[gpui::test]
    fn the_animating_particle_field_redraws_none_of_the_regions_around_it(cx: &mut TestAppContext) {
        let (_, cx) = super::test_frame(cx);
        // The field only asks for frames in an active window.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let shell = cx.update(|window, cx| {
            let root = gpui_kit::base::Root::read(window, cx).view().clone();
            root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"))
        });
        let renders = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let shell = shell.read(cx);
                [
                    shell.background.read(cx).renders,
                    shell.navbar.read(cx).renders,
                    shell.drawer.read(cx).renders,
                    shell.sidebar.read(cx).renders,
                ]
            })
        };
        let before = renders(cx);

        for _ in 0..3 {
            cx.update(|window, cx| {
                assert!(window.simulate_next_frame(cx) > 0, "the particle field asked for no frame");
                window.draw(cx).clear(cx);
            });
        }

        let after = renders(cx);
        assert_eq!(after[0], before[0] + 3, "the background did not redraw on every frame");
        assert_eq!(after[1..], before[1..], "a frame of the particle field redrew the navbar, drawer or sidebar");
    }

    /// The "Update Available" pulse redraws the button, which is its own view, and never the cached navbar around it.
    #[gpui::test]
    fn the_update_pulse_does_not_redraw_the_navbar(cx: &mut TestAppContext) {
        let (_, cx) = super::test_frame(cx);
        cx.update(|_, cx| crate::update::set(crate::update::UpdateCheck::Outdated, cx));
        cx.run_until_parked();
        let navbar = cx.update(|window, cx| {
            let root = gpui_kit::base::Root::read(window, cx).view().clone();
            let shell = root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
            shell.read(cx).navbar.clone()
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let before = cx.update(|_, cx| navbar.read(cx).renders);

        for _ in 0..3 {
            cx.update(|window, cx| {
                assert!(window.simulate_next_frame(cx) > 0, "the pulse asked for no frame");
                window.draw(cx).clear(cx);
            });
        }

        assert_eq!(cx.update(|_, cx| navbar.read(cx).renders), before, "a frame of the pulse redrew the navbar");
        assert!(cx.debug_bounds("navbar-update").is_some(), "the cached navbar lost the button");
    }

    #[gpui::test]
    fn the_animating_particle_field_does_not_redraw_the_dialog_over_it(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        ready(&shell, rtx(), cx);
        assert!(tensorrt_up(cx));
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        // Past the dialog's own fade-in, which asks for frames of its own while it runs.
        cx.executor().advance_clock(Duration::from_secs(1));
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        let renders = |cx: &mut VisualTestContext| cx.update(|_, cx| shell.read(cx).modal_layer.read(cx).renders);
        let before = renders(cx);

        for _ in 0..3 {
            cx.update(|window, cx| {
                assert!(window.simulate_next_frame(cx) > 0, "the particle field asked for no frame");
                window.draw(cx).clear(cx);
            });
        }

        assert_eq!(renders(cx), before, "a frame of the particle field rebuilt the dialog");
        assert!(tensorrt_up(cx), "the cached dialog is no longer drawn");
    }

    #[gpui::test]
    fn the_canvas_draws_the_particle_field_by_default_and_the_dots_when_chosen(cx: &mut TestAppContext) {
        let (_, cx) = settings_shell(None, cx);
        assert!(cx.debug_bounds("preview-particles").is_some(), "the default is not the particle field");
        assert!(cx.debug_bounds("preview-dotted").is_none());

        cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));
        cx.run_until_parked();
        assert!(cx.debug_bounds("preview-dotted").is_some(), "Dotted does not draw the dots");
        assert!(cx.debug_bounds("preview-particles").is_none());
    }

    #[gpui::test]
    fn the_canvas_keeps_its_surface_until_save(cx: &mut TestAppContext) {
        let (_, cx) = settings_shell(None, cx);
        press("navbar-settings", cx);

        press("settings-background-dotted", cx);
        assert!(cx.debug_bounds("preview-particles").is_some(), "the canvas followed the draft");

        press("settings-save", cx);
        assert!(cx.debug_bounds("preview-dotted").is_some(), "the canvas did not follow Save");
    }

    #[gpui::test]
    fn the_stored_background_is_chosen_when_the_dialog_opens(cx: &mut TestAppContext) {
        let (shell, cx) = settings_shell(None, cx);
        cx.update(|_, cx| settings::update(cx, |settings| settings.background = settings::Background::Dotted));

        press("navbar-settings", cx);
        let dialog = cx.update(|_, cx| shell.read(cx).settings.as_ref().unwrap().0.clone());
        assert_eq!(cx.update(|_, cx| dialog.read(cx).draft().background), settings::Background::Dotted);
    }

    #[gpui::test]
    fn escape_closes_the_language_menu_without_closing_the_dialog(cx: &mut TestAppContext) {
        let (_, cx) = settings_shell(None, cx);
        press("navbar-settings", cx);
        press("settings-language-trigger", cx);
        assert!(cx.debug_bounds("settings-language-menu").is_some(), "the menu did not open");
        for index in 0..14 {
            let item: &'static str = Box::leak(format!("settings-language-item-{index}").into_boxed_str());
            assert!(cx.debug_bounds(item).is_some(), "language {index} is not listed");
        }

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-language-menu").is_none(), "Escape left the menu open");
        assert!(settings_up(cx), "Escape on the menu closed the dialog");
    }

    #[gpui::test]
    fn the_settings_dialog_never_opens_over_the_setup_dialog_or_the_tensorrt_question(cx: &mut TestAppContext) {
        let (shell, cx) = shell_in_root(cx);
        let open = |cx: &mut VisualTestContext| {
            let navbar = cx.update(|_, cx| shell.read(cx).navbar.clone());
            cx.update(|_, cx| navbar.update(cx, |_, cx| cx.emit(crate::navbar::OpenSettings)));
            cx.run_until_parked();
        };

        replay(&shell, Status::Running, downloading_cuda(), cx);
        open(cx);
        assert!(!settings_up(cx), "opened over the setup dialog");

        ready(&shell, rtx(), cx);
        open(cx);
        assert!(!settings_up(cx), "opened over the TensorRT question");

        cx.update(|_, cx| settings::answer_tensorrt(cx, true));
        cx.run_until_parked();
        assert!(!settings_up(cx), "a refused open came up later");
        open(cx);
        assert!(settings_up(cx), "Settings did not open once nothing else was up");
    }
}

#[cfg(test)]
mod autopilot_tests {
    use gpui_kit as gpui;
    use gpui_kit::{TestAppContext, VisualTestContext};

    use crate::images::backend::SuggestError;
    use crate::images::{test_admit, test_record};

    /// Lets a notice slide in, and answers whether the Autopilot one is drawn.
    fn notice(cx: &mut VisualTestContext) -> bool {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.debug_bounds("autopilot-failed-notice").is_some()
    }

    fn answered(answer: Result<opai::Suggestions, SuggestError>, cx: &mut TestAppContext) -> bool {
        let (scripted, cx) = super::test_frame(cx);
        scripted.hold_suggestions();
        test_admit(vec![test_record("/photos/a.jpg", 4000, 3000)], cx);

        scripted.answer_suggest(answer);
        cx.run_until_parked();
        notice(cx)
    }

    #[gpui::test]
    fn a_failed_analysis_raises_its_notice(cx: &mut TestAppContext) {
        assert!(answered(Err(SuggestError::Failed("unreadable".into())), cx));
    }

    #[gpui::test]
    fn a_stopped_analysis_raises_nothing(cx: &mut TestAppContext) {
        assert!(!answered(Err(SuggestError::Stopped), cx));
    }
}

#[cfg(test)]
mod crop_tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;

    use gpui_kit as gpui;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::{Modal, Shell};
    use crate::images::crop::Crop;
    use crate::images::crop::tests::crop;
    use crate::images::framings::{self, Reframed};
    use crate::images::{files, test_admit, test_record};

    const A: &str = "/photos/a.jpg";

    /// The window, set up, with `/photos/a.jpg` (4000 × 3000) open.
    fn frame(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = super::test_frame(cx);
        cx.update(|window, _| window.activate_window());
        test_admit(vec![test_record(A, 4000, 3000)], cx);
        cx
    }

    fn shell(cx: &mut VisualTestContext) -> gpui_kit::Entity<Shell> {
        cx.update(|window, cx| {
            let root = gpui_kit::base::Root::read(window, cx).view().clone();
            root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"))
        })
    }

    fn modal(cx: &mut VisualTestContext) -> Option<Modal> {
        let shell = shell(cx);
        cx.update(|_, cx| shell.read(cx).modal(cx))
    }

    fn open(cx: &mut VisualTestContext) {
        cx.update(|_, cx| crate::crop::open(Path::new(A), cx));
        cx.run_until_parked();
    }

    fn up(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("crop-overlay").is_some()
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn framing(cx: &mut VisualTestContext) -> Option<Crop> {
        cx.update(|_, cx| framings::get(Path::new(A), cx))
    }

    fn set_framing(framing: Option<Crop>, cx: &mut VisualTestContext) {
        cx.update(|_, cx| framings::set(Path::new(A), framing, cx));
        cx.run_until_parked();
    }

    /// Counts every `Reframed` from now on.
    fn count_reframed(cx: &mut VisualTestContext) -> Rc<Cell<usize>> {
        let count = Rc::new(Cell::new(0));
        let counting = count.clone();
        cx.update(|_, cx| {
            cx.subscribe(&framings::framings(cx), move |_, _: &Reframed, _| counting.set(counting.get() + 1))
                .detach();
        });
        count
    }

    fn cropper(cx: &mut VisualTestContext) -> gpui_kit::Entity<crate::crop::cropper::Cropper> {
        let dialog = super::test_crop_dialog(cx).expect("the dialog is open");
        cx.update(|_, cx| dialog.read(cx).cropper().clone())
    }

    // 4.1

    #[gpui::test]
    fn opening_over_a_framed_image_seeds_the_cropper_with_its_framing(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let recorded = crop(120, 80, 2000, 1500, -12_000, false, true);
        set_framing(Some(recorded), cx);

        open(cx);

        assert_eq!(modal(cx), Some(Modal::Crop));
        let cropper = cropper(cx);
        assert_eq!(cx.update(|_, cx| cropper.read(cx).crop()), Some(recorded));
        assert_eq!(cx.update(|_, cx| cropper.read(cx).fine_rotation()), -12.0);
        let dialog = super::test_crop_dialog(cx).unwrap();
        assert_eq!(cx.update(|_, cx| dialog.read(cx).shown_rotation(cx)), -12.0, "the slider is not seeded");
    }

    #[gpui::test]
    fn the_dialog_does_not_open_over_settings_and_settings_does_not_open_over_it(cx: &mut TestAppContext) {
        let cx = frame(cx);
        press("navbar-settings", cx);
        open(cx);
        assert!(!up(cx), "the dialog opened over Settings");
        assert_eq!(modal(cx), Some(Modal::Settings));
        press("settings-cancel", cx);

        open(cx);
        let shell = shell(cx);
        let navbar = cx.update(|_, cx| shell.read(cx).navbar.clone());
        cx.update(|_, cx| navbar.update(cx, |_, cx| cx.emit(crate::navbar::OpenSettings)));
        cx.run_until_parked();
        assert!(up(cx), "Settings took the dialog down");
        assert_eq!(modal(cx), Some(Modal::Crop));
        assert!(cx.debug_bounds("settings-overlay").is_none(), "Settings opened over the dialog");
    }

    #[gpui::test]
    fn the_dialog_does_not_open_for_an_image_it_cannot_frame(cx: &mut TestAppContext) {
        let (_, cx) = super::test_frame(cx);
        let mut unmeasured = test_record(A, 4000, 3000);
        unmeasured.dimensions = None;
        test_admit(vec![unmeasured], cx);
        open(cx);
        assert!(!up(cx));
        cx.update(|_, cx| crate::crop::open(Path::new("/photos/not-open.jpg"), cx));
        cx.run_until_parked();
        assert!(!up(cx));
    }

    #[gpui::test]
    fn closing_the_image_closes_the_dialog_with_nothing_recorded(cx: &mut TestAppContext) {
        let cx = frame(cx);
        open(cx);
        press("crop-rotate", cx);

        cx.update(|_, cx| {
            files::files(cx).update(cx, |files, cx| {
                files.close(Path::new(A));
                cx.notify();
            })
        });
        cx.run_until_parked();

        assert!(!up(cx), "the dialog stayed up over a closed image");
        assert_eq!(modal(cx), None);
        assert_eq!(framing(cx), None);
    }

    // 4.2

    #[gpui::test]
    fn escape_the_close_control_and_cancel_leave_the_framing_as_it_was(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let recorded = crop(10, 10, 3000, 2000, 0, false, false);
        set_framing(Some(recorded), cx);
        let reframed = count_reframed(cx);

        for way_out in ["escape", "crop-close", "crop-cancel"] {
            open(cx);
            press("crop-rotate", cx);
            press("crop-ratio-16:9:unmarked", cx);
            match way_out {
                "escape" => {
                    cx.simulate_keystrokes("escape");
                    cx.run_until_parked();
                }
                selector => press(selector, cx),
            }
            assert!(!up(cx), "{way_out} left the dialog up");
            assert_eq!(framing(cx), Some(recorded), "{way_out} wrote the framing");
        }
        assert_eq!(reframed.get(), 0);
    }

    #[gpui::test]
    fn a_backdrop_press_leaves_the_dialog_up(cx: &mut TestAppContext) {
        let cx = frame(cx);
        open(cx);
        cx.simulate_click(point(px(10.0), px(360.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(up(cx), "a press on the backdrop closed the dialog");
    }

    #[gpui::test]
    fn applying_a_new_rectangle_reframes_once_and_the_navbar_reports_it(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let reframed = count_reframed(cx);
        open(cx);
        let cropper = cropper(cx);
        cx.update(|_, cx| {
            cropper.update(cx, |cropper, cx| {
                cropper.set_width(1200, cx);
                cropper.set_height(800, cx);
            })
        });
        cx.run_until_parked();

        press("crop-apply", cx);

        assert!(!up(cx), "Apply left the dialog up");
        assert_eq!(reframed.get(), 1);
        assert_eq!(framing(cx), Some(crop(0, 0, 1200, 800, 0, false, false)));
        // The navbar compares three sizes, the framed one among them, once an image is framed.
        let trigger = cx.debug_bounds("navbar-dimensions").expect("the navbar reports dimensions");
        cx.simulate_mouse_move(trigger.center(), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("navbar-dimensions-cropped").is_some(), "the navbar does not report the framing");
    }

    #[gpui::test]
    fn applying_without_a_change_reframes_nothing(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let reframed = count_reframed(cx);
        open(cx);
        press("crop-apply", cx);
        assert_eq!((reframed.get(), framing(cx)), (0, None), "an untouched unframed image was framed");

        // Framed with a turn and a mirror, so the seed has to split the turn back and keep the rectangle exactly.
        let recorded = crop(37, 41, 2111, 1333, -45_000, true, false);
        set_framing(Some(recorded), cx);
        let reframed = count_reframed(cx);
        open(cx);
        press("crop-apply", cx);
        assert_eq!((reframed.get(), framing(cx)), (0, Some(recorded)), "an untouched framed image was reframed");
    }

    #[gpui::test]
    fn applying_an_unchanged_framing_sends_nothing(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let recording = crate::test_log::Recording::start();
        open(cx);
        press("crop-apply", cx);

        set_framing(Some(crop(37, 41, 2111, 1333, -45_000, true, false)), cx);
        open(cx);
        press("crop-apply", cx);

        assert!(recording.recorded().sent("crop_applied").is_empty(), "{:#?}", recording.recorded().events);
    }

    #[gpui::test]
    fn applying_a_mirror_sends_what_the_framing_does_and_not_where(cx: &mut TestAppContext) {
        let cx = frame(cx);
        let recording = crate::test_log::Recording::start();
        open(cx);
        press("crop-flip-horizontal", cx);
        press("crop-apply", cx);

        let sent = recording.recorded().sent("crop_applied");
        let [applied] = sent.as_slice() else { panic!("{sent:#?}") };
        let mut fields: Vec<_> = applied.fields.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        fields.sort();
        assert_eq!(
            fields,
            [("flipped", "true"), ("has_ratio", "false"), ("message", "crop_applied"), ("rotated", "false")]
        );
    }

    #[gpui::test]
    fn reset_then_apply_records_no_framing(cx: &mut TestAppContext) {
        let cx = frame(cx);
        set_framing(Some(crop(100, 100, 1000, 1000, 30_000, true, true)), cx);
        open(cx);
        press("crop-reset", cx);
        press("crop-apply", cx);
        assert_eq!(framing(cx), None);
    }

    // 4.3

    #[gpui::test]
    fn the_miniatures_button_is_drawn_only_with_an_image_and_opens_the_dialog_on_it(cx: &mut TestAppContext) {
        let (scripted, cx) = super::test_frame(cx);
        assert!(cx.debug_bounds("sidebar-crop").is_none(), "the button is drawn with nothing open");

        test_admit(vec![test_record(A, 4000, 3000)], cx);
        // The miniature is drawn once its rendition lands.
        scripted.land(&test_record(A, 4000, 3000).identity.unwrap(), Some((4000, 3000)));
        cx.run_until_parked();
        let button = cx.debug_bounds("sidebar-crop").expect("the button is not drawn with an image");
        let area = cx.debug_bounds("sidebar-miniature").expect("the miniature is drawn");
        assert!(button.right() <= px(1280.0) - px(12.0) + px(0.5), "the button is not inset 12px from the right");
        assert!(button.size.width == px(32.0) && button.size.height == px(32.0), "{button:?} is not icon-sm");
        assert!(area.size.width > px(0.0));

        press("sidebar-crop", cx);
        assert_eq!(modal(cx), Some(Modal::Crop));
        let dialog = super::test_crop_dialog(cx).expect("the dialog is open");
        assert_eq!(cx.update(|_, cx| dialog.read(cx).path().to_path_buf()), Path::new(A));
    }
}
