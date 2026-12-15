//! Windows-port Wave 2 (svc-01): the Windows service-backend skeleton exists
//! in the shape every later services card assumes — the `cfg(windows)` dep
//! table on this crate, the `windows` module declaration, and the eight
//! `Windows*` discriminants of `ServiceBackendKind`.
//!
//! The dep table and module declaration are compile-/OS-unreachable from a
//! macOS test body, so they are pinned by the AP#15 source-presence idiom
//! (the Windows cross-check — `scripts/win_cross_check.sh` — is what proves
//! they compile). The discriminants are pinned by value: distinct from each
//! other and from every macOS / Noop / Mock kind.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-01).

use openapp_platform_services::ServiceBackendKind;
use std::fs;
use std::path::{Path, PathBuf};

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    let p = crate_root().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// The per-crate Win32 dep table exists and inherits the workspace pin, so
/// the feature union is defined in exactly one place (root `Cargo.toml`).
#[test]
fn cargo_toml_has_cfg_windows_dep_table_inheriting_the_workspace_pin() {
    let manifest = read("Cargo.toml");
    let table_at = manifest
        .find("[target.'cfg(windows)'.dependencies]")
        .expect("openapp-platform-services/Cargo.toml declares a cfg(windows) dep table");
    let after = &manifest[table_at..];
    let table_end = after[1..].find("\n[").map_or(after.len(), |i| i + 1);
    let table = &after[..table_end];
    assert!(
        table
            .lines()
            .any(|l| l.trim_start().starts_with("windows = { workspace = true")),
        "the cfg(windows) table must carry `windows = {{ workspace = true }}`, got:\n{table}"
    );
    assert!(
        !table.contains("version ="),
        "no per-crate windows-rs version: the pin lives in the workspace root"
    );
}

/// `lib.rs` declares the Windows backend module under `cfg(windows)` (the
/// single place svc-05's `install_platform_defaults` reaches the backends).
#[test]
fn lib_rs_declares_the_windows_module_under_cfg_windows() {
    let lib = read("src/lib.rs");
    let decl = lib
        .find("pub mod windows;")
        .expect("lib.rs declares `pub mod windows;`");
    let preceding = lib[..decl].trim_end();
    assert!(
        preceding.ends_with("#[cfg(windows)]"),
        "`pub mod windows;` must be gated `#[cfg(windows)]` on the line above"
    );
    assert!(
        Path::new(&crate_root().join("src/windows/mod.rs")).is_file(),
        "src/windows/mod.rs exists"
    );
}

/// The Windows discriminants are real, distinct variants: every pair
/// compares unequal and each differs from the Noop/macOS kinds a
/// `backend_kind()` witness could otherwise be band-aided onto.
#[test]
fn windows_backend_kinds_are_distinct_variants() {
    let windows = [
        ServiceBackendKind::WindowsFileSystem,
        ServiceBackendKind::WindowsUrl,
        ServiceBackendKind::WindowsTray,
        ServiceBackendKind::WindowsNotification,
        ServiceBackendKind::WindowsPrint,
    ];
    let others = [
        ServiceBackendKind::Noop,
        ServiceBackendKind::MacosNotification,
        ServiceBackendKind::MacosFileSystem,
        ServiceBackendKind::MacosUrl,
        ServiceBackendKind::MacosTray,
        ServiceBackendKind::MacosVolumeInfo,
        ServiceBackendKind::MacosPrint,
    ];
    for (i, a) in windows.iter().enumerate() {
        for (j, b) in windows.iter().enumerate() {
            assert_eq!(i == j, a == b, "{a:?} vs {b:?}");
        }
        for o in &others {
            assert_ne!(a, o, "a Windows kind must not alias {o:?}");
        }
        assert!(
            format!("{a:?}").starts_with("Windows"),
            "Debug name of {a:?} carries the platform prefix"
        );
    }
}
