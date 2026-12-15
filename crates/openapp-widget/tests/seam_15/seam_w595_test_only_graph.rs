//! w5-95: normal consumers never acquire test dependencies or __test-support features.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use toml::{Table, Value};

fn dependency_tables<'a>(m: &'a Table, kind: &str) -> Vec<&'a Table> {
    let mut tables: Vec<_> = m.get(kind).and_then(Value::as_table).into_iter().collect();
    if let Some(targets) = m.get("target").and_then(Value::as_table) {
        for target in targets.values().filter_map(Value::as_table) {
            tables.extend(target.get(kind).and_then(Value::as_table));
        }
    }
    tables
}
// Platform __test-mock-os is also an explicit test world; default/app activation is still rejected.
fn feature_activates(manifest: &Table, feature: &str, dependency: &str) -> bool {
    let Some(features) = manifest.get("features").and_then(Value::as_table) else {
        return false;
    };
    let mut todo = vec![feature.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(next) = todo.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        if next == dependency
            || next == format!("dep:{dependency}")
            || next.starts_with(&format!("{dependency}/"))
        {
            return true;
        }
        if let Some(edges) = features.get(&next).and_then(Value::as_array) {
            todo.extend(edges.iter().filter_map(Value::as_str).map(str::to_owned));
        }
    }
    false
}
/// The umbrella's public test feature (owner ruling 2026-11-11): an explicit
/// opt-in test world for app authors, like the `__` ones for the workspace.
const PUBLIC_TEST_FEATURE: &str = "ui-testing";
fn test_feature(name: &str) -> bool {
    matches!(
        name,
        "__test-support" | "__test-support-native" | "__test-mock-os"
    ) || name.ends_with("-test-support")
        || name == PUBLIC_TEST_FEATURE
}
fn test_only_optional(manifest: &Table, key: &str, spec: &Value) -> bool {
    if spec.get("optional").and_then(Value::as_bool) != Some(true) {
        return false;
    }
    let Some(features) = manifest.get("features").and_then(Value::as_table) else {
        return false;
    };
    let test = test_feature;
    features
        .keys()
        .any(|name| test(name) && feature_activates(manifest, name, key))
        && !features
            .keys()
            .any(|name| !test(name) && feature_activates(manifest, name, key))
}
fn inspect(name: &str, manifest: &Table) -> Vec<String> {
    let mut bad = Vec::new();
    for table in dependency_tables(manifest, "dependencies") {
        for (key, spec) in table {
            let package = spec.get("package").and_then(Value::as_str).unwrap_or(key);
            if matches!(
                package,
                "proptest" | "trybuild" | "criterion" | "openapp-test-worker"
            ) && !test_only_optional(manifest, key, spec)
            {
                bad.push(format!(
                    "{name}: normal dependency {key} is a test framework"
                ));
            }
            if spec
                .get("features")
                .and_then(Value::as_array)
                .is_some_and(|features| {
                    features
                        .iter()
                        .any(|f| f.as_str() == Some("__test-support"))
                })
            {
                bad.push(format!(
                    "{name}: normal dependency {key} enables __test-support"
                ));
            }
        }
    }
    if let Some(features) = manifest.get("features").and_then(Value::as_table) {
        for (feature, edges) in features {
            // These opt-in features are explicitly test worlds. No app feature
            // may transitively opt into them: the sibling arm checks reachability.
            if test_feature(feature) {
                continue;
            }
            for edge in edges.as_array().unwrap() {
                let edge = edge.as_str().unwrap();
                if test_feature(edge.rsplit('/').next().unwrap()) {
                    bad.push(format!(
                        "{name}/{feature}: production feature enables {edge}"
                    ));
                }
            }
        }
    }
    bad
}
fn manifests(root: &Path) -> BTreeMap<String, Table> {
    fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("Cargo.toml"))
        .filter(|p| p.is_file())
        .map(|path| {
            let manifest: Table = fs::read_to_string(path).unwrap().parse().unwrap();
            (
                manifest["package"]["name"].as_str().unwrap().to_owned(),
                manifest,
            )
        })
        .collect()
}
// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=structural; mechanism=the umbrella normal dependency closure excludes test frameworks and __test-support forwards
#[test]
fn app_dependency_closure_contains_no_test_only_edges() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifests = manifests(&root);
    let mut todo = vec!["openapp".to_owned()];
    let mut seen = BTreeSet::new();
    let mut bad = Vec::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(manifest) = manifests.get(&name) else {
            continue;
        };
        bad.extend(inspect(&name, manifest));
        for table in dependency_tables(manifest, "dependencies") {
            for (key, spec) in table {
                if test_only_optional(manifest, key, spec) {
                    continue;
                }
                todo.push(
                    spec.get("package")
                        .and_then(Value::as_str)
                        .unwrap_or(key)
                        .to_owned(),
                );
            }
        }
    }
    let widgets = &manifests["openapp-widgets"];
    for name in ["proptest", "skia-safe", "fs2"] {
        if dependency_tables(widgets, "dependencies")
            .iter()
            .any(|t| t.contains_key(name))
        {
            bad.push(format!(
                "openapp-widgets: test-only {name} remains a normal dependency"
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "w5-95 production graph leaks:\n{}",
        bad.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=structural; mechanism=manifest detector rejects aliases and target edges while accepting dev dependencies and explicit test-world forwards
#[test]
fn manifest_detector_discriminates_test_worlds_and_aliases() {
    let bad: Table = r#"
        [dependencies]
        alias = { package = "proptest", version = "1" }
        [target.'cfg(unix)'.dependencies]
        runtime = { version = "1", features = ["__test-support"] }
        [features]
        devtools = ["signals/__test-support"]
        another = ["__test-support"]
    "#
    .parse()
    .unwrap();
    assert_eq!(inspect("probe", &bad).len(), 4);
    let good: Table = r#"
        [dev-dependencies]
        proptest = "1"
        [features]
        __test-support = ["signals/__test-support"]
        devtools = ["signals/frame-stats"]
    "#
    .parse()
    .unwrap();
    assert!(inspect("probe", &good).is_empty());
}

#[test]
fn optional_workers_require_only_explicit_test_worlds() {
    let good: Table = r#"[dependencies]
        worker = { package = "openapp-test-worker", version = "1", optional = true }
        [features]
        __test-support = ["dep:worker"]
    "#
    .parse()
    .unwrap();
    assert!(inspect("probe", &good).is_empty());
    let mut mock_world = good.clone();
    mock_world
        .get_mut("features")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert(
            "__test-mock-os".into(),
            Value::Array(vec![Value::String("dep:worker".into())]),
        );
    assert!(inspect("probe", &mock_world).is_empty());
    for edge in ["__test-support", "__test-mock-os", "dep:worker"] {
        let mut bad = mock_world.clone();
        bad.get_mut("features")
            .unwrap()
            .as_table_mut()
            .unwrap()
            .insert(
                "default".into(),
                Value::Array(vec![Value::String(edge.into())]),
            );
        assert!(
            !inspect("probe", &bad).is_empty(),
            "a production activation must fail: {edge}"
        );
    }
}

#[test]
fn native_test_world_is_explicit_and_never_a_production_forward() {
    let good: Table = r#"[features]
        __test-support = []
        __test-support-native = ["__test-support", "paint/__test-support-native"]
    "#
    .parse()
    .unwrap();
    assert!(inspect("probe", &good).is_empty());
    for edge in ["__test-support-native", "paint/__test-support-native"] {
        for production in ["default", "devtools"] {
            let mut bad = good.clone();
            bad.get_mut("features")
                .unwrap()
                .as_table_mut()
                .unwrap()
                .insert(
                    production.into(),
                    Value::Array(vec![Value::String(edge.into())]),
                );
            assert!(
                !inspect("probe", &bad).is_empty(),
                "production {production} must not activate {edge}"
            );
        }
    }
}
