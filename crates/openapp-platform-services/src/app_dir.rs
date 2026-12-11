//! First-party, zero-new-dependency app-directory helpers.
//!
//! [`app_data_dir`] / [`app_config_dir`] / [`app_cache_dir`] return the OS-correct
//! per-app directory for an `app_id` **and create it** (`create_dir_all`), so a
//! caller persisting preferences ([`crate::Preferences`]) can write into the returned path immediately.
//!
//! # Generalizes the lockfile hand-roll (no `dirs` crate)
//!
//! These functions generalize the hand-rolled lockfile path code of the
//! macOS single-instance service (`MacosSingleInstanceService::lockfile_path`):
//! read the environment, build the per-OS path, then `std::fs::create_dir_all`.
//! **No `dirs` crate** — the same `std::env`/`std::fs` primitives.
//!
//! # Error contract (no silent fallback)
//!
//! Unlike `lockfile_path` (which returns `Option` and `log::warn!`s), the helper
//! surfaces every failure to the caller as
//! [`PlatformError::FileSystem`] with
//! an operation tag (`"app_data_dir"` / `"app_config_dir"` / `"app_cache_dir"`): a
//! missing/empty `HOME` or a `create_dir_all` failure is an `Err`, **never** a
//! silent fallback to a temp dir or CWD (a caller persisting preferences MUST know
//! the directory is unavailable rather than silently get a wrong path — the house
//! no-silent-failure rule). Reuses the existing `#[non_exhaustive]`
//! `PlatformError::FileSystem` variant with new operation tags — NO new error
//! variant.
//!
//! # Per-OS mapping
//!
//! | Helper | macOS path | Windows path | Linux path (default) |
//! |---|---|---|---|
//! | [`app_data_dir`]   | `~/Library/Application Support/<app_id>` | `%APPDATA%\<app_id>` | `$XDG_DATA_HOME/<app_id>` (`~/.local/share/<app_id>`) |
//! | [`app_config_dir`] | `~/Library/Application Support/<app_id>` | `%APPDATA%\<app_id>` | `$XDG_CONFIG_HOME/<app_id>` (`~/.config/<app_id>`) |
//! | [`app_cache_dir`]  | `~/Library/Caches/<app_id>` | `%LOCALAPPDATA%\<app_id>\Cache` | `$XDG_CACHE_HOME/<app_id>` (`~/.cache/<app_id>`) |
//!
//! The composition is a pure function — [`compose_app_dir`] takes the OS
//! flavour and an environment reader — so every arm is witnessed on every host
//! (`tests/misc_3/behav_p61_app_dir_and_fs_roundtrip.rs`); the three public
//! helpers bind the host flavour + `std::env` and create the directory. Linux
//! uses absolute `XDG_DATA_HOME` / `XDG_CONFIG_HOME` / `XDG_CACHE_HOME`, falling
//! back to `$HOME/.local/share` / `$HOME/.config` / `$HOME/.cache` when the
//! corresponding XDG value is absent, empty or relative. The single-instance
//! lock deliberately does NOT live under [`app_data_dir`] (roaming); it uses
//! `%LOCALAPPDATA%` directly.
//!
//! Pure OS-side IO in `openapp-platform-services`, with no upward dependency.

use openapp_platform::PlatformError;
use std::ffi::OsString;
use std::path::PathBuf;

/// Which per-app directory to compose (the three public helpers, as a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppDirKind {
    /// Persistent per-user app data ([`app_data_dir`]).
    Data,
    /// Per-user configuration ([`app_config_dir`]).
    Config,
    /// Purgeable per-user cache ([`app_cache_dir`]).
    Cache,
}

impl AppDirKind {
    /// The `operation` tag every error for this kind carries (the public
    /// helper's name, so a caller can route on it).
    pub fn operation(self) -> &'static str {
        match self {
            AppDirKind::Data => "app_data_dir",
            AppDirKind::Config => "app_config_dir",
            AppDirKind::Cache => "app_cache_dir",
        }
    }
}

/// The OS convention to compose with. The public helpers bind the host's
/// flavour; the composer takes it as a value so the Windows arm is witnessed
/// on macOS and vice versa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OsFlavor {
    /// `$HOME/Library/{Application Support,Caches}/<app_id>`.
    Macos,
    /// `%APPDATA%\<app_id>` (data, config) / `%LOCALAPPDATA%\<app_id>\Cache`.
    Windows,
    /// `$XDG_{DATA,CONFIG,CACHE}_HOME/<app_id>`, with XDG defaults under `$HOME`.
    Linux,
}

