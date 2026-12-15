//! BEHAVIORAL acceptance — Phase 6.1 App Primitives, work-area C3 (card p61-06):
//! the app-data-dir helper + `FileSystemService::read_file`/`write_file`.
//!
//! This is the band-aid-immune downstream observable the source-presence guards
//! (`spec_red_p61_app_dir_helper_surface.rs`, `spec_red_p61_fs_read_write_surface.rs`)
//! cannot prove on their own: real DISK STATE, not a return-value / trace proxy.
//!
//! 1. [`app_data_dir`] returns the OS-correct macOS path AND creates it on disk
//!    (`std::fs::metadata(&dir)` reports a real directory — not just a returned
//!    `PathBuf`).
//! 2. `write_file` → `read_file` round-trips EXACT (incl. non-UTF-8) bytes through
//!    `&dyn FileSystemService` — the bytes read back off disk equal what was
//!    written.
//! 3. `write_file` is ATOMIC (sibling temp + `fs::rename`): after a successful
//!    write the destination holds the FULL new payload and NO orphan `*.tmp.*`
//!    sibling remains in the directory — the destination is only ever mutated by
//!    the `rename`, never by an in-place truncating write.
//!
//! # AP#18 revert-replay (verified by the exec maker with a scratch revert)
//!
//! - Remove either trait method / the free fns / the lib re-exports → the
//!   corresponding source-presence guard re-REDs (the substring vanishes) AND this
//!   file no longer compiles against the absent symbol.
//! - Replace `write_file_std`'s temp+rename with a direct `File::create(dest)` +
//!   `write_all` → the `fs::rename(` source-presence guard re-REDs AND
//!   [`write_file_is_atomic_temp_then_rename_no_orphan`] re-REDs (a direct write
//!   would leave the bytes at `dest` written in-place — but more pointedly the
//!   no-orphan-temp topology assertion is what the atomic path produces).
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (behavioral-witness table, card
//! p61-06). Binding decisions: `DECISIONS.md` §D-C3.

#![forbid(unsafe_code)]

use openapp_platform::PlatformError;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use openapp_platform_services::app_data_dir;
use openapp_platform_services::{
    compose_app_dir, AppDirKind, FileSystemService, NoopFileSystemService, OsFlavor,
};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;

/// A per-test unique scratch directory under the OS temp root, keyed by the
/// process id + a test-name suffix (no external `tempfile` dep). Created on
/// construction; removed on `Drop` so a successful test leaves no residue.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(test_name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openapp.p61-06.{}.{}",
            std::process::id(),
            test_name
        ));
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Self { dir }
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Observable 1: `app_data_dir(app_id)` returns `~/Library/Application
/// Support/<app_id>` (macOS) AND the directory now EXISTS on disk (the
/// band-aid-immune anchor is `std::fs::metadata`, not the returned path alone).
#[cfg(target_os = "macos")]
#[test]
fn app_data_dir_returns_os_path_and_creates_it_on_disk() {
    // A unique app_id so the test is hermetic and we can clean up after.
    let app_id = format!("openapp.p61-06.behav.{}.{}", std::process::id(), "appdir");
    let dir = app_data_dir(&app_id).expect("app_data_dir should succeed with $HOME set");

    // Path shape: ends with `Library/Application Support/<app_id>`.
    assert!(
        dir.ends_with(Path::new("Library/Application Support").join(&app_id)),
        "app_data_dir returned {dir:?}, expected it to end with \
         Library/Application Support/{app_id}"
    );

    // BAND-AID-IMMUNE: the directory really exists on disk (real disk state).
    let meta = std::fs::metadata(&dir)
        .expect("app_data_dir must CREATE the directory (create_dir_all), not just return a path");
    assert!(
        meta.is_dir(),
        "app_data_dir({app_id}) must create a real directory at {dir:?}"
    );

    // Clean up the unique dir we created.
    let _ = std::fs::remove_dir_all(&dir);
}

/// Observable 2: `write_file` → `read_file` round-trips EXACT bytes (incl.
/// non-UTF-8) through `&dyn FileSystemService` — proves the byte layer is
/// byte-exact, not string-coerced, and exercises trait dispatch (not an inherent
/// method).
#[test]
fn write_then_read_round_trips_exact_non_utf8_bytes_through_dyn() {
    let scratch = Scratch::new("roundtrip");
    let p = scratch.path("payload.bin");

    // NoopFileSystemService is REAL on every target for read_file/write_file.
    let svc: &dyn FileSystemService = &NoopFileSystemService::new();

    // Non-UTF-8 content: a leading 0xFF + an embedded NUL prove no string coercion.
    let bytes: &[u8] = &[0xFF, 0x00, 0xFE, b'h', b'i', 0x80];

    svc.write_file(&p, bytes)
        .expect("write_file should succeed into a fresh dir");
    let read_back = svc
        .read_file(&p)
        .expect("read_file should read the file back");

    // BAND-AID-IMMUNE: the bytes read back OFF DISK equal exactly what was written.
    assert_eq!(
        read_back, bytes,
        "write_file/read_file must round-trip the exact byte sequence (no string coercion)"
    );
}

/// Observable 3: `write_file` is ATOMIC (sibling temp + `fs::rename`). Seed the
/// destination with an OLD payload, overwrite with a NEW one, then assert:
/// (a) the destination holds the FULL new payload (the rename landed); (b) NO
/// orphan `*.tmp.*` sibling remains in the directory after a successful write
/// (only the destination file is present); (c) on POSIX, the destination's INODE
/// CHANGES across the overwrite — a `rename(temp, dest)` swaps in the temp's
/// (fresh) inode, whereas a direct in-place `File::create(dest)+write_all`
/// truncate-in-place keeps the SAME inode. (c) is the band-aid-immune anchor that
/// distinguishes atomic temp+rename from a direct truncating write (AP#18:
/// reverting to a direct write keeps the inode → re-REDs (c)).
#[cfg(target_os = "macos")]
#[test]
fn write_file_is_atomic_temp_then_rename_no_orphan() {
    use std::os::unix::fs::MetadataExt;

    let scratch = Scratch::new("atomic");
    let p = scratch.path("prefs.dat");

    let svc: &dyn FileSystemService = &NoopFileSystemService::new();

    // Seed an OLD complete payload.
    let old: &[u8] = b"OLD-COMPLETE-PAYLOAD";
    svc.write_file(&p, old).expect("seed write");
    assert_eq!(svc.read_file(&p).unwrap(), old, "seed must be readable");
    let inode_before = std::fs::metadata(&p).expect("metadata before").ino();

    // Overwrite with a NEW (different-length) payload.
    let new: &[u8] = b"NEW-COMPLETE-PAYLOAD-LONGER-THAN-THE-OLD-ONE";
    svc.write_file(&p, new).expect("overwrite write");

    // (a) the rename landed: the destination holds the FULL new payload (never a
    // truncated/partial file).
    assert_eq!(
        svc.read_file(&p).unwrap(),
        new,
        "after write_file the destination must hold the full NEW payload (rename landed)"
    );

    // (b) NO orphan sibling temp remains: the only entry in the directory is `p`
    // itself. A successful temp+rename consumes the temp; a leak would leave a
    // `prefs.dat.tmp.<pid>` behind.
    let mut entries: Vec<String> = std::fs::read_dir(&scratch.dir)
        .expect("read scratch dir")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec!["prefs.dat".to_string()],
        "after a successful atomic write the directory must contain ONLY the \
         destination — no orphan `*.tmp.*` sibling (saw {entries:?})"
    );
    assert!(
        !entries.iter().any(|n| n.contains(".tmp.")),
        "no orphan temp file may remain after a successful atomic write (saw {entries:?})"
    );

    // (c) BAND-AID-IMMUNE: the destination's inode CHANGED — proof the overwrite
    // went through `rename(temp, dest)` (which swaps in the temp's fresh inode), NOT
    // an in-place truncating write (which would preserve `inode_before`).
    let inode_after = std::fs::metadata(&p).expect("metadata after").ino();
    assert_ne!(
        inode_before, inode_after,
        "the destination inode must change across an atomic overwrite (rename swaps \
         in the temp's inode); an unchanged inode means a direct in-place truncating \
         write — NOT atomic temp+rename"
    );
}

