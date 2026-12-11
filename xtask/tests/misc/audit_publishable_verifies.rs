//! `cargo xtask audit-publishable` is honest about the patch table.
//!
//! The workspace builds against forks wired in through the root
//! `[patch.crates-io]`, and cargo ignores a dependency's patch table: an app
//! that takes `openapp` from the registry builds against the stock crates.
//! A packaging check that builds nothing (`cargo package --no-verify`) passes
//! while that build fails. The leg therefore
//!
//! - verify-builds (`cargo package` without `--no-verify`) every publishable
//!   member whose normal and build dependency closure reaches no patched
//!   package, so the build an outside app gets is the build checked here; and
//! - reports every publishable member that reaches a patched package as a
//!   NAMED finding that names the patched packages, and fails on it, instead
//!   of passing.
//!
//! These arms pin the planner the leg runs (no cargo build inside a test): the
//! patch table is read from the root manifest, the split is computed from
//! `cargo metadata`-shaped JSON, and the verify invocation carries no
//! `--no-verify`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;
use xtask::audit_publishable::{patched_crates, plan, verify_args, ForkDependent, Plan};

fn source() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/audit_publishable.rs");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // Comments out (through the one source lexer), whitespace collapsed: a
    // signature in prose does not count.
    let lexed = xtask::walk::lex(&text).expect("audit_publishable.rs must lex");
    lexed
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn the_leg_reads_the_patch_table() {
    let src = source();
    assert!(
        src.contains("pub fn patched_crates(root_manifest: &str) -> Result<BTreeSet<String>, String>"),
        "audit-publishable must read the root `[patch.crates-io]` table (the forks an outside app does not get): \
         `pub fn patched_crates(root_manifest: &str) -> Result<BTreeSet<String>, String>` is absent"
    );
}

#[test]
fn the_leg_splits_verifiable_members_from_fork_dependent_ones() {
    let src = source();
    assert!(
        src.contains("pub fn plan(metadata: &serde_json::Value, patched: &BTreeSet<String>) -> Plan"),
        "audit-publishable must decide, per publishable member, verify-build or named fork finding: \
         `pub fn plan(metadata: &serde_json::Value, patched: &BTreeSet<String>) -> Plan` is absent"
    );
}

#[test]
fn the_leg_verify_builds_what_it_can() {
    let src = source();
    assert!(
        src.contains("pub fn verify_args(plan: &Plan) -> Vec<String>"),
        "audit-publishable must verify-build the members that can build against registry dependencies: \
         `pub fn verify_args(plan: &Plan) -> Vec<String>` is absent"
    );
}

// ── behaviour of the planner the leg runs ───────────────────────────────────

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn the_patch_table_is_the_crates_io_patch_list() {
    let manifest = r#"
        [workspace]
        members = ["crates/*"]
        [patch.crates-io]
        skia-safe = { path = "third_party/skia-safe" }
        winit = { path = "vendor/winit" }
        [patch."https://example.org/git"]
        other = { path = "vendor/other" }
    "#;
    assert_eq!(
        patched_crates(manifest).expect("parse"),
        names(&["skia-safe", "winit"])
    );
    assert_eq!(
        patched_crates("[workspace]\n").expect("parse"),
        BTreeSet::new(),
        "no patch table, no forks"
    );
    let live =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml"))
            .expect("root manifest");
    let live = patched_crates(&live).expect("parse the root manifest");
    assert!(
        live.contains("skia-safe") && live.contains("accesskit_macos"),
        "control: the workspace patches skia-safe and accesskit_macos today; read {live:?}"
    );
}

