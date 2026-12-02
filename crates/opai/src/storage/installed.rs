//! What of the catalogue is on disk: the artifact folders under `models/` and the compiled ones under `engines/`,
//! grouped into the catalogue models they belong to.

use std::io;
use std::path::{Path, PathBuf};

use crate::deps::model::paths::{ENGINES_DIR, MODELS_DIR};
use crate::error::StorageError;
use crate::models::{VariantEntry, catalogue};

use super::ModelRef;
use super::size::bytes_under;

/// One catalogue model with something on disk, and the folders that make it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Which model.
    pub(crate) model: ModelRef,
    /// The label the catalogue gives it.
    pub(crate) label: &'static str,
    /// Every artifact folder and compiled-engine folder of the model, `models/` first, each in name order.
    pub(crate) folders: Vec<PathBuf>,
    /// The total size of those folders when they were scanned.
    pub(crate) bytes: u64,
}

/// What every folder of `model` is named with: `up_kyoto_`.
///
/// Unambiguous because every family prefix is two letters and no codename contains `_`: `up_kyoto_` cannot also
/// start a folder of another model. A test below holds the catalogue to that.
pub(crate) fn folder_prefix(model: ModelRef) -> String {
    format!("{}_{}_", model.family.prefix(), model.codename)
}

/// The catalogue's entry for `model`, if it is in the catalogue.
pub(crate) fn resolve(model: ModelRef) -> Option<&'static VariantEntry> {
    catalogue()
        .iter()
        .filter(|family| family.family == model.family)
        .flat_map(|family| &family.variants)
        .find(|variant| variant.codename == model.codename)
}

/// Every catalogue model with at least one folder on disk under `config_dir`, in catalogue order: families in the
/// order the catalogue lists them, then their variants in theirs.
///
/// Reads and measures only. A folder no catalogue model claims, a name starting with `.` (`engines/.timing`,
/// `engines/.version`) and anything that is not a folder (`models/<artifact>.lock`) are skipped and left alone.
///
/// # Errors
///
/// Returns [`StorageError::Io`] naming the folder that could not be read or measured.
pub(crate) fn scan(config_dir: &Path) -> Result<Vec<Found>, StorageError> {
    let folders = [folders_in(&config_dir.join(MODELS_DIR))?, folders_in(&config_dir.join(ENGINES_DIR))?].concat();

    let mut found = Vec::new();
    for family in catalogue() {
        for variant in &family.variants {
            let model = ModelRef { family: variant.family, codename: variant.codename };
            if let Some(entry) = group(model, variant.label, &folders)? {
                found.push(entry);
            }
        }
    }

    Ok(found)
}

/// What of `model` is on disk under `config_dir`, or `None` where nothing is.
///
/// # Errors
///
/// As [`scan`].
pub(crate) fn scan_one(config_dir: &Path, model: ModelRef, label: &'static str) -> Result<Option<Found>, StorageError> {
    let folders = [folders_in(&config_dir.join(MODELS_DIR))?, folders_in(&config_dir.join(ENGINES_DIR))?].concat();

    group(model, label, &folders)
}

/// The folders of `model` among `folders`, measured, or `None` where it has none.
fn group(model: ModelRef, label: &'static str, folders: &[(String, PathBuf)]) -> Result<Option<Found>, StorageError> {
    let prefix = folder_prefix(model);
    let mine: Vec<PathBuf> = folders
        .iter()
        .filter(|(name, _)| name.starts_with(&prefix))
        .map(|(_, path)| path.clone())
        .collect();

    if mine.is_empty() {
        return Ok(None);
    }

    let mut bytes = 0_u64;
    for folder in &mine {
        let size = bytes_under(folder).map_err(|source| StorageError::Io { path: folder.clone(), source })?;
        bytes = bytes.saturating_add(size);
    }

    Ok(Some(Found { model, label, folders: mine, bytes }))
}

/// The folders directly in `dir` that could belong to a model, with their names, in name order. A `dir` that does not
/// exist has none.
fn folders_in(dir: &Path) -> Result<Vec<(String, PathBuf)>, StorageError> {
    let io = |source: io::Error| StorageError::Io { path: dir.to_path_buf(), source };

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
        assert_eq!(found[0].bytes, 1000 + 10 + 500 + 250 + 77);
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
        assert_eq!(found[0].bytes, 300);
    }

    #[test]
    fn a_model_with_only_a_compiled_engine_left_is_listed() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "engines/dn_stockholm_fp16/engine.bin", 42);

        let found = scan(root.path()).unwrap();

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].model, STOCKHOLM);
        assert_eq!(found[0].bytes, 42);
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

    #[test]
    fn a_model_outside_the_catalogue_does_not_resolve() {
        assert!(resolve(KYOTO).is_some());
        assert!(resolve(ModelRef { family: Family::Upscale, codename: "berlin" }).is_none());
        assert!(resolve(ModelRef { family: Family::Upscale, codename: "stockholm" }).is_none());
    }
}
