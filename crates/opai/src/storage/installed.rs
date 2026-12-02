//! What of the catalogue is on disk: the artifact folders under `models/` and the compiled ones under `engines/`,
//! grouped into the catalogue models they belong to.

use std::io;
use std::path::{Path, PathBuf};

use crate::deps::model::paths::{ENGINES_DIR, MODELS_DIR};
use crate::error::StorageError;
use crate::models::catalogue;

use super::size::bytes_under;
use super::{ModelRef, io_at};

/// One catalogue model with something on disk, and the folders that make it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Which model.
    pub(crate) model: ModelRef,
    /// The label the catalogue gives it.
    pub(crate) label: &'static str,
    /// Every artifact folder and compiled-engine folder of the model, `models/` first, each in name order.
    pub(crate) folders: Vec<PathBuf>,
}

/// What every folder of `model` is named with: `up_kyoto_`.
///
/// Unambiguous because every family prefix is two letters and no codename contains `_`: `up_kyoto_` cannot also
/// start a folder of another model. A test below holds the catalogue to that.
pub(crate) fn folder_prefix(model: ModelRef) -> String {
    format!("{}_{}_", model.family.prefix(), model.codename)
}

/// Every catalogue model with at least one folder on disk under `config_dir`, in catalogue order: families in the
/// order the catalogue lists them, then their variants in theirs.
///
/// Reads only, and measures nothing: [`measure`] does. A folder no catalogue model claims, a name starting with `.`
/// (`engines/.timing`, `engines/.version`) and anything that is not a folder (`models/<artifact>.lock`) are skipped and
/// left alone.
///
/// # Errors
///
/// Returns [`StorageError::Io`] naming the folder that could not be read.
pub(crate) fn scan(config_dir: &Path) -> Result<Vec<Found>, StorageError> {
    let folders = all_folders(config_dir)?;

    Ok(catalogue()
        .iter()
        .flat_map(|family| &family.variants)
        .filter_map(|variant| {
            group(ModelRef { family: variant.family, codename: variant.codename }, variant.label, &folders)
        })
        .collect())
}

/// What of `model` is on disk under `config_dir`, or `None` where nothing is.
///
/// # Errors
///
/// As [`scan`].
pub(crate) fn scan_one(config_dir: &Path, model: ModelRef, label: &'static str) -> Result<Option<Found>, StorageError> {
    Ok(group(model, label, &all_folders(config_dir)?))
}

/// The total size of `folders`.
///
/// # Errors
///
/// Returns [`StorageError::Io`] naming the folder that could not be measured.
pub(crate) fn measure(folders: &[PathBuf]) -> Result<u64, StorageError> {
    let mut bytes = 0_u64;
    for folder in folders {
        bytes = bytes.saturating_add(bytes_under(folder).map_err(|source| io_at(folder, source))?);
    }

    Ok(bytes)
}

/// Every folder under `config_dir`'s `models/` and then its `engines/`, as [`folders_in`] lists them.
fn all_folders(config_dir: &Path) -> Result<Vec<(String, PathBuf)>, StorageError> {
    Ok([folders_in(&config_dir.join(MODELS_DIR))?, folders_in(&config_dir.join(ENGINES_DIR))?].concat())
}

/// The folders of `model` among `folders`, or `None` where it has none.
fn group(model: ModelRef, label: &'static str, folders: &[(String, PathBuf)]) -> Option<Found> {
    let prefix = folder_prefix(model);
    let mine: Vec<PathBuf> = folders
        .iter()
        .filter(|(name, _)| name.starts_with(&prefix))
        .map(|(_, path)| path.clone())
        .collect();

    (!mine.is_empty()).then_some(Found { model, label, folders: mine })
}

