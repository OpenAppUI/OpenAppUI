//! §2 CONFORMANCE — "Dependency direction is strictly downward."
//!
//! The workspace crate graph is a DAG whose NORMAL (non-dev) dependency edges
//! always point to a STRICTLY-lower architectural tier. Dev-dependencies are
//! EXEMPT: the `__test-support` cycles (`openapp-widget` <-> `openapp-layout` /
//! `openapp-text` / `openapp-style` / `openapp-widgets`) are intentional and
//! Cargo permits dev-dep cycles.
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §2 "Layered Stack".
//!
//! DOC-CLAIMED CONTRACT (§2): "Dependency direction is strictly downward ...
//! Violations are caught by workspace lint." THIS TEST IS that enforcement
//! (the p7 conformance audit found no lint/cargo-deny/CI job actually backed
//! the claim — S2-F1). It reads every `crates/*/Cargo.toml` LIVE and fails on
//! any normal-dependency edge that points to an equal- or higher-tier crate,
//! so the invariant can no longer silently drift.
//!
//! TIER MAP: the architectural tier of each workspace crate (0 = most
//! primitive). Derived from the REAL acyclic dependency order (longest path to
//! a tier-0 leaf), NOT the §2 diagram's original conceptual layer numbers —
//! the audit (S2-F2) found those mislabelled `openapp-signals` (a bottom-level
//! primitive, not the "Layer 3 runtime") and inverted `openapp-widget`
//! (a mid/high core) versus `openapp-text` (which sits ABOVE it). The layout
//! crate now contains geometry primitives only and sits below the runtime. Keep this map in sync with the §2 "Crate dependency tiers" table.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// `CARGO_MANIFEST_DIR` for the `openapp-workspace-tests` package IS the
/// workspace root.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// (crate, architectural tier). 0 = most primitive. A normal dependency must
/// always target a STRICTLY lower tier than the crate declaring it.
// The reset edge puts trace above the std-only worker; the optional DevTools
// owner puts the dev-only testkit above DevTools. These are pinned
// longest-path ranks, not dynamically inferred exemptions during the test.
const TIERS: &[(&str, u32)] = &[
    // w5-46: shared time is a web-time-only leaf, below all framework readers.
    ("openapp-clock", 0),
    ("openapp-env", 0),
    ("openapp-geo", 0),
    ("openapp-trace", 1),
    // Heat 2 / U6-1: the civil date family (over openapp-clock + openapp-geo).
    ("openapp-civil", 1),
    ("openapp-macros", 0),
    ("openapp-model-derive", 0),
    ("openapp-a11y", 0),
    ("openapp-test-worker", 0),
    // The file walk and lexer of the source checks.
    ("openapp-test-source", 0),
    ("openapp-i18n-macros", 1),
    ("openapp-signals", 2),
    ("openapp-async", 2),
    ("openapp-paint", 2),
    ("openapp-style", 3),
    ("openapp-model", 3),
    ("openapp-net", 3),
    ("openapp-icons", 3),
    ("openapp-platform", 4),
    ("openapp-grid", 4),
    ("openapp-platform-services", 5),
    ("openapp-widget", 6),
    // Scene reads localized readouts, so it sits above openapp-i18n.
    ("openapp-scene", 9),
    ("openapp-text", 7),
    ("openapp-layout", 1),
    ("openapp-i18n", 8),
    ("openapp-widgets", 10),
    ("openapp-devtools", 11),
    ("openapp-widgets-testkit", 12),
    ("openapp", 12),
];

fn tier_map() -> BTreeMap<String, u32> {
    TIERS.iter().map(|(n, t)| (n.to_string(), *t)).collect()
}