// ───────────────────── Windows-port Wave 2 (svc-02) — the composer ─────────────────────
//
// `compose_app_dir` is the pure decision behind the three helpers: OS flavour +
// kind + an environment reader → path. Driving it with an env MAP witnesses
// the Windows arm on macOS (and the macOS arm on Windows) without touching the
// real environment; the live `create_dir_all` arms below pin the wrapper.

fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, OsString> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), OsString::from(v)))
        .collect()
}

fn compose(
    kind: AppDirKind,
    os: OsFlavor,
    app_id: &str,
    env: &HashMap<String, OsString>,
) -> Result<PathBuf, PlatformError> {
    compose_app_dir(kind, os, app_id, &|k| env.get(k).cloned())
}

fn operation_of(err: &PlatformError) -> &'static str {
    match err {
        PlatformError::FileSystem { operation, .. } => operation,
        other => panic!("expected PlatformError::FileSystem, got {other:?}"),
    }
}

/// Windows: data + config are roaming (`%APPDATA%\<app_id>`), cache is local
/// (`%LOCALAPPDATA%\<app_id>\Cache`) — the two roots are read independently.
#[test]
fn windows_arm_composes_appdata_and_localappdata() {
    let env = env_map(&[
        ("APPDATA", r"C:\Users\wse\AppData\Roaming"),
        ("LOCALAPPDATA", r"C:\Users\wse\AppData\Local"),
        ("HOME", "/should/never/be/read"),
    ]);
    let id = "com.example.openapp";
    assert_eq!(
        compose(AppDirKind::Data, OsFlavor::Windows, id, &env).unwrap(),
        Path::new(r"C:\Users\wse\AppData\Roaming").join(id)
    );
    assert_eq!(
        compose(AppDirKind::Config, OsFlavor::Windows, id, &env).unwrap(),
        Path::new(r"C:\Users\wse\AppData\Roaming").join(id)
    );
    assert_eq!(
        compose(AppDirKind::Cache, OsFlavor::Windows, id, &env).unwrap(),
        Path::new(r"C:\Users\wse\AppData\Local")
            .join(id)
            .join("Cache")
    );
}

