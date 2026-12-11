//! No umbrella feature requests a host-bound GPU build.
//!
//! The GPU backends are per-host: Metal on macOS, Vulkan on Windows and Linux.
//! The umbrella turns each on for its own host through a target-specific
//! dependency table, because cargo cannot gate a FEATURE by target. An umbrella
//! FEATURE that forwards a GPU backend is therefore wrong on every host: on its
//! own host it adds nothing (the target table already did it), and on the other
//! host it asks Skia for a backend that does not build there (`skia-safe/metal`
//! off macOS, `skia-safe/vulkan` on macOS). That was `gpu-metal`, `gpu-vulkan`
//! and `wgpu-compositor` on the umbrella.
//!
//! Invariant (read from the manifests, no build): following `[features]`
//! forwards through the workspace crates, no umbrella feature reaches a
//! `skia-safe` GPU backend feature. The failure text lists every offender.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use toml::{Table, Value};

/// The `skia-safe` features that build on one host only.
const HOST_BOUND: &[&str] = &["skia-safe/metal", "skia-safe/vulkan"];

struct Krate {
    features: BTreeMap<String, Vec<String>>,
    /// Dependency key → package name, across every target table.
    deps: BTreeMap<String, String>,
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn workspace() -> BTreeMap<String, Krate> {
    let root_manifest: Table = std::fs::read_to_string(root().join("Cargo.toml"))
        .expect("read the root manifest")
        .parse()
        .expect("root manifest parses");
    let ws = root_manifest["workspace"]
        .as_table()
        .expect("workspace table");
    let ws_deps = ws
        .get("dependencies")
        .and_then(Value::as_table)
        .cloned()
        .unwrap_or_default();
    let mut crates = BTreeMap::new();
    for member in ws["members"]
        .as_array()
        .expect("members")
        .iter()
        .filter_map(Value::as_str)
    {
        let Ok(text) = std::fs::read_to_string(root().join(member).join("Cargo.toml")) else {
            continue;
        };
        let m: Table = text.parse().expect("member manifest parses");
        let Some(name) = m
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let mut k = Krate {
            features: BTreeMap::new(),
            deps: BTreeMap::new(),
        };
        if let Some(f) = m.get("features").and_then(Value::as_table) {
            for (n, items) in f {
                let items = items
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                k.features.insert(n.clone(), items);
            }
        }
        let mut tables: Vec<&Table> = m
            .get("dependencies")
            .and_then(Value::as_table)
            .into_iter()
            .collect();
        if let Some(targets) = m.get("target").and_then(Value::as_table) {
            for t in targets.values().filter_map(Value::as_table) {
                tables.extend(t.get("dependencies").and_then(Value::as_table));
            }
        }
        for t in tables {
            for (key, spec) in t {
                let own = spec.get("package").and_then(Value::as_str);
                let pinned = ws_deps
                    .get(key)
                    .and_then(|p| p.get("package"))
                    .and_then(Value::as_str);
                k.deps
                    .insert(key.clone(), own.or(pinned).unwrap_or(key).to_string());
            }
        }
        crates.insert(name.to_string(), k);
    }
    crates
}

/// Every external `package/feature` the umbrella feature `start` switches on.
fn external_reach(ws: &BTreeMap<String, Krate>, start: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut out = BTreeSet::new();
    let mut stack = vec![("openapp".to_string(), start.to_string())];
    while let Some((c, f)) = stack.pop() {
        if !seen.insert((c.clone(), f.clone())) {
            continue;
        }
        let Some(k) = ws.get(&c) else { continue };
        for item in k.features.get(&f).into_iter().flatten() {
            if let Some((dep, df)) = item.split_once('/') {
                let dep = dep.trim_end_matches('?');
                let pkg = k.deps.get(dep).cloned().unwrap_or_else(|| dep.to_string());
                if ws.contains_key(&pkg) {
                    stack.push((pkg, df.to_string()));
                } else {
                    out.insert(format!("{pkg}/{df}"));
                }
            } else if !item.starts_with("dep:") {
                stack.push((c.clone(), item.clone()));
            }
        }
    }
    out
}

#[test]
fn no_umbrella_feature_requests_a_host_bound_gpu_build() {
    let ws = workspace();
    let umbrella = ws
        .get("openapp")
        .expect("the umbrella is a workspace member");
    assert!(
        umbrella.features.contains_key("default"),
        "the scan read the umbrella's features"
    );
    let mut offenders = Vec::new();
    for feature in umbrella.features.keys() {
        let reach = external_reach(&ws, feature);
        let bound: Vec<&str> = HOST_BOUND
            .iter()
            .copied()
            .filter(|b| reach.contains(*b))
            .collect();
        if !bound.is_empty() {
            offenders.push(format!("`{feature}` reaches {bound:?}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "umbrella features that request a host-bound GPU build (no-op on their own host, \
         a broken Skia build on the other):\n{}",
        offenders.join("\n")
    );
}

/// The detector follows the real backend features: both GPU backends draw
/// through Graphite over wgpu, which is not host-bound, so neither reaches a
/// `HOST_BOUND` Skia build.
#[test]
fn the_backend_features_reach_skia_through_graphite() {
    let ws = workspace();
    let paint = ws.get("openapp-paint").expect("openapp-paint is a member");
    for backend in ["gpu-metal", "gpu-vulkan"] {
        assert!(
            paint
                .features
                .get(backend)
                .is_some_and(|f| f.iter().any(|i| i == "graphite")),
            "{backend} draws through Graphite"
        );
    }
    assert!(paint
        .features
        .get("graphite")
        .is_some_and(|f| f.iter().any(|i| i.starts_with("skia-safe/wgpu"))));
}
