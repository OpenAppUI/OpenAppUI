//! [`StyleError`] — minimal error type for the style system.
//!
//! Style resolution is mostly infallible; the type gives the theme parser a
//! stable error target. Hand-written `Display` + `Error`
//! impls per the lint baseline (no `thiserror` dep).
//!
//! [`ThemeError`] and [`AssetError`] sit alongside, gated on the
//! `hot-reload` feature. Both wrap the foreign-type [`notify::Error`]
//! locally — see the `WatcherInit` variants' rustdoc for the
//! foreign-type discipline rationale.

use std::fmt;

/// Errors produced by the style system.
///
/// `#[non_exhaustive]` — variants can be added
/// without breaking pattern matches that use `_`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StyleError {
    /// A theme TOML file referenced an undefined property name. Reserved
    /// for the hot-reload theme parser; the variant exists
    /// here so users importing the type have a stable target.
    UndefinedProperty(String),
}

impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndefinedProperty(name) => {
                write!(f, "undefined style property: {name}")
            }
        }
    }
}

impl std::error::Error for StyleError {}

// ─────────────────────────────────────────────────────────────────────────
// P3.10 hot-reload error types
// ─────────────────────────────────────────────────────────────────────────
//
// `ThemeError` covers the `theme_from_path` failure surface (file
// missing, I/O failure, TOML parse failure with line/col diagnostics,
// notify watcher initialization failure). `AssetError` covers the
// sibling `watched_font` / `watched_image` failure surfaces.
//
// Both are feature-gated because their `WatcherInit` variants carry a
// boundary-wrapped notify error string; without the hot-reload feature
// neither `notify` nor any of its types are in the dep graph.
//
// **Foreign-type discipline (AP#2 BINDING).** The `notify::Error`
// type is wrapped as a local `String` payload at the variant boundary
// (P3.10 §"Public API surface" recommendation (a): "wrap notify::Error
// in a local payload that captures the Display string at the boundary,
// keeps the dep-graph leakage out of consumer crates' error-handling
// paths"). Downstream code matching against `WatcherInit(_)` sees only
// `&str`, never `notify::Error` — so a future `notify 9` MAJOR bump
// would not break downstream `match` arms.

/// Errors from [`crate::hot_reload::theme_from_path`] and the hot-reload
/// TOML parser.
///
/// Exhaustive: a variant added later is a compile error in the caller's
/// match, never a silent `_` arm.
///
/// Every variant produces a human-readable `Display` impl. Hot-reload
/// callers typically log the error at app startup and either retry,
/// fall back to `Theme::light()` / `Theme::dark()`, or panic depending
/// on the application's preference.
///
/// Post-init parse failures (the watched file becomes invalid mid-edit)
/// do NOT propagate as `ThemeError`. Instead a
/// `openapp_trace::event!("hot_reload::parse_error", ...)` event fires
/// alongside a `log::error!` call and the prior valid `Theme` stays in
/// the signal: the best-effort-recovery contract of `theme_from_path`.
#[cfg(feature = "hot-reload")]
#[derive(Debug)]
pub enum ThemeError {
    /// The file at the given path did not exist at watcher-init time.
    /// Returned by `theme_from_path` before any watcher is spawned.
    NotFound(std::path::PathBuf),
    /// I/O error reading the initial file content (permission denied,
    /// not-a-regular-file, etc.). The inner [`std::io::Error`] is the
    /// underlying syscall result. `NotFound` is a sibling variant
    /// — this variant covers every other `io::ErrorKind`.
    Io(std::io::Error),
    /// The TOML parser surfaced a syntax or semantic error.
    ///
    /// Fields are `(line, col, msg)` — 1-indexed `line` and `col`, and
    /// a human-readable diagnostic. Sources of `Parse`:
    /// - Unknown table header (e.g. `[colours]` instead of `[colors]`)
    /// - Unknown field inside a known table (e.g. `[colors]\nbackround = ...`)
    /// - Type mismatch (e.g. `font_size_body = "fourteen"` — string
    ///   where a float was expected)
    /// - Unsupported TOML production (arrays of tables, multiline
    ///   strings, dotted keys, inline tables — see SD-6 list)
    /// - Malformed color hex (anything not matching `#RRGGBB` or
    ///   `#RRGGBBAA`)
    ///
    /// Unknown fields are HARD ERRORS per SD-6's BINDING unknown-field
    /// policy — a user typo (`backround` vs `background`) must fail
    /// loudly with line/col diagnostics, not silently apply nothing.
    Parse(usize, usize, String),
    /// The notify watcher failed to initialize. The inner `String`
    /// captures `notify::Error::to_string()` at the boundary so
    /// downstream code matching against this variant never sees a
    /// foreign type (foreign-type discipline — the `notify`
    /// crate's error type stays an implementation detail).
    WatcherInit(String),
}