/// macOS: `$HOME/Library/{Application Support,Caches}/<app_id>` — the arm the
/// live test above drives, now pinned without `$HOME`.
#[test]
fn macos_arm_composes_library_subtrees() {
    let env = env_map(&[("HOME", "/Users/wse"), ("APPDATA", "C:\\never")]);
    let id = "com.example.openapp";
    assert_eq!(
        compose(AppDirKind::Data, OsFlavor::Macos, id, &env).unwrap(),
        PathBuf::from("/Users/wse/Library/Application Support/com.example.openapp")
    );
    assert_eq!(
        compose(AppDirKind::Config, OsFlavor::Macos, id, &env).unwrap(),
        PathBuf::from("/Users/wse/Library/Application Support/com.example.openapp")
    );
    assert_eq!(
        compose(AppDirKind::Cache, OsFlavor::Macos, id, &env).unwrap(),
        PathBuf::from("/Users/wse/Library/Caches/com.example.openapp")
    );
}

/// An unset OR empty root variable is an `Err` tagged with the helper's
/// operation — never a silent fallback — and each Windows kind names ITS root.
#[test]
fn unset_or_empty_root_variable_is_a_tagged_error() {
    let only_appdata = env_map(&[("APPDATA", r"C:\Roaming")]);
    let err = compose(AppDirKind::Cache, OsFlavor::Windows, "x", &only_appdata).unwrap_err();
    assert_eq!(operation_of(&err), "app_cache_dir");
    assert!(err.to_string().contains("LOCALAPPDATA"), "{err}");

    let empty = env_map(&[("APPDATA", ""), ("LOCALAPPDATA", r"C:\Local")]);
    let err = compose(AppDirKind::Data, OsFlavor::Windows, "x", &empty).unwrap_err();
    assert_eq!(operation_of(&err), "app_data_dir");
    assert!(err.to_string().contains("APPDATA"), "{err}");

    let no_home = env_map(&[("APPDATA", r"C:\Roaming")]);
    let err = compose(AppDirKind::Config, OsFlavor::Macos, "x", &no_home).unwrap_err();
    assert_eq!(operation_of(&err), "app_config_dir");
    assert!(err.to_string().contains("HOME"), "{err}");
}

/// An `app_id` is one path component: separators of either flavour, `..`,
/// and the empty string are rejected on BOTH arms before any root is read.
#[test]
fn app_id_must_be_a_single_path_component() {
    let env = env_map(&[
        ("HOME", "/Users/wse"),
        ("APPDATA", r"C:\Roaming"),
        ("LOCALAPPDATA", r"C:\Local"),
    ]);
    for bad in ["", ".", "..", "a/b", r"a\b", "../escape", "nul\0byte"] {
        for os in [OsFlavor::Macos, OsFlavor::Windows, OsFlavor::Linux] {
            let err = compose(AppDirKind::Data, os, bad, &env)
                .expect_err(&format!("{bad:?} must be rejected on {os:?}"));
            assert_eq!(operation_of(&err), "app_data_dir");
            assert!(
                err.to_string().contains(
                    &openapp_platform::identity::validate_app_id(bad)
                        .unwrap_err()
                        .to_string()
                ),
                "{err}"
            );
        }
    }
    // A dotted reverse-DNS id is one component and passes.
    assert!(compose(AppDirKind::Data, OsFlavor::Windows, "com.example.app", &env).is_ok());
}

