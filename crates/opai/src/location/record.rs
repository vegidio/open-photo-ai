//! `storage-location.json`: the chosen location, and what is still to be deleted from earlier ones.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::LocationError;

/// The record's file, in the application's folder in the default location.
pub(super) const RECORD_FILE: &str = "storage-location.json";

/// What the record holds. Fields this build does not know are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Record {
    /// The chosen parent folder, or `None` for the default location.
    #[serde(default)]
    pub(super) location: Option<PathBuf>,
    /// The earlier locations that still hold files to delete.
    #[serde(default)]
    pub(super) pending: Vec<Pending>,
}

/// An earlier location that still holds files to delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Pending {
    /// Its parent folder.
    pub(super) parent: PathBuf,
    /// Whether the dependency root there is done with: deleted, or tried once by a later launch. Only read for the
    /// default location, whose root other applications install into.
    #[serde(default)]
    pub(super) shared_attempted: bool,
}

impl Record {
    /// The record in `home`, or `None` where there is none.
    ///
    /// # Errors
    ///
    /// What the operating system said, or [`InvalidData`](io::ErrorKind::InvalidData) where the file is not a record.
    pub(super) fn read(home: &Path) -> io::Result<Option<Self>> {
        match std::fs::read(home.join(RECORD_FILE)) {
            // Through an object, since an empty array would read as a record with every field missing.
            Ok(bytes) => serde_json::from_slice::<serde_json::Map<_, _>>(&bytes)
                .and_then(|fields| serde_json::from_value(fields.into()))
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes the record in `home` atomically: to a temporary file beside it, then renamed over it.
    ///
    /// # Errors
    ///
    /// [`LocationError::Io`], with the earlier record as it was.
    pub(super) fn write(&self, home: &Path) -> Result<(), LocationError> {
        let path = home.join(RECORD_FILE);
        self.persist(home, &path).map_err(LocationError::io(&path))
    }

    fn persist(&self, home: &Path, path: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        let mut temp = rust_sak::fs::mk_temp_file_in(home, ".storage-location-").map_err(io::Error::other)?;
        temp.write_all(&json)?;
        temp.sync_all()?;
        temp.into_inner().persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}