/// `cargo metadata`-shaped JSON: `(id, name, source, publish)` packages,
/// workspace members, and `(from, to, kinds)` resolve edges.
fn metadata(
    packages: &[(&str, Option<&str>, bool)],
    members: &[&str],
    edges: &[(&str, &str, &[Option<&str>])],
) -> serde_json::Value {
    let packages: Vec<_> = packages.iter().map(|(name, source, publish)| json!({
        "id": format!("{name} 0.1.0"), "name": name, "version": "0.1.0",
        "source": source, "publish": if *publish { serde_json::Value::Null } else { json!([]) },
    })).collect();
    let mut nodes = std::collections::BTreeMap::<String, Vec<serde_json::Value>>::new();
    for p in &packages {
        nodes
            .entry(p["id"].as_str().expect("package id").to_owned())
            .or_default();
    }
    for (from, to, kinds) in edges {
        nodes.entry(format!("{from} 0.1.0")).or_default().push(json!({
            "name": to, "pkg": format!("{to} 0.1.0"),
            "dep_kinds": kinds.iter().map(|k| json!({ "kind": k, "target": null })).collect::<Vec<_>>(),
        }));
    }
    json!({
        "packages": packages,
        "workspace_members": members.iter().map(|m| format!("{m} 0.1.0")).collect::<Vec<_>>(),
        "resolve": { "nodes": nodes.into_iter().map(|(id, deps)| json!({ "id": id, "deps": deps })).collect::<Vec<_>>() },
    })
}

const REGISTRY: Option<&str> = Some("registry+https://github.com/rust-lang/crates.io-index");

#[test]
fn a_member_that_reaches_a_patched_package_is_a_named_finding_never_a_pass() {
    let meta = metadata(
        &[
            ("app", None, true),
            ("lib", None, true),
            ("leaf", None, true),
            ("dev-only", None, true),
            ("tool", None, false),
            ("stock-notify-user", None, true),
            ("bridge", REGISTRY, true),
            ("skia-safe", None, true),
            ("notify", REGISTRY, true),
            ("itoa", REGISTRY, true),
        ],
        &[
            "app",
            "lib",
            "leaf",
            "dev-only",
            "tool",
            "stock-notify-user",
        ],
        &[
            ("app", "lib", &[None]),
            // Reached through a registry crate, at build time.
            ("lib", "bridge", &[Some("build")]),
            ("bridge", "skia-safe", &[None]),
            ("leaf", "itoa", &[None]),
            // A dev-dependency is not part of a dependent's build.
            ("dev-only", "skia-safe", &[Some("dev")]),
            ("tool", "skia-safe", &[None]),
            // The registry `notify`, not the patched path copy.
            ("stock-notify-user", "notify", &[None]),
        ],
    );
    let got = plan(&meta, &names(&["skia-safe", "notify"]));
    assert_eq!(
        got,
        Plan {
            verify: vec!["dev-only".into(), "leaf".into(), "stock-notify-user".into()],
            fork_dependent: vec![
                ForkDependent { krate: "app".into(), patched: vec!["skia-safe".into()] },
                ForkDependent { krate: "lib".into(), patched: vec!["skia-safe".into()] },
            ],
        },
        "every publishable member is either verify-built or a named fork finding; a publish = false member is neither"
    );
    let finding = got.fork_dependent[0].render();
    assert!(
        finding.starts_with("app:") && finding.contains("skia-safe"),
        "the finding names the crate and the fork: {finding}"
    );
}

#[test]
fn the_verify_pass_builds_the_packaged_sources() {
    let args = verify_args(&Plan {
        verify: vec!["leaf".into(), "geo".into()],
        fork_dependent: Vec::new(),
    });
    assert_eq!(args.first().map(String::as_str), Some("package"));
    assert!(
        !args.iter().any(|a| a == "--no-verify"),
        "the verify pass must build: {args:?}"
    );
    let selected: Vec<&str> = args
        .windows(2)
        .filter(|w| w[0] == "-p")
        .map(|w| w[1].as_str())
        .collect();
    assert_eq!(
        selected,
        ["leaf", "geo"],
        "one invocation selects every verifiable member (siblings resolve locally)"
    );
    assert!(
        verify_args(&Plan::default()).is_empty(),
        "nothing verifiable, no cargo run"
    );
}
