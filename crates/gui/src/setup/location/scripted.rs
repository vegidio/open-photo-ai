//! A [`Locations`] a GPUI test scripts. Nothing here reads or writes the disk.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{App, Task};
use opai::{InitError, LibraryPath, LocationError};

use super::{Folder, Locations, Standing};

/// The default location it answers.
pub const DEFAULT: &str = "/home/someone/.config";

/// The default location as a [`Folder`].
pub fn default_folder() -> Folder {
    Folder { path: DEFAULT.into(), is_default: true }
}

/// The scripted locations. Clone it to keep a handle after installing it.
#[derive(Clone)]
pub struct Scripted(Rc<State>);

pub struct State {
    /// Where the location stands, or `None` for a failure to read it.
    pub standing: RefCell<Option<Standing>>,
    /// Whether the default location cannot be read.
    pub no_default: Cell<bool>,
    /// What the next check refuses its folder with. Every folder passes while it is empty.
    pub refusal: RefCell<Option<LocationError>>,
    /// What the next recording fails with.
    pub unrecorded: RefCell<Option<LocationError>>,
    /// Every folder recorded, in order.
    pub chosen: RefCell<Vec<Folder>>,
    /// Every folder whose free space was asked for and not yet answered, with where the answer goes.
    pub spaces: RefCell<Vec<(PathBuf, async_channel::Sender<Option<u64>>)>>,
    /// What the components come to.
    pub size: Cell<Option<u64>>,
    /// What following the search path answers.
    pub library_path: Cell<LibraryPath>,
    /// What the next following of the search path fails with, in place of `library_path`.
    pub unfollowed: RefCell<Option<InitError>>,
    /// How many times the application was restarted.
    pub restarts: Cell<usize>,
}

impl Scripted {
    /// Installs one whose location is available, so a test about something else never meets the location screen.
    pub fn install(cx: &mut App) -> Self {
        let scripted = Self(Rc::new(State {
            standing: RefCell::new(Some(Standing::Available)),
            no_default: Cell::new(false),
            refusal: RefCell::default(),
            unrecorded: RefCell::default(),
            chosen: RefCell::default(),
            spaces: RefCell::default(),
            size: Cell::new(None),
            library_path: Cell::new(LibraryPath::Ready),
            unfollowed: RefCell::default(),
            restarts: Cell::new(0),
        }));
        super::install(Rc::new(scripted.clone()), cx);
        scripted
    }

    /// Installs one unless the test already did.
    pub fn ensure(cx: &mut App) {
        if !cx.has_global::<super::Installed>() {
            Self::install(cx);
        }
    }

    pub fn state(&self) -> &State {
        &self.0
    }

    /// Answers every request for the free space of `path` with `bytes`.
    pub fn land_space(&self, path: &str, bytes: Option<u64>) {
        self.0.spaces.borrow_mut().retain(|(asked, answer)| {
            let ours = asked.as_os_str() == path;
            if ours {
                let _ = answer.try_send(bytes);
            }
            !ours
        });
    }
}

fn unreadable() -> LocationError {
    LocationError::Io { path: DEFAULT.into(), source: std::io::Error::other("unreadable") }
}

impl Locations for Scripted {
    fn standing(&self, _: &mut App) -> Task<Result<Standing, LocationError>> {
        Task::ready(self.0.standing.borrow().clone().ok_or_else(unreadable))
    }

    fn default_folder(&self, _: &mut App) -> Task<Result<Folder, LocationError>> {
        Task::ready(if self.0.no_default.get() { Err(unreadable()) } else { Ok(default_folder()) })
    }

    fn check(&self, path: PathBuf, _: &mut App) -> Task<Result<Folder, LocationError>> {
        let is_default = path.as_os_str() == DEFAULT;
        Task::ready(match self.0.refusal.borrow_mut().take() {
            Some(error) => Err(error),
            None => Ok(Folder { path, is_default }),
        })
    }

    fn choose(&self, folder: Folder, _: &mut App) -> Task<Result<(), LocationError>> {
        Task::ready(match self.0.unrecorded.borrow_mut().take() {
            Some(error) => Err(error),
            None => {
                self.0.chosen.borrow_mut().push(folder);
                Ok(())
            }
        })
    }

    fn free_space(&self, path: PathBuf, cx: &mut App) -> Task<Option<u64>> {
        let (sender, answer) = async_channel::bounded(1);
        self.0.spaces.borrow_mut().push((path, sender));
        cx.foreground_executor().spawn(async move { answer.recv().await.ok().flatten() })
    }

    fn download_size(&self, _: &mut App) -> Task<Option<u64>> {
        Task::ready(self.0.size.get())
    }

    fn follow_library_path(&self, _: &mut App) -> Task<Result<LibraryPath, InitError>> {
        Task::ready(match self.0.unfollowed.borrow_mut().take() {
            Some(error) => Err(error),
            None => Ok(self.0.library_path.get()),
        })
    }

    fn restart(&self, _: &mut App) {
        self.0.restarts.set(self.0.restarts.get() + 1);
    }
}
