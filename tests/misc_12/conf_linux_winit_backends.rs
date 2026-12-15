//! Linux-port Wave 0 (lbuild-01): the workspace winit pin is
//! `default-features = false` (only `rwh_06`), so on Linux winit has neither
//! backend and hits its "platform not supported" `compile_error!`. Every manifest
//! that names winit must therefore re-enable X11 + Wayland in a
//! `[target.'cfg(target_os = "linux")'.dependencies]` table. `cargo check
//! --workspace` hides a missing table through feature unification (xtask only
//! failed under a plain `cargo check -p xtask`), so the tables are pinned here.
//!
//! Plan: `docs/build/linux-port/CARDS.md` (lbuild-01).

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(
                name.as_ref(),
                "target" | ".git" | "third_party" | "node_modules"
            ) {
                manifests(&path, out);
            }
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

/// The `winit = ...` line inside the Linux target dependency table, if any.
fn linux_winit_line(text: &str) -> Option<&str> {
    let mut in_linux_table = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_linux_table = trimmed == "[target.'cfg(target_os = \"linux\")'.dependencies]";
            continue;
        }
        if in_linux_table && trimmed.starts_with("winit") && trimmed.contains('=') {
            return Some(trimmed);
        }
    }
    None
}

#[test]
fn every_winit_consumer_enables_x11_and_wayland_on_linux() {
    let mut all = Vec::new();
    manifests(&root(), &mut all);
    let root_manifest = root().join("Cargo.toml");
    let consumers: Vec<PathBuf> = all
        .into_iter()
        .filter(|p| *p != root_manifest)
        .filter(|p| {
            std::fs::read_to_string(p).is_ok_and(|t| {
                // A `[patch.*]` entry (a standalone example workspace mirrors
                // the root's) redirects the crate; it consumes nothing.
                let mut in_patch = false;
                t.lines().any(|l| {
                    let l = l.trim_start();
                    if l.starts_with('[') {
                        in_patch = l.starts_with("[patch");
                    }
                    !in_patch && l.starts_with("winit") && l.contains('=')
                })
            })
        })
        .collect();
    assert!(
        consumers
            .iter()
            .any(|p| p.ends_with("crates/openapp-platform/Cargo.toml")),
        "expected openapp-platform to consume winit; found {consumers:?}"
    );
    for manifest in &consumers {
        let text = std::fs::read_to_string(manifest).unwrap();
        let line = linux_winit_line(&text).unwrap_or_else(|| {
            panic!(
                "{} names winit but has no `[target.'cfg(target_os = \"linux\")'.dependencies]` \
                 winit entry; without it winit builds with no backend on Linux (lbuild-01)",
                manifest.display()
            )
        });
        for feature in ["\"x11\"", "\"wayland\""] {
            assert!(
                line.contains(feature),
                "{}: the Linux winit entry must enable {feature}: {line}",
                manifest.display()
            );
        }
    }
}
