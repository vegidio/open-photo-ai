//! The root view: the window's four regions.
//!
//! The navbar over `main`, a row of the canvas region and the sidebar. The canvas region positions both the canvas,
//! inset 48px from its bottom, and the drawer drawn over that inset, so the canvas keeps its size whatever the drawer
//! does. All four regions are present whatever is loaded: what they contain changes, where each one sits does not.
//!
//! The shell also answers the keyboard shortcuts ([`crate::shortcuts`]): its root holds a focus of its own under their
//! key context, given back whenever a dialog closes and whenever the canvas is pressed.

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
use crate::removal::OpenRemoval;
use crate::removal::dialog::RemovalDialog;
use crate::settings;
use crate::settings::dialog::{Closed, SettingsDialog};
use crate::setup::state::Status;
use crate::setup::{Setup, dialog};
use crate::shortcuts;
use crate::sidebar::{self, Sidebar};
use crate::tensorrt;
use crate::update::{UpdateButton, UpdateCheck};
use crate::window_controls::{self, WindowControls};

/// How long "Copied!" stays up: long enough to read, short enough not to sit over the row.
const COPIED_FOR: Duration = Duration::from_millis(1600);

/// The dialog drawn over the frame. At most one is up, and which one is derived, never held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modal {
    /// Screen 02a, 02b or 02c: where to keep the files, installing what the application needs, or a failed attempt.
    Setup,
    /// Screen 03: the once-only TensorRT question.
    TensorRt,
    /// Screen 17: the Settings dialog, while the user has it open.
    Settings,
    /// Screen 14b: the Select faces dialog, while the user has it open.
    Faces,
    /// Screen 19: the Crop/Rotate dialog, while the user has it open.
    Crop,
    /// Screen 20b: the Object Removal dialog, while the user has it open.
    Removal,
    /// Screens 17a and 17b: the export dialog, while the user has it open.
    Export,
    /// Screen 20: the About dialog, while the user has it open.
    About,
    /// The keyboard shortcuts, while the user has them open.
    Shortcuts,
}

impl Modal {
    /// Which dialog is up, from the setup's status, what the ready application offers and whether the TensorRT
    /// question was answered.
    ///
    /// The setup dialog while asking for a location, installing or failed. The TensorRT question only once ready, on a
    /// machine that offers TensorRT, until it is answered. So a failed setup never asks, a retry that succeeds asks as a
    /// first attempt would, and the two are never up together. The Settings dialog next, while it is open and neither of
    /// the others is up, then whichever dialog the user `opened`: Settings, Select faces, Crop/Rotate, export or About.
    /// Those never meet: each refuses to open over another dialog, so the shell holds at most one ([`Opened`]).
    fn of(
        status: Status,
        providers: Option<&SupportedProviders>,
        tensorrt_asked: bool,
        opened: Option<Self>,
    ) -> Option<Self> {
        if status.shows_dialog() {
            return Some(Self::Setup);
        }
        let offers_tensorrt = providers.is_some_and(|providers| providers.tensorrt);
        if status == Status::Ready && offers_tensorrt && !tensorrt_asked {
            return Some(Self::TensorRt);
        }
        opened
    }
}

/// The dialog the user opened, while it is open: at most one, since each refuses to open over another. Each holds its
/// own state and is dropped when it closes.
enum Opened {
    /// Settings, which holds its draft.
    Settings { dialog: Entity<SettingsDialog>, _held: Subscription },
    /// Select faces, which holds its working copy.
    Faces { dialog: Entity<SelectFaces>, _held: [Subscription; 2] },
    /// Crop/Rotate, which holds its cropper.
    Crop { dialog: Entity<CropDialog>, _held: [Subscription; 2] },
    /// Object Removal, which holds its canvas and its copy of the mask.
    Removal { dialog: Entity<RemovalDialog>, _held: [Subscription; 3] },
    /// Export, which holds its queue and its quality draft.
    Export { dialog: Entity<ExportDialog>, _held: [Subscription; 2] },
    /// About, which holds no state of its own.
    About,
    /// The keyboard shortcuts, which hold none either.
    Shortcuts,
}

