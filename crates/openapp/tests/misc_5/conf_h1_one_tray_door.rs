//! Heat 1 lane D — hunt U5-8 residue (RED-first, AP#15 source-presence idiom).
//!
//! `TrayService` through `PlatformTrayService` is the ONE tray door on every
//! host (card api-host-neutral, PR #164, did the umbrella half). The residue:
//!
//! 1. No tray-capability symbol under a `target_os` cfg in the umbrella's
//!    lib.rs (prelude included), and `TrayIcon` defined once in tray.rs with
//!    no cfg-forked twin (pinned; green since PR #164).
//! 2. The P4.9 macOS-only builder is DELETED, not demoted: no
//!    `StatusItem` / `InstalledStatusItem` / `StatusItemBackend` /
//!    `StatusItemSpec` / `StatusItemOp` public item and no `with_backend` in
//!    openapp-platform-services, and no `pub mod status_item` (the NSImage
//!    / NSMenu helpers of the macOS backend stay crate-private).
//!
//! The behavioural arm (preservation) installs through the umbrella names
//! only and asserts the host's backend identity.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

const TRAY_SYMBOLS: &[&str] = &["Tray", "StatusItem"];

#[test]
fn no_tray_symbol_is_host_forked_on_the_umbrella_or_in_tray_rs() {
    let mut found = Vec::new();
    let lib = std::fs::read_to_string(crates().join("openapp/src/lib.rs")).unwrap();
    let lines: Vec<&str> = lib.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if !t.starts_with("pub use ") || !TRAY_SYMBOLS.iter().any(|s| t.contains(s)) {
            continue;
        }
        let mut k = n;
        while k > 0 {
            k -= 1;
            let above = lines[k].trim_start();
            if !above.starts_with("#[") {
                break;
            }
            if above.contains("target_os") || above.contains("windows") || above.contains("unix") {
                found.push(format!(
                    "openapp/src/lib.rs:{} — tray export under a host cfg: {t}",
                    n + 1
                ));
            }
        }
    }
    let tray =
        std::fs::read_to_string(crates().join("openapp-platform-services/src/tray.rs")).unwrap();
    let defs: Vec<usize> = tray
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            l.trim_start().starts_with("pub enum TrayIcon")
                || l.trim_start().starts_with("pub use crate::status_item")
        })
        .map(|(n, _)| n + 1)
        .collect();
    if defs.len() != 1 {
        found.push(format!("openapp-platform-services/src/tray.rs — {} TrayIcon definitions at {defs:?} (want one)", defs.len()));
    }
    assert!(
        found.is_empty(),
        "one tray vocabulary on every host (hunt U5-8):\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn the_macos_only_status_item_builder_is_deleted() {
    let mut files = Vec::new();
    rust_files(&crates().join("openapp-platform-services/src"), &mut files);
    files.sort();
    let retired = [
        "pub struct StatusItem ",
        "pub struct StatusItem{",
        "pub struct InstalledStatusItem",
        "pub trait StatusItemBackend",
        "pub struct StatusItemSpec",
        "pub enum StatusItemOp",
        "pub fn with_backend(",
        "pub mod status_item",
        "pub struct MockStatusItemBackend",
        "pub struct MockStatusItemHandle",
    ];
    let mut found = Vec::new();
    for file in files {
        let rel = file.strip_prefix(crates()).unwrap().display().to_string();
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in xtask::walk::lex(&text)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            let t = line.trim_start();
            for item in retired {
                if t.starts_with(item)
                    || (item == "pub struct StatusItem " && t == "pub struct StatusItem {")
                {
                    found.push(format!(
                        "{rel}:{} — `{}` survives beside the one tray door",
                        n + 1,
                        item.trim()
                    ));
                }
            }
        }
    }
    found.dedup();
    assert!(
        found.is_empty(),
        "{} public StatusItem item(s) — `TrayService` through `PlatformTrayService` is the one tray door; the P4.9 \
         builder is deleted with tombstones, not demoted (hunt U5-8):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn an_umbrella_only_tray_reports_the_host_backend() {
    use openapp::{PlatformTrayService, TrayService as _};
    let service = PlatformTrayService::new();
    let kind = service.backend_kind();
    let label = format!("{kind:?}");
    if cfg!(target_os = "macos") {
        assert_eq!(
            label, "MacosTray",
            "the one door is the NSStatusItem backend on macOS"
        );
    } else if cfg!(target_os = "linux") {
        assert_eq!(
            label, "LinuxTray",
            "the one door is the StatusNotifierItem backend on Linux"
        );
    } else if cfg!(windows) {
        assert_eq!(
            label, "WindowsTray",
            "the one door is the notification-area backend on Windows"
        );
    }
    assert_eq!(
        service.is_available(),
        cfg!(any(target_os = "macos", target_os = "linux", windows))
    );
}
