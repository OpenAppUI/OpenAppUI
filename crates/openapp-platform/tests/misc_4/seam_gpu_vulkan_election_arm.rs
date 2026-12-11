//! **plat-16a (ruling R13, 2026-09-15) — the `gpu-vulkan` election arm.**
//!
//! The Windows GPU backend is Vulkan (shared with Linux); `Backend::D3D12` and
//! the empty `gpu-d3d` feature stub are retired. This seam pins, from ANY host
//! (the platform is injected — `resolve_backend_for`):
//!
//! 1. the Windows/Linux election arms — `Auto` and explicit `Vulkan`, with and
//!    without a device — through the PRODUCTION election fn;
//! 2. the manifest shape (AP#15 source-presence idiom): `gpu-d3d` is gone from
//!    every manifest, and every manifest that activates `gpu-metal` from a macOS
//!    target table carries the Windows `gpu-vulkan` twin — so `-p X` and
//!    `--workspace` resolve the same GPU feature world on Windows;
//! 3. the probe discipline: election must never report a GPU backend this build
//!    cannot present, so while `app.rs` has no `WindowBackend::Vulkan` arm the
//!    production device-init probe has no Vulkan arm either (they land together
//!    in plat-16c).
//!
//! Named to the `seam_<feature>_*` convention the anti-vapor scanner matches.

use std::path::{Path, PathBuf};

use openapp_geo::Platform;
use openapp_platform::{native_gpu_backend, resolve_backend_for, Backend, DeviceHandle};

fn ok_device() -> Option<DeviceHandle> {
    Some(DeviceHandle::default())
}

#[test]
fn seam_gpu_vulkan_is_the_native_gpu_backend_of_windows_and_linux() {
    assert_eq!(native_gpu_backend(Platform::Windows), Some(Backend::Vulkan));
    assert_eq!(native_gpu_backend(Platform::Linux), Some(Backend::Vulkan));
    assert_eq!(native_gpu_backend(Platform::MacOs), Some(Backend::Metal));
}

#[test]
fn seam_gpu_vulkan_auto_elects_vulkan_with_a_device_and_softbuffer_without() {
    for platform in [Platform::Windows, Platform::Linux] {
        let with = resolve_backend_for(platform, Backend::Auto, ok_device);
        assert_eq!(with.backend, Backend::Vulkan, "{platform:?}");
        assert!(
            with.device.is_some(),
            "{platform:?}: a kept GPU election carries the device"
        );
        assert!(
            !with.fell_back,
            "{platform:?}: Auto picking the best backend is not a degrade"
        );

        let without = resolve_backend_for(platform, Backend::Auto, || None);
        assert_eq!(without.backend, Backend::Softbuffer, "{platform:?}");
        assert!(without.device.is_none(), "{platform:?}");
        assert!(
            !without.fell_back,
            "{platform:?}: Auto without a device is the launch-safety arm, not a degrade"
        );
    }
}

#[test]
fn seam_gpu_vulkan_explicit_request_is_kept_with_a_device_and_degrades_without() {
    for platform in [Platform::Windows, Platform::Linux] {
        let kept = resolve_backend_for(platform, Backend::Vulkan, ok_device);
        assert_eq!(kept.backend, Backend::Vulkan, "{platform:?}");
        assert!(kept.device.is_some(), "{platform:?}");
        assert!(!kept.fell_back, "{platform:?}");

        let degraded = resolve_backend_for(platform, Backend::Vulkan, || None);
        assert_eq!(degraded.backend, Backend::Softbuffer, "{platform:?}");
        assert!(degraded.device.is_none(), "{platform:?}");
        assert!(
            degraded.fell_back,
            "{platform:?}: an explicit GPU request whose init failed IS a degrade"
        );
    }
    // The macOS side of the same rule: Vulkan has no present path there.
    let foreign = resolve_backend_for(Platform::MacOs, Backend::Vulkan, ok_device);
    assert_eq!(foreign.backend, Backend::Softbuffer);
    assert!(foreign.fell_back);
}

// ── manifest shape (source-presence) ─────────────────────────────────────────

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/openapp-platform → workspace root")
        .to_path_buf()
}

/// Every workspace manifest: the root one plus `crates/*/Cargo.toml`.
fn manifests() -> Vec<(PathBuf, String)> {
    let root = workspace_root();
    let mut paths = vec![root.join("Cargo.toml")];
    for entry in std::fs::read_dir(root.join("crates")).expect("crates/") {
        let manifest = entry.expect("dir entry").path().join("Cargo.toml");
        if manifest.is_file() {
            paths.push(manifest);
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let text =
                std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
            (p, text)
        })
        .collect()
}

