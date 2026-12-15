//! Shared disk discovery: only a missing optional locale folder under an
//! existing root is absence. A missing root is `MissingCatalogDir`; every other
//! directory/read/parse failure remains path-tagged and fallible.

use std::path::{Path, PathBuf};

use crate::I18nError;
use fluent::FluentResource;
use openapp_geo::Locale;

pub(crate) fn catalog_paths(root: &Path, locale: &Locale) -> Result<Vec<PathBuf>, I18nError> {
    // The root itself must exist: a root that does not is a wrong path (a
    // typo, a missing install step), never an empty catalog. Windows may
    // report PATH_NOT_FOUND for `file/locale` even though an existing ancestor
    // is a file, so a missing root is classified through its ancestors: an
    // ancestor that is a file makes it an invalid root, otherwise it is missing.
    match std::fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(not_a_directory(root)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut ancestor = root.parent();
            while let Some(path) = ancestor {
                match std::fs::metadata(path) {
                    Ok(metadata) if metadata.is_dir() => break,
                    Ok(_) => return Err(not_a_directory(path)),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        ancestor = path.parent()
                    }
                    Err(error) => return Err(discovery_error(path, error)),
                }
            }
            return Err(I18nError::MissingCatalogDir {
                path: root.to_path_buf(),
            });
        }
        Err(error) => return Err(discovery_error(root, error)),
    }
    // A root that exists but ships no folder for this locale is not an error:
    // a root need not ship every locale.
    let directory = root.join(locale.as_bcp47());
    discover_paths(
        &directory,
        std::fs::read_dir(&directory)
            .map(|entries| entries.map(|entry| entry.map(|entry| entry.path()))),
    )
}

fn discover_paths(
    directory: &Path,
    entries: std::io::Result<impl IntoIterator<Item = std::io::Result<PathBuf>>>,
) -> Result<Vec<PathBuf>, I18nError> {
    match entries {
        Ok(entries) => collect_paths(directory, entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(discovery_error(directory, e)),
    }
}

fn not_a_directory(path: &Path) -> I18nError {
    discovery_error(
        path,
        std::io::Error::new(
            std::io::ErrorKind::NotADirectory,
            "catalog root is not a directory",
        ),
    )
}

fn discovery_error(path: &Path, error: std::io::Error) -> I18nError {
    I18nError::Parse {
        path: path.to_path_buf(),
        message: format!("could not enumerate catalog directory: {error}"),
    }
}

fn collect_paths(
    directory: &Path,
    entries: impl IntoIterator<Item = std::io::Result<PathBuf>>,
) -> Result<Vec<PathBuf>, I18nError> {
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| discovery_error(directory, e))?;
        if path.extension().and_then(|e| e.to_str()) == Some("ftl") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

pub(crate) fn read_resource(path: &Path) -> Result<FluentResource, I18nError> {
    let source = std::fs::read_to_string(path).map_err(|e| I18nError::Parse {
        path: path.to_path_buf(),
        message: format!("could not read .ftl file: {e}"),
    })?;
    crate::fluent_select::resource(&source).map_err(|(_, errors)| I18nError::Parse {
        path: path.to_path_buf(),
        message: format!("fluent parse error(s): {errors:?}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_enumeration_failure_is_not_an_empty_or_partial_catalog() {
        let directory = Path::new("catalogs/en-US");
        let result = collect_paths(
            directory,
            [
                Ok(directory.join("first.ftl")),
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "entry denied",
                )),
            ],
        );
        match result {
            Err(I18nError::Parse { path, message }) => {
                assert_eq!(path, directory);
                assert!(message.contains("entry denied"));
            }
            _ => panic!("enumeration must fail rather than return partial translations"),
        }
    }

    #[test]
    fn absent_optional_locale_is_empty_but_an_invalid_parent_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        assert!(catalog_paths(root.path(), &Locale::EN_US)
            .unwrap()
            .is_empty());
        let file = root.path().join("file");
        std::fs::write(&file, "not a directory").unwrap();
        assert!(catalog_paths(&file, &Locale::EN_US).is_err());
        assert!(catalog_paths(&file.join("nested"), &Locale::EN_US).is_err());
    }

    #[test]
    fn only_not_found_is_optional_and_other_directory_errors_are_path_tagged() {
        use std::io::ErrorKind;
        let directory = Path::new("catalogs/en-US");
        for kind in [
            ErrorKind::PermissionDenied,
            ErrorKind::NotADirectory,
            ErrorKind::Other,
            ErrorKind::Interrupted,
        ] {
            let entries: std::io::Result<Vec<std::io::Result<PathBuf>>> =
                Err(std::io::Error::new(kind, "directory unavailable"));
            match discover_paths(directory, entries) {
                Err(I18nError::Parse { path, message }) => {
                    assert_eq!(path, directory);
                    assert!(message.contains("directory unavailable"));
                }
                _ => panic!("{kind:?} must not be treated as an absent locale"),
            }
        }
        let entries: std::io::Result<Vec<std::io::Result<PathBuf>>> =
            Err(std::io::Error::from(ErrorKind::NotFound));
        assert!(discover_paths(directory, entries).unwrap().is_empty());
    }
}
