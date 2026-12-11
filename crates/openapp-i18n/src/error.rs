//! The fallible-construction error surface for the translation seam.
//!
//! [`I18nError`] is the error the seam's fallible constructors return, one type
//! for every producer: `FluentTranslator::from_bundles` returns the `Parse` /
//! `BundleBuild` variants when it walks `i18n/<locale>/*.ftl`, and the
//! hot-reload pipeline reuses the same type.

use std::path::PathBuf;

use openapp_geo::Locale;

/// The error returned by the translation seam's fallible constructors.
///
/// The [`Result`] alias below is `Result<T, I18nError>`. The `Parse` and
/// `BundleBuild` variants come from `FluentTranslator::from_bundles`, which owns
/// `.ftl` loading.
#[derive(Debug)]
pub enum I18nError {
    /// A catalog root handed to the `.ftl` loaders does not exist on disk —
    /// usually a wrong path. (A root that exists but ships no folder for one of
    /// the requested locales is not an error.)
    MissingCatalogDir {
        /// The catalog root that was expected but absent.
        path: PathBuf,
    },
    /// A catalog discovery, read or `.ftl` parse failure, tagged with the
    /// affected directory or file so the failure is nameable in diagnostics.
    Parse {
        /// The catalog directory or `.ftl` file that could not be loaded.
        path: PathBuf,
        /// The underlying parse diagnostic.
        message: String,
    },
    /// `FluentBundle` construction failed for the named locale (e.g. duplicate
    /// message ids across the locale's files).
    BundleBuild {
        /// The locale whose bundle failed to build.
        locale: Locale,
        /// The underlying bundle-construction diagnostic.
        message: String,
    },
    /// The `.ftl` hot-reload file watcher (the shared hot-reload engine's)
    /// failed to initialize or to register a watch on a root — platform-specific
    /// (e.g. FSEvents permission issues on macOS, inotify exhaustion on Linux).
    /// Returned only on the `hot-reload` feature path.
    WatcherInit {
        /// The underlying watcher-init diagnostic.
        message: String,
    },
    /// The string is not a well-formed ISO-4217 currency code (exactly three
    /// ASCII letters, e.g. `USD` / `EUR` / `JPY`).
    ///
    /// Returned by [`crate::format::currency::CurrencyCode::new`] (and its
    /// [`std::str::FromStr`] impl), which is the ONLY way to build a
    /// `CurrencyCode`. Validating at construction is what lets
    /// `crate::format::currency::format` be total — an ill-formed code cannot
    /// reach the formatter, so there is no panicking or silently-wrong path
    /// downstream. (An unknown-but-well-formed code like `XYZ` is NOT an error:
    /// CLDR renders the code itself as its own symbol.)
    InvalidCurrencyCode {
        /// The string that was rejected.
        code: String,
    },
}

impl std::fmt::Display for I18nError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            I18nError::MissingCatalogDir { path } => {
                write!(
                    f,
                    "i18n catalog directory does not exist: {}",
                    path.display()
                )
            }
            I18nError::Parse { path, message } => {
                write!(f, "failed to parse {}: {message}", path.display())
            }
            I18nError::BundleBuild { locale, message } => {
                write!(
                    f,
                    "failed to build fluent bundle for {}: {message}",
                    locale.as_bcp47()
                )
            }
            I18nError::WatcherInit { message } => {
                write!(f, "i18n hot-reload watcher init failed: {message}")
            }
            I18nError::InvalidCurrencyCode { code } => {
                write!(
                    f,
                    "`{code}` is not a well-formed ISO-4217 currency code (expected exactly three \
                     ASCII letters, e.g. USD)"
                )
            }
        }
    }
}

impl std::error::Error for I18nError {}

/// `Result` specialized to [`I18nError`], returned by the seam's fallible
/// constructors.
pub type Result<T> = core::result::Result<T, I18nError>;
