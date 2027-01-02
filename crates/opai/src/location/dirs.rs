//! Which folder is where, for one storage location.

use std::io;
use std::path::{Path, PathBuf};

use super::Location;
use crate::config;
use crate::deps::folders;
use crate::error::InitError;

/// What does not depend on the chosen location: the default one, and the application's name.
#[derive(Debug, Clone)]
pub(crate) struct Base {
    /// The platform's configuration directory, which is the default location.
    parent: PathBuf,
    /// The application's name, which its folder is called in every location.
    name: String,
}

impl Base {
    /// The base of the application called `name`. Creates nothing.
    ///
    /// # Errors
    ///
    /// [`InitError::InvalidName`] if `name` cannot be a directory, and [`InitError::Fs`] if the platform has no
    /// configuration directory.
    pub(crate) fn of(name: &str) -> Result<Self, InitError> {
        config::validate_name(name)?;
        let home = rust_sak::fs::user_config_dir(name, "")?;
        Ok(Self::at(home.parent().unwrap_or(&home), name))
    }

    /// The base of the application called `name` whose default location is `parent`.
    pub(crate) fn at(parent: &Path, name: &str) -> Self {
        Self { parent: parent.to_path_buf(), name: name.to_string() }
    }

    /// The default location's parent folder.
    pub(super) fn parent(&self) -> &Path {
        &self.parent
    }

    /// The application's folder in the default location: see [`Dirs::home`].
    pub(crate) fn home(&self) -> PathBuf {
        self.parent.join(&self.name)
    }

    /// The default location.
    pub(crate) fn default_location(&self) -> Location {
        Location { parent: self.parent.clone(), is_default: true }
    }

    /// The location at `parent`, which is the default one however its path is spelled.
    pub(super) fn location(&self, parent: &Path) -> Location {
        if same_folder(parent, &self.parent) {
            return self.default_location();
        }
        Location { parent: parent.to_path_buf(), is_default: false }
    }

    /// `location` with every folder resolved.
    pub(crate) fn place(&self, location: Location) -> Place {
        let dirs = Dirs {
            home: self.home(),
            data: location.parent().join(&self.name),
            root: location.parent().join(folders::ROOT),
        };
        Place { base: self.clone(), location, dirs }
    }
}

/// The folders an application uses with one storage location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dirs {
    /// The application's folder in the default location: settings, logs, analytics, the claim and the record of the
    /// chosen location.
    pub(crate) home: PathBuf,
    /// The application's folder in the storage location: models, engines, the run cache and the models' last-use
    /// record. The same folder as `home` in the default location.
    pub(crate) data: PathBuf,
    /// The dependency root in the storage location, shared with every application installing from the same folders.
    pub(crate) root: PathBuf,
}

/// A storage location in use, with its folders and what it was resolved from.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub(crate) base: Base,
    pub(crate) location: Location,
    pub(crate) dirs: Dirs,
}

impl Place {
    /// The default location of an application whose folder is `app_dir`, for a suite with a directory of its own.
    #[cfg(test)]
    pub(crate) fn default_at(app_dir: &Path) -> Self {
        let name = app_dir.file_name().and_then(|name| name.to_str()).expect("the folder has a name");
        let base = Base::at(app_dir.parent().expect("the folder has a parent"), name);
        base.place(base.default_location())
    }

    /// Creates the location's two folders where they are missing.
    ///
    /// # Errors
    ///
    /// [`InitError::Io`] naming the folder that could not be created.
    pub(crate) fn create(&self) -> Result<(), InitError> {
        self.create_dir(&self.dirs.data)?;
        self.create_root()
    }

    /// Creates the location's dependency root where it is missing.
    ///
    /// # Errors
    ///
    /// As [`create`](Self::create).
    pub(crate) fn create_root(&self) -> Result<(), InitError> {
        self.create_dir(&self.dirs.root)
    }

    fn create_dir(&self, dir: &Path) -> Result<(), InitError> {
        let created = if self.location.is_default() {
            create_private(dir)
        } else {
            // Not with its parents: a drive that went away must not have its mount point created on another one.
            // And with the folder's ordinary permissions, since two users may share a location.
            std::fs::create_dir(dir).or_else(|error| if dir.is_dir() { Ok(()) } else { Err(error) })
        };
        created.map_err(InitError::io(dir))
    }
}

/// Creates `dir` and its missing parents, readable by this user alone, as `rust-sak` creates configuration folders.
fn create_private(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Whether `a` and `b` are one folder, through any symbolic link or other spelling.
///
/// Folders that cannot be resolved, such as ones on a missing drive, are compared as they are written.
pub(super) fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