impl Opened {
    /// The dialog it draws.
    fn modal(&self) -> Modal {
        match self {
            Self::Settings { .. } => Modal::Settings,
            Self::Faces { .. } => Modal::Faces,
            Self::Crop { .. } => Modal::Crop,
            Self::Removal { .. } => Modal::Removal,
            Self::Export { .. } => Modal::Export,
            Self::About => Modal::About,
            Self::Shortcuts => Modal::Shortcuts,
        }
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
    /// The shell's own focus, under [`shortcuts::CONTEXT`]: held while no control has the keyboard, which is when a
    /// shortcut with no modifier is the canvas's.
    focus: FocusHandle,
    /// The timer that takes the failure dialog's "Copied!" down, while it is up. View state, not setup state: dropping
    /// it cancels the timer, which is what Try again does.
    copied: Option<Task<()>>,
    /// The dialog the user opened, while it is open.
    opened: Option<Opened>,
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
    /// The add menu's Object Removal entry and the Object Removal row.
    _open_removal: Subscription,
    /// The sidebar's Export button.
    _open_export: Subscription,
    /// Passes the shell's notifications on to [`Self::modal_layer`].
    _modal_layer: Subscription,
    /// Notes the window's placement as it changes, for the settings to record on quit.
    _placement: Subscription,
    _update: Subscription,
    /// Redraws the window when the buttons it has to draw for itself change.
    _window_controls: [Subscription; 2],
    /// Gives the shell its focus back when whatever had it is no longer drawn, as a removed row or a closed image's
    /// thumbnail is, so the keys never go nowhere.
    _focus_lost: Subscription,
    /// Lets the original go when the window stops being active: Backslash let go in another application is never
    /// heard here.
    _activation: Subscription,
    /// Lets the original go when the shell's own focus goes, since Backslash only shows it while the shell has it.
    _blur: Subscription,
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
    /// The shell, which starts the application: `Opai::initialize` begins as soon as the window exists and there is a
    /// storage location to use, with no prompt.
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

        let open_removal =
            cx.subscribe_in(&crate::removal::requests(cx), window, |this, _, event: &OpenRemoval, window, cx| {
                this.open_removal(&event.0, window, cx);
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
        let update_button = cx.new(|_| UpdateButton);
        let open_settings =
            cx.subscribe_in(&navbar, window, |this, _, _: &OpenSettings, window, cx| this.open_settings(window, cx));
        let open_about = cx.subscribe_in(&navbar, window, |this, _, _: &OpenAbout, window, cx| {
            this.open_plain(Opened::About, window, cx)
        });

        // The keys are the canvas's from the start, before anything is pressed.
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| this.reclaim_focus(window, cx));
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.let_original_go(cx);
            }
        });
        let blur = cx.on_blur(&focus, window, |this, _, cx| this.let_original_go(cx));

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
            focus,
            copied: None,
            opened: None,
            announced_ready: false,
            _open_settings: open_settings,
            _open_about: open_about,
            _setup: subscription,
            _settings: settings,
            _run: run_events,
            _autopilot: autopilot_events,
            _open_faces: open_faces,
            _open_crop: open_crop,
            _open_removal: open_removal,
            _open_export: open_export,
            _modal_layer: follow_layer,
            _placement: crate::placement::track(window, cx),
            _window_controls: window_controls::follow(window),
            _focus_lost: focus_lost,
            _activation: activation,
            _blur: blur,
        }
    }

    /// The dialog that is up, if any.
    fn modal(&self, cx: &App) -> Option<Modal> {
        let setup = self.setup.read(cx);
        Modal::of(
            setup.status(),
            setup.providers(),
            settings::tensorrt_asked(cx),
            self.opened.as_ref().map(Opened::modal),
        )
    }

    /// Takes the user-opened dialog down when `dialog` says it closed with `E`.
    fn close_on<D: EventEmitter<E>, E: 'static>(
        dialog: &Entity<D>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(dialog, window, |this, _, _: &E, window, cx| {
            this.opened = None;
            this.follow_modal(window, cx);
        })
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
            Self::close_on::<_, crate::faces::dialog::Closed>(&dialog, window, cx),
            // A toggle, or the photograph landing, redraws the dialog, which is drawn here.
            cx.observe(&dialog, |_, _, cx| cx.notify()),
        ];
        self.opened = Some(Opened::Faces { dialog, _held: subscriptions });
        self.follow_modal(window, cx);
    }

    /// Opens the Crop/Rotate dialog over the image at `path`, on the framing recorded for it. Not over another dialog,
    /// and not for an image that is not open or whose dimensions could not be read: there is nothing to frame against.
    fn open_crop(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(record) = self.framable(path, cx) else { return };
        let framing = crate::images::framings::get(path, cx);
        let focus = self.dialog_focus.clone();
        let dialog = cx.new(|cx| CropDialog::new(&record, framing, focus, window, cx));
        let subscriptions = [
            Self::close_on::<_, crate::crop::dialog::Closed>(&dialog, window, cx),
            // The dialog goes without writing the framing.
            Self::close_when_image_closes(
                window,
                cx,
                |opened, cx| match opened {
                    Opened::Crop { dialog, .. } => Some(dialog.read(cx).path().to_path_buf()),
                    _ => None,
                },
                |_, _| {},
            ),
        ];
        self.opened = Some(Opened::Crop { dialog, _held: subscriptions });
        self.follow_modal(window, cx);
    }

    /// Opens the Object Removal dialog over the image at `path`, on the image's mask where it has one and as it is
    /// framed. Not over another dialog, and not for an image that is not open or whose dimensions could not be read:
    /// the mask is made at the photograph's size.
    fn open_removal(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(record) = self.framable(path, cx) else { return };
        let framing = crate::images::framings::get(path, cx);
        let dialog = cx.new(|cx| RemovalDialog::new(&record, framing, window, cx));
        let focus = dialog.read(cx).focus_handle().clone();
        let subscriptions = [
            Self::close_on::<_, crate::removal::dialog::Closed>(&dialog, window, cx),
            // A stroke, or the photograph landing, redraws the dialog, which is drawn here.
            cx.observe(&dialog, |_, _, cx| cx.notify()),
            // The dialog goes without writing the mask, which goes with the image; the tool settings are still
            // remembered.
            Self::close_when_image_closes(
                window,
                cx,
                |opened, cx| match opened {
                    Opened::Removal { dialog, .. } => Some(dialog.read(cx).path().to_path_buf()),
                    _ => None,
                },
                |opened, cx| {
                    if let Opened::Removal { dialog, .. } = opened {
                        let prefs = dialog.read(cx).current_prefs();
                        crate::removal::dialog::remember(prefs, cx);
                    }
                },
            ),
        ];
        self.opened = Some(Opened::Removal { dialog, _held: subscriptions });
        self.follow_modal(window, cx);
        // The dialog's body holds the keys, under its own context, rather than the shell's scope around it.
        focus.focus(window, cx);
    }

    /// The record of the image at `path`, for a dialog that frames it: `None` over another dialog, or for an image that
    /// is not open or whose dimensions could not be read.
    fn framable(&self, path: &std::path::Path, cx: &App) -> Option<crate::images::ImageRecord> {
        if self.modal(cx).is_some() {
            return None;
        }
        let record = crate::images::files::files(cx).read(cx).record(path).cloned();
        record.filter(|record| record.dimensions.is_some())
    }

    /// Closes the dialog `dialog_path` names the image of when that image closes behind it, from the menu bar a dialog
    /// does not block, rather than leaving it up over a photograph that no longer exists. `before_close` runs on the
    /// dialog first.
    fn close_when_image_closes(
        window: &mut Window,
        cx: &mut Context<Self>,
        dialog_path: fn(&Opened, &App) -> Option<std::path::PathBuf>,
        before_close: fn(&Opened, &mut App),
    ) -> Subscription {
        cx.observe_in(&crate::images::files::files(cx), window, move |this, files, window, cx| {
            let Some(path) = this.opened.as_ref().and_then(|opened| dialog_path(opened, cx)) else {
                return;
            };
            if files.read(cx).record(&path).is_some() {
                return;
            }
            if let Some(opened) = this.opened.take() {
                before_close(&opened, cx);
            }
            this.follow_modal(window, cx);
        })
    }

    /// Opens the export dialog over the photographs picked now. Not over another dialog, and not with nothing picked, for
    /// which the button is unavailable.
    fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() || crate::images::files::files(cx).read(cx).picked_count() == 0 {
            return;
        }
        let dialog = cx.new(|cx| ExportDialog::new(window, cx));
        let subscriptions = [
            Self::close_on::<_, crate::export::dialog::Closed>(&dialog, window, cx),
            // A row landing its thumbnail, or a choice changing, redraws the dialog, which is drawn here.
            cx.observe(&dialog, |_, _, cx| cx.notify()),
        ];
        self.opened = Some(Opened::Export { dialog, _held: subscriptions });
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
        let closed = Self::close_on::<_, Closed>(&dialog, window, cx);
        self.opened = Some(Opened::Settings { dialog, _held: closed });
        self.follow_modal(window, cx);
    }

    /// Opens a dialog that holds no state of its own, About or the keyboard shortcuts, with or without an image open. Not
    /// over another dialog.
    fn open_plain(&mut self, dialog: Opened, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() {
            return;
        }
        self.opened = Some(dialog);
        self.follow_modal(window, cx);
    }

    /// What closes the dialog [`Self::open_plain`] opened: its close control, Escape and a press on the backdrop. Nothing
    /// else changes.
    fn close_plain(cx: &mut Context<Self>) -> crate::ui::modal::OnDismiss {
        let shell = cx.entity().downgrade();
        Rc::new(move |window, cx| {
            let _ = shell.update(cx, |shell, cx| {
                if matches!(shell.opened, Some(Opened::About | Opened::Shortcuts)) {
                    shell.opened = None;
                }
                shell.follow_modal(window, cx);
            });
        })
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
            // Focus goes with the dialog when it closes: a handle that is no longer drawn
            // keeps every key, Tab included, from reaching the window. Also when a control inside it had focus, as
            // an answer pressed from the keyboard does. It comes back to the shell, whose shortcuts work again.
            self.focus.focus(window, cx);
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
    /// Whether a shortcut is the shell's to answer: no dialog is up, and, for a key with no modifier (`bare`), the
    /// shell's own focus has the keyboard rather than a control that may want the key.
    fn takes_key(&self, bare: bool, window: &Window, cx: &App) -> bool {
        self.modal(cx).is_none() && (!bare || self.focus.is_focused(window))
    }

    /// A listener that does `act` when the key is the shell's to answer ([`Self::takes_key`]), and otherwise lets the key
    /// go on to whatever has focus.
    fn answer<A: Action, F>(bare: bool, cx: &mut Context<Self>, act: F) -> impl Fn(&A, &mut Window, &mut App) + 'static
    where
        F: Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    {
        cx.listener(move |this, _: &A, window, cx| {
            if this.takes_key(bare, window, cx) {
                act(this, window, cx);
            } else {
                cx.propagate();
            }
        })
    }

    /// Gives the keys back once whatever had focus is no longer drawn: to the dialog that is up, or else to the shell,
    /// whose shortcuts then work again without a press on the canvas.
    fn reclaim_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal(cx).is_some() {
            self.dialog_focus.focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
    }

    /// After a press of the pointer, gives the shell its focus back from the control the press left it on, where that
    /// control reads none of the keys the shell answers: a button, a thumbnail, a switch, a checkbox. So a thumbnail
    /// clicked leaves Left and Right the canvas's. Not from a control with a key context of its own, such as an open
    /// menu or panel, a slider, the split's divider, or an enhancement's row (which Delete removes); and focus that came
    /// from the keyboard stays where it is. Deferred, so the press's own click acts first.
    fn reclaim_after_press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, window, cx| {
            if this.modal(cx).is_some() || this.focus.is_focused(window) || !this.focus.contains_focused(window, cx) {
                return;
            }
            // The innermost key context on the way to the focused control is the shell's own: the control declares
            // none, so it binds no key of its own.
            let plain = window.context_stack().last().is_some_and(|context| context.contains(shortcuts::CONTEXT));
            if plain {
                this.focus.focus(window, cx);
            }
        });
    }

    /// An empty element that hears every release of the pointer button in the window, for
    /// [`Self::reclaim_after_press`]. Heard at the window rather than on a region: a control may block the pointer from
    /// what is behind it, which a region's own listener would then never hear.
    fn press_listener(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let shell = shell.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        let _ = shell.update(cx, |shell, cx| shell.reclaim_after_press(window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Stops showing the original, whichever key was showing it.
    fn let_original_go(&mut self, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, cx| preview.hold_original(false, cx));
    }

    /// Moves a magnified photograph the way an arrow with the platform key points.
    fn pan(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, cx| preview.pan_step(point(x, y), cx));
    }

    /// Makes the image before or after the current one current: Left and Right.
    fn step_image(&mut self, forward: bool, cx: &mut Context<Self>) {
        crate::images::files::files(cx).update(cx, |files, cx| {
            if files.step_current(forward) {
                cx.notify();
            }
        });
    }

    /// Moves the canvas to the next comparison, as a press on it in the drawer's control would: stored, and sent as a
    /// change. Not with no image open, where the control is unavailable.
    fn cycle_preview_mode(&mut self, cx: &mut Context<Self>) {
        if !crate::images::files::files(cx).read(cx).has_images() {
            return;
        }
        let mode = settings::get(cx).preview_mode.next();
        crate::events::preview_mode_changed(mode);
        settings::update(cx, |settings| settings.preview_mode = mode);
    }

    /// Closes the current image, or every open image. Any menu or panel that is open is dismissed first, as the file
    /// menu's own Close is: it may act on the image that closes, and closing it first hands focus back before the
    /// trigger it returns to can go.
    fn close_images(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        crate::file_menu::dismiss_open_menu(window, cx);
        crate::enhancements::menu::dismiss(window, cx);
        crate::enhancements::row::dismiss_options(window, cx);
        crate::images::files::files(cx).update(cx, |files, cx| {
            match files.current().map(|record| record.path.clone()) {
                Some(_) if all => files.close_all(),
                Some(path) => files.close(&path),
                None => return,
            }
            cx.notify();
        });
    }

    /// The shell's root with the shortcuts' context, its focus, and what each shortcut does.
    fn with_shortcuts(&self, root: Div, cx: &mut Context<Self>) -> Div {
        use shortcuts::*;

        root.track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(Self::answer::<ZoomIn, _>(false, cx, |this, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_step(1.0, cx));
            }))
            .on_action(Self::answer::<ZoomOut, _>(false, cx, |this, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_step(-1.0, cx));
            }))
            .on_action(Self::answer::<ZoomToFit, _>(false, cx, |this, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_fit(cx));
            }))
            .on_action(Self::answer::<ZoomToActual, _>(false, cx, |this, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_actual(cx));
            }))
            .on_action(Self::answer::<ToggleZoom, _>(true, cx, |this, _, cx| {
                this.preview.update(cx, |preview, cx| preview.toggle_zoom(cx));
            }))
            .on_action(Self::answer::<CyclePreviewMode, _>(true, cx, |this, _, cx| this.cycle_preview_mode(cx)))
            .on_action(Self::answer::<OpenEnhancementMenu, _>(true, cx, |_, window, cx| {
                crate::enhancements::menu::open(window, cx);
            }))
            .on_action(Self::answer::<PanLeft, _>(false, cx, |this, _, cx| this.pan(-1.0, 0.0, cx)))
            .on_action(Self::answer::<PanRight, _>(false, cx, |this, _, cx| this.pan(1.0, 0.0, cx)))
            .on_action(Self::answer::<PanUp, _>(false, cx, |this, _, cx| this.pan(0.0, -1.0, cx)))
            .on_action(Self::answer::<PanDown, _>(false, cx, |this, _, cx| this.pan(0.0, 1.0, cx)))
            .on_action(cx.listener(|this, _: &ToggleDrawer, window, cx| {
                // As the drawer's fold control, which is unavailable with no image open.
                if this.takes_key(false, window, cx) && crate::images::files::files(cx).read(cx).has_images() {
                    crate::drawer::state::drawer_state(cx).update(cx, |drawer, cx| drawer.toggle(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &RevealImage, window, cx| {
                if this.takes_key(false, window, cx)
                    && let Some(path) = crate::images::files::current_path(cx)
                {
                    crate::images::reveal::reveal(&path, window, cx);
                }
            }))
            .on_action(Self::answer::<ToggleAutopilot, _>(true, cx, |_, _, cx| {
                // As the sidebar's switch: written through the settings.
                let on = !settings::get(cx).autopilot;
                settings::update(cx, |settings| settings.autopilot = on);
            }))
            .on_action(Self::answer::<OpenCrop, _>(true, cx, |_, _, cx| {
                if let Some(path) = crate::images::files::current_path(cx) {
                    crate::crop::open(&path, cx);
                }
            }))
            .on_action(Self::answer::<PreviousImage, _>(true, cx, |this, _, cx| this.step_image(false, cx)))
            .on_action(Self::answer::<NextImage, _>(true, cx, |this, _, cx| this.step_image(true, cx)))
            .on_action(cx.listener(|this, _: &AddImages, window, cx| {
                if this.takes_key(false, window, cx) {
                    crate::images::opening::browse(crate::events::Source::Browse, cx);
                }
            }))
            // Each of these refuses to open over another dialog on its own.
            .on_action(cx.listener(|this, _: &Export, window, cx| this.open_export(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
            .on_action(
                cx.listener(|this, _: &ShowShortcuts, window, cx| this.open_plain(Opened::Shortcuts, window, cx)),
            )
            .on_action(Self::answer::<CloseImage, _>(false, cx, |this, window, cx| {
                this.close_images(false, window, cx)
            }))
            .on_action(Self::answer::<CloseAllImages, _>(false, cx, |this, window, cx| {
                this.close_images(true, window, cx)
            }))
            // Backslash shows the original for as long as it is held, so it is read from the key events rather than
            // bound. Its release is heard wherever focus went meanwhile inside the window, and the original also goes
            // when the shell's focus or the window's activation does, so it is never left up.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !this.takes_key(true, window, cx) {
                    return;
                }
                if is_show_original(&event.keystroke) {
                    // The key as pressed, which may be 7 with Option and Shift rather than Backslash itself: its
                    // release is what lets the original go.
                    this.preview.update(cx, |preview, cx| preview.hold_original(true, cx));
                    cx.stop_propagation();
                } else if !event.is_held
                    && let Some(place) = options_place(&event.keystroke)
                {
                    // The digits open an enhancement's options, read here as Backslash is: one key per row. Not on a
                    // repeat: a 7 that typed Backslash repeats as a bare 7 once its modifiers are let go.
                    crate::enhancements::row::open_options(place, window, cx);
                    cx.stop_propagation();
                }
            }))
            // Any key's release lets the original go: on a layout with no Backslash key of its own the press and the
            // release can name different keys (`/` with Option, then `7` once Option and Shift are up, on a German Mac),
            // so the release is not matched to the press.
            .on_key_up(cx.listener(|this, _: &KeyUpEvent, _, cx| this.let_original_go(cx)))
    }

    /// The dialog that is up, over its backdrop, for [`ModalLayer`] to draw.
    fn modal_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.modal(cx).map(|modal| match modal {
            Modal::Setup => {
                let actions = self.failure_actions(cx);
                let setup = self.setup.clone();
                let handle = setup.downgrade();
                cx.update_entity(&setup, |setup, cx| dialog::overlay(setup, &handle, &self.dialog_focus, actions, cx))
            }
            Modal::TensorRt => tensorrt::overlay(&self.dialog_focus, cx),
            // The rest are the dialog the user opened, which is what `modal` derived them from.
            Modal::Settings
            | Modal::Faces
            | Modal::Crop
            | Modal::Removal
            | Modal::Export
            | Modal::About
            | Modal::Shortcuts => match &self.opened {
                Some(Opened::Settings { dialog, .. }) => settings::dialog::overlay(dialog, &self.dialog_focus, cx),
                Some(Opened::Faces { dialog, .. }) => {
                    crate::faces::dialog::overlay(dialog, &self.dialog_focus, window, cx)
                }
                Some(Opened::Crop { dialog, .. }) => {
                    crate::crop::dialog::overlay(dialog, &self.dialog_focus, window, cx)
                }
                Some(Opened::Export { dialog, .. }) => {
                    crate::export::dialog::overlay(dialog, &self.dialog_focus, window, cx)
                }
                Some(Opened::Removal { dialog, .. }) => {
                    crate::removal::dialog::overlay(dialog, &self.dialog_focus, window, cx)
                }
                Some(Opened::About) => crate::about::overlay(&self.dialog_focus, Self::close_plain(cx), cx),
                Some(Opened::Shortcuts) => shortcuts::overlay(&self.dialog_focus, Self::close_plain(cx), cx),
                None => div().into_any_element(),
            },
        })
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = WindowControls::current(window, cx);
        let up = self.modal(cx);
        // Over the dialogs nothing but an answer closes, so the window can still be minimized and closed.
        let raised = matches!(up, Some(Modal::Setup | Modal::TensorRt));
        let window_controls = window_controls::overlay(&controls, raised, cx);
        // Last, so it is drawn over everything, the navbar included.
        let modal = up.map(|_| self.modal_layer.clone().cached(StyleRefinement::default().absolute().inset_0()));
        let root = self.with_shortcuts(div(), cx);
        let theme = cx.theme();

        root.size_full()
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
                            // A press anywhere on the canvas or the drawer gives the shell its focus back, so the keys
                            // are the canvas's again. On the way down, so a control pressed takes the focus after it.
                            .capture_any_mouse_down(cx.listener(|this, _, window, cx| this.focus.focus(window, cx)))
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
            // Over the navbar's right end, where the navbar keeps the slot it would sit in: 12px from the edge, or from
            // the window controls drawn there, and centred in the strip. Occluding, so a press on it is never also a
            // press on the navbar behind it.
            .when(*self.update.read(cx) == UpdateCheck::Outdated, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .right(controls.right_width() + px(12.0))
                        .h(navbar::HEIGHT)
                        .flex()
                        .items_center()
                        .child(div().occlude().child(self.update_button.clone())),
                )
            })
            .child(self.press_listener(cx))
            .children(window_controls)
            .children(modal)
    }
}

