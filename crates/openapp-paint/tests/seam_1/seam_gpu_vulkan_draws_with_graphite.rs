//! Phase 3 of the Graphite switch: Windows draws through the wgpu compositor
//! with Skia Graphite, like macOS and Linux, so `gpu-vulkan` no longer builds
//! Skia's Ganesh Vulkan backend. This seam pins that from the manifest: the
//! Windows backend and Linux's `wgpu-graphite` both draw with Graphite, neither
//! pulls Ganesh or Skia's Vulkan backend in, and each platform's package tests
//! ask for its compositor.
//!
//! Named to the `seam_<feature>_*` convention the anti-vapor scanner matches.

const MANIFEST: &str = include_str!("../../Cargo.toml");

/// The items of `[features] name = [...]`, if the feature exists.
fn feature(name: &str) -> Option<Vec<String>> {
    let line = MANIFEST
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("{name} = [")))?;
    let body = &line[line.find('[')? + 1..line.rfind(']')?];
    Some(
        body.split(',')
            .map(|item| item.trim().trim_matches('"').to_string())
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

/// The non-comment lines of the `[target.'<cfg>'.<table>]` table.
fn table(header: &str) -> Option<Vec<&'static str>> {
    let mut lines = MANIFEST.lines().skip_while(|line| line.trim() != header);
    lines.next()?;
    Some(
        lines
            .take_while(|line| !line.trim_start().starts_with('['))
            .filter(|line| !line.trim_start().starts_with('#') && !line.trim().is_empty())
            .collect(),
    )
}

const GANESH: [&str; 3] = ["skia-safe/ganesh", "skia-safe/vulkan", "dep:ash"];

#[test]
fn seam_gpu_vulkan_draws_with_graphite_for_windows() {
    let vulkan = feature("gpu-vulkan");
    assert!(
        matches!(&vulkan, Some(items) if items.iter().any(|i| i == "graphite")),
        "`gpu-vulkan` must draw with Graphite on Windows: {vulkan:?}"
    );
    for ganesh in GANESH {
        assert!(
            !vulkan.iter().flatten().any(|item| item == ganesh),
            "`gpu-vulkan` must not pull in `{ganesh}`: {vulkan:?}"
        );
    }
    let windows = table("[target.'cfg(windows)'.dev-dependencies]");
    assert!(
        matches!(&windows, Some(lines) if lines.iter().any(|l| l.contains("\"wgpu-vulkan\""))),
        "Windows package tests must ask for the Vulkan compositor: {windows:?}"
    );
}

#[test]
fn seam_gpu_vulkan_and_linux_graphite_share_one_skia_engine() {
    let graphite = feature("wgpu-graphite");
    assert!(
        matches!(&graphite, Some(items) if items.iter().any(|i| i == "graphite")),
        "`wgpu-graphite` must draw with Graphite: {graphite:?}"
    );
    for ganesh in GANESH {
        assert!(
            !graphite.iter().flatten().any(|item| item == ganesh),
            "`wgpu-graphite` must not pull in `{ganesh}`: {graphite:?}"
        );
    }
    let core = feature("__wgpu-core");
    assert!(
        matches!(&core, Some(items) if items.iter().any(|i| i == "graphite")),
        "every compositor build must carry the Graphite engine: {core:?}"
    );
    let linux = table("[target.'cfg(target_os = \"linux\")'.dev-dependencies]");
    assert!(
        matches!(&linux, Some(lines) if lines.iter().any(|l| l.contains("\"wgpu-graphite\""))),
        "Linux package tests must ask for the Graphite compositor: {linux:?}"
    );
}