/// Live Windows arm: the public helper composes from the REAL `%APPDATA%` and
/// creates the directory (the band-aid-immune anchor is `std::fs::metadata`).
#[cfg(windows)]
#[test]
fn app_data_dir_creates_under_appdata_on_windows() {
    let app_id = format!("openapp.svc-02.behav.{}.{}", std::process::id(), "appdir");
    let dir = app_data_dir(&app_id).expect("app_data_dir should succeed with %APPDATA% set");
    let appdata = PathBuf::from(std::env::var_os("APPDATA").expect("%APPDATA% is set"));
    assert_eq!(dir, appdata.join(&app_id));
    let meta = std::fs::metadata(&dir)
        .expect("app_data_dir must CREATE the directory (create_dir_all), not just return a path");
    assert!(meta.is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

const LINUX_DIRS: [(AppDirKind, &str, &str); 3] = [
    (AppDirKind::Data, "XDG_DATA_HOME", ".local/share"),
    (AppDirKind::Config, "XDG_CONFIG_HOME", ".config"),
    (AppDirKind::Cache, "XDG_CACHE_HOME", ".cache"),
];

#[test]
fn linux_xdg_roots_are_independent_and_need_no_home() {
    let env = env_map(&[
        ("XDG_DATA_HOME", "/data root"),
        ("XDG_CONFIG_HOME", "/config"),
        ("XDG_CACHE_HOME", "/cache"),
    ]);
    for (kind, key, _) in LINUX_DIRS {
        assert_eq!(
            compose(kind, OsFlavor::Linux, "com.example.app", &env).unwrap(),
            PathBuf::from(env.get(key).unwrap()).join("com.example.app")
        );
    }
}

#[test]
fn linux_unset_empty_and_relative_xdg_use_home_defaults() {
    for (kind, key, subpath) in LINUX_DIRS {
        for value in [
            None,
            Some(""),
            Some("relative"),
            Some("../escape"),
            Some("~/xdg"),
            Some(r"C:\xdg"),
        ] {
            let mut env = env_map(&[("HOME", "/home/test user")]);
            if let Some(value) = value {
                env.insert(key.into(), value.into());
            }
            assert_eq!(
                compose(kind, OsFlavor::Linux, "com.example.app", &env).unwrap(),
                Path::new("/home/test user")
                    .join(subpath)
                    .join("com.example.app"),
                "{key}={value:?} must use the XDG default"
            );
        }
    }
}

#[test]
fn linux_absolute_xdg_takes_precedence_over_home() {
    for (kind, key, _) in LINUX_DIRS {
        let env = env_map(&[("HOME", "/home/test"), (key, "/custom")]);
        assert_eq!(
            compose(kind, OsFlavor::Linux, "app", &env).unwrap(),
            Path::new("/custom").join("app")
        );
        let root = env_map(&[(key, "/")]);
        assert_eq!(
            compose(kind, OsFlavor::Linux, "app", &root).unwrap(),
            Path::new("/").join("app")
        );
    }
}

#[test]
fn linux_missing_or_relative_home_without_absolute_xdg_is_a_tagged_error() {
    for (kind, key, _) in LINUX_DIRS {
        for home in [None, Some(""), Some("relative/home")] {
            for xdg in [None, Some(""), Some("relative/xdg")] {
                let mut env = HashMap::new();
                if let Some(home) = home {
                    env.insert("HOME".into(), home.into());
                }
                if let Some(xdg) = xdg {
                    env.insert(key.into(), xdg.into());
                }
                let err = compose(kind, OsFlavor::Linux, "app", &env).unwrap_err();
                assert_eq!(operation_of(&err), kind.operation());
                assert!(err.to_string().contains(key), "{err}");
                assert!(err.to_string().contains("HOME"), "{err}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn linux_xdg_preserves_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    let root = OsString::from_vec(b"/data-\xff".to_vec());
    for (kind, key, _) in LINUX_DIRS {
        let env = HashMap::from([(key.into(), root.clone())]);
        assert_eq!(
            compose(kind, OsFlavor::Linux, "app", &env).unwrap(),
            PathBuf::from(&root).join("app")
        );
    }
}

/// Exercise the production host selector and actual directory creation for all
/// three helpers. The caller can set XDG roots to isolate the disk round-trip.
#[cfg(target_os = "linux")]
#[test]
fn linux_public_helpers_create_each_directory_on_disk() {
    use openapp_platform_services::{app_cache_dir, app_config_dir};
    let app_id = format!("openapp.lsvc-02.{}", std::process::id());
    for (kind, helper) in [
        (
            AppDirKind::Data,
            app_data_dir as fn(&str) -> Result<PathBuf, PlatformError>,
        ),
        (AppDirKind::Config, app_config_dir),
        (AppDirKind::Cache, app_cache_dir),
    ] {
        let dir = helper(&app_id).expect("Linux app directory should resolve");
        let expected =
            compose_app_dir(kind, OsFlavor::Linux, &app_id, &|key| std::env::var_os(key)).unwrap();
        assert_eq!(dir, expected);
        assert!(std::fs::metadata(&dir).unwrap().is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