#[cfg(feature = "hot-reload")]
impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => {
                write!(f, "theme file not found: {}", path.display())
            }
            Self::Io(e) => {
                write!(f, "I/O error reading theme file: {e}")
            }
            Self::Parse(line, col, msg) => {
                write!(f, "theme parse error at {line}:{col}: {msg}")
            }
            Self::WatcherInit(msg) => {
                write!(f, "filesystem watcher init failed: {msg}")
            }
        }
    }
}

#[cfg(feature = "hot-reload")]
impl std::error::Error for ThemeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// Errors from [`crate::hot_reload::watched_font`],
/// [`crate::hot_reload::watched_image`] and
/// [`crate::hot_reload::watched_file`].
///
/// Same shape as [`ThemeError`] but `Parse` carries a free-form message
/// instead of `(line, col, msg)` — font and image file formats are
/// binary, not line-oriented, so the line/col diagnostic doesn't apply.
/// `watched_font` / `watched_image` return `Parse` when the initial
/// bytes fail to decode via `openapp_paint::Font::from_bytes` /
/// `openapp_paint::Image::from_encoded_bytes` (which carry the decoded
/// handles wrapped by `FontHandle` / `ImageHandle`).
#[cfg(feature = "hot-reload")]
#[derive(Debug)]
pub enum AssetError {
    /// The asset file at the given path did not exist at watcher-init
    /// time.
    NotFound(std::path::PathBuf),
    /// I/O error reading the asset file.
    Io(std::io::Error),
    /// The font / image parser surfaced an error. Free-form message —
    /// each asset format has its own parser-error vocabulary.
    Parse(String),
    /// The notify watcher failed to initialize. Foreign-type boundary
    /// wrap — see [`ThemeError::WatcherInit`] for the rationale.
    WatcherInit(String),
}

#[cfg(feature = "hot-reload")]
impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => {
                write!(f, "asset file not found: {}", path.display())
            }
            Self::Io(e) => {
                write!(f, "I/O error reading asset file: {e}")
            }
            Self::Parse(msg) => {
                write!(f, "asset parse error: {msg}")
            }
            Self::WatcherInit(msg) => {
                write!(f, "filesystem watcher init failed: {msg}")
            }
        }
    }
}

#[cfg(feature = "hot-reload")]
impl std::error::Error for AssetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_of_undefined_property_includes_name() {
        let err = StyleError::UndefinedProperty("foreground-color".to_string());
        let s = format!("{err}");
        assert!(s.contains("undefined style property"), "got: {s}");
        assert!(s.contains("foreground-color"), "got: {s}");
    }

    #[test]
    fn implements_std_error() {
        // Compile-check: StyleError satisfies `std::error::Error`.
        fn assert_error<E: std::error::Error>() {}
        assert_error::<StyleError>();
    }

    // P3.10: error-type unit tests behind the `hot-reload` feature gate.
    // The tests verify Display strings include load-bearing context
    // (file path, line/col diagnostic, underlying error message) so a
    // diagnostic-quality regression is caught early. Skip-build on
    // default features per SD-7's gating.
    #[cfg(feature = "hot-reload")]
    mod hot_reload_errors {
        use super::*;
        use std::path::PathBuf;

        #[test]
        fn theme_not_found_display_includes_path() {
            let err = ThemeError::NotFound(PathBuf::from("/missing/theme.toml"));
            let s = format!("{err}");
            assert!(s.contains("theme file not found"), "got: {s}");
            assert!(s.contains("/missing/theme.toml"), "got: {s}");
        }

        #[test]
        fn theme_parse_display_includes_line_col_and_msg() {
            let err = ThemeError::Parse(10, 5, "unknown field [colors].backround".to_string());
            let s = format!("{err}");
            assert!(s.contains("10:5"), "got: {s}");
            assert!(s.contains("backround"), "got: {s}");
        }

        #[test]
        fn theme_watcher_init_display_includes_msg() {
            let err = ThemeError::WatcherInit("inotify init failed: ENFILE".to_string());
            let s = format!("{err}");
            assert!(s.contains("watcher init failed"), "got: {s}");
            assert!(s.contains("ENFILE"), "got: {s}");
        }

        #[test]
        fn theme_io_source_chains_to_inner_io_error() {
            let inner = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "EACCES");
            let err = ThemeError::Io(inner);
            // `source()` returns the underlying `io::Error` for `Io`,
            // None for other variants (so callers can chain with `?` /
            // `anyhow::Error::source()`).
            use std::error::Error;
            assert!(err.source().is_some(), "Io must expose source");
            assert!(ThemeError::NotFound(PathBuf::new()).source().is_none());
        }

        #[test]
        fn theme_implements_std_error() {
            fn assert_error<E: std::error::Error>() {}
            assert_error::<ThemeError>();
        }

        #[test]
        fn asset_implements_std_error() {
            fn assert_error<E: std::error::Error>() {}
            assert_error::<AssetError>();
        }

        #[test]
        fn asset_parse_display_includes_msg() {
            let err = AssetError::Parse("malformed glyph table at offset 0x1234".to_string());
            let s = format!("{err}");
            assert!(s.contains("asset parse error"), "got: {s}");
            assert!(s.contains("0x1234"), "got: {s}");
        }
    }
}