/// The folders directly in `dir` that could belong to a model, with their names, in name order. A `dir` that does not
/// exist has none.
fn folders_in(dir: &Path) -> Result<Vec<(String, PathBuf)>, StorageError> {
    let io = |source: io::Error| io_at(dir, source);

    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(error)),
    };

    let mut folders = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io)?;
        // A name that is not UTF-8 cannot be an artifact's, which is composed from ASCII.
        let Ok(name) = entry.file_name().into_string() else { continue };
        // The entry's own type, which does not follow a link: a link is not a folder this application made.
        if name.starts_with('.') || !entry.file_type().map_err(io)?.is_dir() {
            continue;
        }
        folders.push((name, entry.path()));
    }
    folders.sort();

    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Family;

    const KYOTO: ModelRef = ModelRef { family: Family::Upscale, codename: "kyoto" };
    const OSAKA: ModelRef = ModelRef { family: Family::Upscale, codename: "osaka" };
    const STOCKHOLM: ModelRef = ModelRef { family: Family::Denoise, codename: "stockholm" };

    /// Writes `bytes` bytes to `config_dir/relative`, creating its folders.
    fn put(config_dir: &Path, relative: &str, bytes: usize) {
        let path = config_dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0_u8; bytes]).unwrap();
    }

    #[test]
    fn no_codename_can_make_one_models_prefix_start_another_models_folder() {
        // The rule `folder_prefix` rests on: a codename with `_` in it, or a prefix of another codename in the same
        // family, would make one model's folders look like another's.
        let models: Vec<ModelRef> = catalogue()
            .iter()
            .flat_map(|family| &family.variants)
            .map(|variant| ModelRef { family: variant.family, codename: variant.codename })
            .collect();

        for model in &models {
            assert!(!model.codename.contains('_'), "{} has an underscore", model.codename);
            for other in &models {
                if model != other {
                    let theirs = format!("{}{}", folder_prefix(*other), "4x_fp32");
                    assert!(!theirs.starts_with(&folder_prefix(*model)), "{model:?} would claim {other:?}'s folders");
                }
            }
        }
    }

    #[test]
    fn one_model_at_three_artifacts_and_an_engine_is_one_entry_with_their_sum() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "models/up_kyoto_4x_fp32/up_kyoto_4x_fp32.onnx", 1000);
        put(root.path(), "models/up_kyoto_4x_fp32/.installed", 10);
        put(root.path(), "models/up_kyoto_2x_fp32/up_kyoto_2x_fp32.onnx", 500);
        put(root.path(), "models/up_kyoto_4x_fp16/up_kyoto_4x_fp16.onnx", 250);
        put(root.path(), "engines/up_kyoto_4x_fp32/model.mlmodelc/weights/weight.bin", 77);

        let found = scan(root.path()).unwrap();

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].model, KYOTO);
        assert_eq!(found[0].label, "Kyoto");
        assert_eq!(measure(&found[0].folders).unwrap(), 1000 + 10 + 500 + 250 + 77);
        assert_eq!(found[0].folders.len(), 4);
    }

    #[test]
    fn a_multi_graph_model_is_one_entry() {
        let root = tempfile::tempdir().unwrap();
        for graph in ["up_osaka_fp16", "up_osaka_vae_encoder_fp16", "up_osaka_vae_decoder_fp16"] {
            put(root.path(), &format!("models/{graph}/{graph}.onnx"), 100);
        }

        let found = scan(root.path()).unwrap();

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].model, OSAKA);
        assert_eq!(measure(&found[0].folders).unwrap(), 300);
    }

    #[test]
    fn a_model_with_only_a_compiled_engine_left_is_listed() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "engines/dn_stockholm_fp16/engine.bin", 42);

        let found = scan(root.path()).unwrap();

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].model, STOCKHOLM);
        assert_eq!(measure(&found[0].folders).unwrap(), 42);
    }

    #[test]
    fn unknown_folders_locks_and_the_shared_engine_files_are_ignored_and_left_in_place() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "models/up_berlin_4x_fp32/up_berlin_4x_fp32.onnx", 9);
        put(root.path(), "models/up_kyoto_4x_fp32.lock", 0);
        put(root.path(), "engines/.timing/trt.cache", 9);
        put(root.path(), "engines/.version", 9);

        assert_eq!(scan(root.path()).unwrap(), Vec::new());

        for left in [
            "models/up_berlin_4x_fp32",
            "models/up_kyoto_4x_fp32.lock",
            "engines/.timing",
            "engines/.version",
        ] {
            assert!(root.path().join(left).exists(), "{left} was touched");
        }
    }

    #[test]
    fn an_empty_configuration_directory_lists_nothing() {
        let root = tempfile::tempdir().unwrap();

        assert_eq!(scan(root.path()).unwrap(), Vec::new());

        std::fs::create_dir_all(root.path().join(MODELS_DIR)).unwrap();
        std::fs::create_dir_all(root.path().join(ENGINES_DIR)).unwrap();
        assert_eq!(scan(root.path()).unwrap(), Vec::new());
    }

    #[test]
    fn models_are_listed_in_catalogue_order() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "models/up_kyoto_4x_fp32/a", 1);
        put(root.path(), "models/dn_stockholm_fp32/a", 1);
        put(root.path(), "models/dt_newyork_fp32/a", 1);
        put(root.path(), "models/dn_gothenburg_fp32/a", 1);

        let order: Vec<&str> = scan(root.path()).unwrap().iter().map(|found| found.model.codename).collect();

        let catalogue_order: Vec<&str> = catalogue()
            .iter()
            .flat_map(|family| &family.variants)
            .map(|variant| variant.codename)
            .filter(|codename| order.contains(codename))
            .collect();
        assert_eq!(order, catalogue_order);
        assert_eq!(order.len(), 4);
    }
}