/// Compose the per-app directory for `kind` under `os`, reading the
/// environment through `env` (`std::env::var_os` in production, a map in
/// tests). Pure: creates nothing.
///
/// # Errors
///
/// `Err(PlatformError::FileSystem { operation: kind.operation(), .. })` when
/// the root variable (`HOME`, `APPDATA`, `LOCALAPPDATA`) is unset or empty, or
/// when `app_id` is not a single path component (empty, `.`/`..`, or containing
/// a path separator or NUL) — an `app_id` must never escape its root. On Linux,
/// absent, empty or relative XDG roots fall back to `HOME`, which must be absolute.
pub fn compose_app_dir(
    kind: AppDirKind,
    os: OsFlavor,
    app_id: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, PlatformError> {
    let operation = kind.operation();
    validate_app_id(app_id, operation)?;
    let (root_var, subpath) = match (os, kind) {
        (OsFlavor::Macos, AppDirKind::Data | AppDirKind::Config) => {
            ("HOME", "Library/Application Support")
        }
        (OsFlavor::Macos, AppDirKind::Cache) => ("HOME", "Library/Caches"),
        (OsFlavor::Windows, AppDirKind::Data | AppDirKind::Config) => ("APPDATA", ""),
        (OsFlavor::Windows, AppDirKind::Cache) => ("LOCALAPPDATA", ""),
        (OsFlavor::Linux, AppDirKind::Data) => ("XDG_DATA_HOME", ".local/share"),
        (OsFlavor::Linux, AppDirKind::Config) => ("XDG_CONFIG_HOME", ".config"),
        (OsFlavor::Linux, AppDirKind::Cache) => ("XDG_CACHE_HOME", ".cache"),
    };
    let mut dir = if os == OsFlavor::Linux {
        // Use Linux's leading-slash convention even when this pure composer
        // is tested on Windows; Path::is_absolute uses the build host's rules.
        let absolute = |v: &OsString| v.as_encoded_bytes().starts_with(b"/");
        match env(root_var).filter(absolute) {
            Some(root) => PathBuf::from(root),
            None => match env("HOME").filter(absolute) {
                Some(home) => PathBuf::from(home).join(subpath),
                None => {
                    return Err(PlatformError::FileSystem {
                        operation,
                        message: format!(
                            "{root_var} is unset, empty or relative and HOME is not absolute; \
                             cannot resolve the app directory"
                        ),
                    })
                }
            },
        }
    } else {
        match env(root_var) {
            Some(v) if !v.is_empty() => PathBuf::from(v).join(subpath),
            _ => {
                return Err(PlatformError::FileSystem {
                    operation,
                    message: format!(
                        "{root_var} is unset or empty; cannot resolve the app directory"
                    ),
                })
            }
        }
    };
    dir.push(app_id);
    if os == OsFlavor::Windows && kind == AppDirKind::Cache {
        dir.push("Cache");
    }
    Ok(dir)
}

/// An `app_id` is exactly one path component on every OS: non-empty, not
/// `.`/`..`, no `/` or `\` (both are separators on Windows), no NUL.
pub(crate) fn validate_app_id(app_id: &str, operation: &'static str) -> Result<(), PlatformError> {
    openapp_platform::identity::validate_app_id(app_id).map_err(|error| PlatformError::FileSystem {
        operation,
        message: error.to_string(),
    })
}

/// The host's [`OsFlavor`], or the "not wired" error for hosts without an arm
/// (targets other than macOS, Windows and Linux).
fn host_flavor(operation: &'static str) -> Result<OsFlavor, PlatformError> {
    #[cfg(target_os = "macos")]
    {
        let _ = operation;
        Ok(OsFlavor::Macos)
    }
    #[cfg(windows)]
    {
        let _ = operation;
        Ok(OsFlavor::Windows)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = operation;
        Ok(OsFlavor::Linux)
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        Err(PlatformError::FileSystem {
            operation,
            message: format!(
                "{operation} has no arm for this OS yet (macOS + Windows + Linux only)"
            ),
        })
    }
}

/// Compose for the host + `std::env`, then `create_dir_all` it, mapping an
/// `io::Error` onto a [`PlatformError::FileSystem`] tagged with the kind's
/// operation.
fn resolve_and_create(kind: AppDirKind, app_id: &str) -> Result<PathBuf, PlatformError> {
    let operation = kind.operation();
    let dir = compose_app_dir(kind, host_flavor(operation)?, app_id, &|key| {
        openapp_env::var_os(key)
    })?;
    std::fs::create_dir_all(&dir).map_err(|e| PlatformError::FileSystem {
        operation,
        message: e.to_string(),
    })?;
    Ok(dir)
}

/// The per-app **data** directory (`~/Library/Application Support/<app_id>` on
/// macOS, `%APPDATA%\<app_id>` on Windows, `$XDG_DATA_HOME/<app_id>` or
/// `$HOME/.local/share/<app_id>` on Linux), created if absent.
///
/// Generalizes the lockfile hand-roll (`single_instance.rs`): reads the root
/// variable, pushes the OS subpath, `create_dir_all`s it, and returns the path.
///
/// # Errors
///
/// Returns `Err(PlatformError::FileSystem { operation: "app_data_dir", .. })` when
/// the root variable is unset/empty, `app_id` is not a single path component,
/// or `create_dir_all` fails (NO silent fallback).
pub fn app_data_dir(app_id: &str) -> Result<PathBuf, PlatformError> {
    resolve_and_create(AppDirKind::Data, app_id)
}

/// The per-app **config** directory. On macOS and Windows this is the same as
/// [`app_data_dir`] (neither separates config from data — deliberate), created
/// if absent. Linux uses `$XDG_CONFIG_HOME/<app_id>` or `$HOME/.config/<app_id>`.
///
/// # Errors
///
/// Returns `Err(PlatformError::FileSystem { operation: "app_config_dir", .. })`
/// under the same conditions as [`app_data_dir`].
// AP#11-DEFERRED: public app-dir triple member; app_data_dir is the wired one, config awaits a downstream app that separates config from data.
pub fn app_config_dir(app_id: &str) -> Result<PathBuf, PlatformError> {
    resolve_and_create(AppDirKind::Config, app_id)
}

/// The per-app **cache** directory (`~/Library/Caches/<app_id>` on macOS,
/// `%LOCALAPPDATA%\<app_id>\Cache` on Windows, `$XDG_CACHE_HOME/<app_id>` or
/// `$HOME/.cache/<app_id>` on Linux), created if absent.
///
/// # Errors
///
/// Returns `Err(PlatformError::FileSystem { operation: "app_cache_dir", .. })`
/// under the same conditions as [`app_data_dir`].
// AP#11-DEFERRED: public app-dir triple member; awaits a downstream consumer that writes a purgeable cache distinct from app_data_dir.
pub fn app_cache_dir(app_id: &str) -> Result<PathBuf, PlatformError> {
    resolve_and_create(AppDirKind::Cache, app_id)
}