/// Parse a `Cargo.toml`'s NORMAL (non-dev) dependency edges on other
/// `openapp-*` crates. Section-aware: a header ending in `dependencies]`
/// (including `[build-dependencies]` and `[target.'cfg(..)'.dependencies]`) is
/// a normal-dep section UNLESS it mentions `dev-dependencies` (exempt).
/// Handles inline (`openapp-foo = ...`), dotted (`openapp-foo.workspace = ..`),
/// and table (`[dependencies.openapp-foo]`) forms; comment/blank lines ignored.
fn normal_openapp_deps(manifest: &str, self_name: &str) -> Vec<String> {
    let mut in_normal = false;
    let mut deps: Vec<String> = Vec::new();
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let is_dev = line.contains("dev-dependencies");
            // Table form: `[dependencies.openapp-foo]` / `[build-dependencies.openapp-foo]`.
            let table = line
                .strip_prefix("[dependencies.")
                .or_else(|| line.strip_prefix("[build-dependencies."));
            if let Some(rest) = table {
                let name = rest.trim_end_matches(']');
                if name.starts_with("openapp-") && name != self_name {
                    deps.push(name.to_string());
                }
                in_normal = false; // the following lines are that dep's fields
                continue;
            }
            // A dev-dep table header (or any dev section) — skip its body.
            if is_dev {
                in_normal = false;
                continue;
            }
            in_normal = line.contains("dependencies]") || line.contains("dependencies.");
            continue;
        }
        if !in_normal {
            continue;
        }
        // Dependency line inside a normal section: `openapp-foo = ...` or
        // `openapp-foo.workspace = ...`. Take the key up to the first space,
        // `=`, or `.`.
        let key = line.split([' ', '=', '.']).next().unwrap_or("");
        if key.starts_with("openapp-") && key != self_name {
            deps.push(key.to_string());
        }
    }
    deps.sort();
    deps.dedup();
    deps
}

#[test]
fn normal_dependencies_point_strictly_downward_by_tier() {
    let crates_dir = workspace_root().join("crates");
    let tiers = tier_map();
    let mut violations: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut edges_checked = 0usize;

    let mut entries: Vec<PathBuf> = fs::read_dir(&crates_dir)
        .expect("read crates/ directory")
        .map(|e| e.expect("crates/ dir entry").path())
        .collect();
    entries.sort();

    for path in entries {
        let manifest_path = path.join("Cargo.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .expect("crate dir name")
            .to_string_lossy()
            .to_string();
        seen.push(name.clone());

        let src_tier = match tiers.get(&name) {
            Some(t) => *t,
            None => {
                violations.push(format!(
                    "crate `{name}` has no tier in TIERS — a new crate was added. \
                     Assign it an architectural tier (see ARCHITECTURE.md §2 'Crate \
                     dependency tiers') so the strictly-downward invariant stays enforced."
                ));
                continue;
            }
        };

        let manifest = fs::read_to_string(&manifest_path).expect("read crate Cargo.toml");
        for dep in normal_openapp_deps(&manifest, &name) {
            edges_checked += 1;
            match tiers.get(&dep) {
                Some(&dep_tier) if dep_tier >= src_tier => violations.push(format!(
                    "UPWARD/FLAT normal dependency: `{name}` (tier {src_tier}) -> `{dep}` \
                     (tier {dep_tier}) violates §2 'dependency direction is strictly \
                     downward'. Either the dependency is misplaced, or the tier map is wrong."
                )),
                Some(_) => {}
                None => violations.push(format!(
                    "`{name}` depends on `{dep}`, which is not in TIERS — add it."
                )),
            }
        }
    }

    // Catch stale TIERS entries (a listed crate that no longer exists).
    for (n, _) in TIERS {
        if !seen.iter().any(|s| s == n) {
            violations.push(format!(
                "TIERS lists `{n}` but `crates/{n}` does not exist — remove the stale entry."
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "§2 strictly-downward dependency invariant violated:\n  {}",
        violations.join("\n  ")
    );

    // Anti-vacuity: the workspace has many dozens of normal `openapp-*` edges.
    // A near-zero count means the manifest parser regressed and the check
    // above passed for the wrong reason.
    assert!(
        edges_checked >= 40,
        "only {edges_checked} normal openapp-* dependency edges parsed across crates/* \
         — expected 40+. The Cargo.toml parser (normal_openapp_deps) likely regressed; \
         the strictly-downward check may be passing vacuously."
    );
}