/// The non-comment lines of a manifest (a tombstone comment may name the
/// retired feature; a live key may not).
fn live_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim_start().starts_with('#'))
}

/// How many `openapp-paint` / `openapp-platform` dependency lines in tables
/// whose header contains `table_marker` activate `feature`.
fn activations(text: &str, table_marker: &str, feature: &str) -> usize {
    let mut in_table = false;
    let mut n = 0;
    for line in live_lines(text) {
        let t = line.trim();
        if t.starts_with('[') {
            in_table = t.starts_with("[target.") && t.contains(table_marker);
            continue;
        }
        if in_table
            && (t.starts_with("openapp-paint") || t.starts_with("openapp-platform"))
            && t.contains(&format!("\"{feature}\""))
        {
            n += 1;
        }
    }
    n
}

#[test]
fn seam_gpu_vulkan_gpu_d3d_is_retired_from_every_manifest() {
    for (path, text) in manifests() {
        for line in live_lines(&text) {
            assert!(
                !line.contains("gpu-d3d"),
                "{}: `gpu-d3d` was retired by ruling R13 (the Windows GPU backend is \
                 Vulkan) but a live manifest line still names it: {line:?}",
                path.display()
            );
        }
    }
}

#[test]
fn seam_gpu_vulkan_every_macos_metal_activation_has_windows_and_linux_twins() {
    let mut seen_any = false;
    for (path, text) in manifests() {
        let metal = activations(&text, "target_os = \"macos\"", "gpu-metal");
        let vulkan = activations(&text, "cfg(windows)", "gpu-vulkan");
        // Linux composites through Graphite on the wgpu compositor (Phase 8):
        // `gpu-graphite` on openapp-platform, `wgpu-graphite` on openapp-paint.
        let graphite = activations(&text, "target_os = \"linux\"", "gpu-graphite")
            + activations(&text, "target_os = \"linux\"", "wgpu-graphite");
        // A crate that asks for the macOS compositor directly (`wgpu-compositor`)
        // asks for the Linux one directly too (`wgpu-graphite`).
        let compositor = metal + activations(&text, "target_os = \"macos\"", "wgpu-compositor");
        seen_any |= metal > 0;
        assert_eq!(
            metal,
            vulkan,
            "{}: {metal} macOS-table `gpu-metal` activation(s) but {vulkan} Windows-table \
             `gpu-vulkan` twin(s). The GPU backend is build-level default-on per platform \
             (ruling R13); a manifest that asks for Metal on macOS must ask for Vulkan on \
             Windows, or `cargo test -p <crate>` drifts from `--workspace` on Windows.",
            path.display()
        );
        assert_eq!(
            compositor,
            graphite,
            "{}: {compositor} macOS-table compositor activation(s) but {graphite} Linux-table \
             Graphite twin(s). A manifest that asks for the compositor on macOS must ask \
             for `gpu-graphite` / `wgpu-graphite` on Linux.",
            path.display()
        );
    }
    assert!(
        seen_any,
        "scanner found no gpu-metal activation at all — the scan is broken"
    );
}

#[test]
fn seam_gpu_vulkan_probe_has_no_vulkan_arm_before_the_present_path_exists() {
    let app_rs = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("app.rs"),
    )
    .expect("read src/app.rs");
    // Windows and Linux present Vulkan windows through the shared compositor arm.
    let has_present_arm =
        app_rs.contains("WindowBackend::Vulkan") || app_rs.contains("WindowBackend::Compositor");
    // The probe fn body: from its signature to the next top-level item.
    let start = app_rs
        .find("fn metal_device_init()")
        .or_else(|| app_rs.find("fn gpu_device_init()"))
        .expect("the device-init probe fn exists in app.rs");
    let body = &app_rs[start..];
    let end = body.find("\n}\n").expect("probe fn closes");
    let probe_mentions_vulkan =
        body[..end].to_ascii_lowercase().contains("ash::") || body[..end].contains("gpu-vulkan");
    assert!(
        has_present_arm || !probe_mentions_vulkan,
        "app.rs probes for a Vulkan device but has no `WindowBackend::Vulkan` present arm: \
         the election would report `Backend::Vulkan` for a window that actually presents \
         through softbuffer. The probe arm and the present arm land together (plat-16c)."
    );
}