/// A window drawing the shell inside Kit's `Root` (which notices are drawn by), at the window's default size, and the
/// shell. The globals the shell reads must be installed first.
#[cfg(test)]
fn test_root_shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    use std::cell::RefCell;

    cx.update(crate::setup::location::scripted::Scripted::ensure);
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
        crate::shortcuts::init(cx);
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

/// The window of a user whose storage location stands as `standing`, with the setup's own screen for it up: the scripted
/// location and picker it asks, and its setup.
#[cfg(test)]
pub(crate) fn test_location_window(
    standing: crate::setup::location::Standing,
    cx: &mut TestAppContext,
) -> (
    crate::setup::location::scripted::Scripted,
    crate::images::backend::scripted::Scripted,
    Entity<Setup>,
    &mut VisualTestContext,
) {
    let (locations, picker) = cx.update(|cx| {
        crate::ui::test_init(cx);
        settings::init_in(cx, None);
        let locations = crate::setup::location::scripted::Scripted::install(cx);
        *locations.state().standing.borrow_mut() = Some(standing);
        (locations, crate::images::test_init(cx))
    });
    let (shell, cx) = test_root_shell(cx);
    cx.run_until_parked();
    let setup = cx.update(|_, cx| shell.read(cx).setup.clone());
    (locations, picker, setup, cx)
}

