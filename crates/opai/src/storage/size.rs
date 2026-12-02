//! How many bytes a folder holds on disk.

use std::io;
use std::path::Path;

use rust_sak::fs::{FsError, ListOptions, list_path};

/// The sum of the lengths of every file under `dir`, at any depth. A folder that does not exist holds 0.
///
/// Every file counts, whatever it is: a partial download in `.staging/` is space the model takes until it is resumed or
/// removed, and `rust-sak`'s `.installed` record is part of the install. A symbolic link counts as its own length and
/// is never followed, so a link out of the folder cannot inflate it.
///
/// # Errors
///
/// Returns what the operating system said where the folder or a file in it could not be read.
pub(crate) fn bytes_under(dir: &Path) -> io::Result<u64> {
    match std::fs::symlink_metadata(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
        Ok(_) => {}
    }

    let files = list_path(dir, &ListOptions::new().recursive(true).files(true)).map_err(into_io)?;

    let mut total = 0_u64;
    for file in files {
        match std::fs::symlink_metadata(&file) {
            Ok(metadata) => total = total.saturating_add(metadata.len()),
            // Gone between the listing and the measurement, as a `.staging` partial is when its transfer finishes.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    Ok(total)
}

/// `rust-sak`'s listing error as the I/O error it nearly always is.
fn into_io(error: FsError) -> io::Error {
    match error {
        FsError::Io(error) => error,
        other => io::Error::other(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_folder_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(bytes_under(dir.path()).unwrap(), 0);
    }

    #[test]
    fn a_missing_folder_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();

        assert_eq!(bytes_under(&dir.path().join("absent")).unwrap(), 0);
    }

    #[test]
    fn files_at_every_depth_are_summed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.onnx"), vec![0_u8; 100]).unwrap();
        std::fs::create_dir_all(dir.path().join("x/y")).unwrap();
        std::fs::write(dir.path().join("x/b"), vec![0_u8; 20]).unwrap();
        std::fs::write(dir.path().join("x/y/c"), vec![0_u8; 3]).unwrap();

        assert_eq!(bytes_under(dir.path()).unwrap(), 123);
    }

    #[test]
    fn a_staging_partial_and_the_install_record_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".installed"), vec![0_u8; 7]).unwrap();
        std::fs::create_dir_all(dir.path().join(".staging")).unwrap();
        std::fs::write(dir.path().join(".staging/up_kyoto_4x_fp32.onnx.part"), vec![0_u8; 50]).unwrap();

        assert_eq!(bytes_under(dir.path()).unwrap(), 57);
    }
}
