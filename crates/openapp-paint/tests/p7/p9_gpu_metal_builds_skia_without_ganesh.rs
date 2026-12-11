//! Phase 9 of the Graphite switch: macOS draws through the wgpu compositor
//! with Skia Graphite, so the macOS GPU feature builds Skia without Ganesh or
//! its Metal backend (a smaller archive). Linux (phase 8) and Windows (phase 3)
//! draw with Graphite too, so `gpu-vulkan` builds no Ganesh either.

fn feature(manifest: &str, name: &str) -> Vec<String> {
    let line = manifest
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("{name} = [")))
        .unwrap_or_else(|| panic!("openapp-paint declares no `{name}` feature"));
    let body = &line[line.find('[').unwrap() + 1..line.rfind(']').unwrap()];
    body.split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

#[test]
fn gpu_metal_builds_skia_with_graphite_and_without_ganesh() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("openapp-paint manifest");
    let metal = feature(&manifest, "gpu-metal");
    assert!(
        metal.iter().any(|item| item == "graphite"),
        "`gpu-metal` must draw with Graphite: {metal:?}"
    );
    for ganesh in ["skia-safe/ganesh", "skia-safe/metal"] {
        assert!(
            !metal.iter().any(|item| item == ganesh),
            "`gpu-metal` must not build Skia with `{ganesh}`: {metal:?}"
        );
    }
    let graphite = feature(&manifest, "graphite");
    assert!(
        graphite.iter().all(|item| !item.contains("ganesh")),
        "`graphite` must not pull Ganesh in: {graphite:?}"
    );
    let vulkan = feature(&manifest, "gpu-vulkan");
    assert!(
        vulkan.iter().any(|item| item == "graphite")
            && !vulkan.iter().any(|item| item == "skia-safe/ganesh"),
        "Windows draws with Graphite, without Ganesh: {vulkan:?}"
    );
}