/// The shell of the window [`test_frame`] opened.
#[cfg(test)]
fn test_shell(cx: &mut VisualTestContext) -> Entity<Shell> {
    cx.update(|window, cx| {
        let root = gpui_kit::base::Root::read(window, cx).view().clone();
        root.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"))
    })
}

/// The dialog that is up in the window [`test_frame`] opened, if any.
#[cfg(test)]
fn test_modal(cx: &mut VisualTestContext) -> Option<Modal> {
    let shell = test_shell(cx);
    cx.update(|_, cx| shell.read(cx).modal(cx))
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

#[cfg(test)]
impl Shell {
    /// The Settings dialog, while it is open.
    fn settings_dialog(&self) -> Option<&Entity<SettingsDialog>> {
        match &self.opened {
            Some(Opened::Settings { dialog, .. }) => Some(dialog),
            _ => None,
        }
    }
}

/// The export dialog open in the window [`test_frame`] opened, if any.
#[cfg(test)]
pub(crate) fn test_export_dialog(cx: &mut VisualTestContext) -> Option<Entity<ExportDialog>> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        match &shell.read(cx).opened {
            Some(Opened::Export { dialog, .. }) => Some(dialog.clone()),
            _ => None,
        }
    })
}

/// The Crop/Rotate dialog open in the window [`test_frame`] opened, if any.
#[cfg(test)]
pub(crate) fn test_crop_dialog(cx: &mut VisualTestContext) -> Option<Entity<CropDialog>> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        match &shell.read(cx).opened {
            Some(Opened::Crop { dialog, .. }) => Some(dialog.clone()),
            _ => None,
        }
    })
}

/// The Object Removal dialog open in the window [`test_frame`] opened, if any.
#[cfg(test)]
pub(crate) fn test_removal_dialog(cx: &mut VisualTestContext) -> Option<Entity<RemovalDialog>> {
    cx.update(|window, cx| {
        let shell = gpui_kit::base::Root::read(window, cx).view().clone();
        let shell = shell.downcast::<Shell>().unwrap_or_else(|_| panic!("the root draws the shell"));
        match &shell.read(cx).opened {
            Some(Opened::Removal { dialog, .. }) => Some(dialog.clone()),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod autopilot_tests;

#[cfg(test)]
mod crop_tests;

#[cfg(test)]
mod shortcuts_tests;
