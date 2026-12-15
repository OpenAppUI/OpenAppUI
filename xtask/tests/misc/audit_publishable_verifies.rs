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
//! The workspace now patches nothing: the patched third-party crates are
//! OpenApp's published copies (`openapp-winit`, `openapp-skia-safe`, ...),
//! named by `package = ...` from outside the members. The leg finds every such
//! copy a publishable member reaches and packages and verify-builds it with the
//! members, in a staged workspace that makes the copies members (cargo resolves
//! an unpublished sibling only among members). These arms pin that discovery
//! and the staged manifest.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;
use xtask::audit_publishable::{
    patched_crates, plan, published_copies, staged_manifest, verify_args, ForkDependent, Plan,
    PublishedCopy,
};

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
    let text =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml"))
            .expect("root manifest");
    let live = patched_crates(&text).expect("parse the root manifest");
    assert!(
        live.is_empty(),
        "control: the workspace patches nothing (a patch table never reaches an app built from \
         crates.io); read {live:?}"
    );
    // Control: every crate the workspace used to patch is OpenApp's published copy,
    // named by `package`, at an exact version, from a path the leg stages.
    let manifest: toml::Table = text.parse().expect("parse the root manifest");
    let deps = manifest["workspace"]["dependencies"]
        .as_table()
        .expect("[workspace.dependencies]");
    for (key, package, dir) in [
        (
            "skia-safe",
            "openapp-skia-safe",
            "third_party/rust_skia_m158/skia-safe",
        ),
        ("winit", "openapp-winit", "vendor/winit-0.30.13"),
        ("taffy", "openapp-taffy", "vendor/taffy-0.14.0"),
        ("notify", "openapp-notify", "vendor/notify-8.2.0"),
        (
            "notify-debouncer-full",
            "openapp-notify-debouncer-full",
            "vendor/notify-debouncer-full-0.7.0",
        ),
        (
            "accesskit_macos",
            "openapp-accesskit-macos",
            "third_party/accesskit_macos",
        ),
    ] {
        let spec = deps.get(key).and_then(toml::Value::as_table);
        let field = |name: &str| spec.and_then(|s| s.get(name)).and_then(toml::Value::as_str);
        assert_eq!(
            field("package"),
            Some(package),
            "control: `{key}` names the published copy"
        );
        assert_eq!(
            field("path"),
            Some(dir),
            "control: `{key}` is the copy at {dir}"
        );
        assert!(
            field("version").is_some_and(|v| v.starts_with('=')),
            "control: `{key}` pins the copy's exact version (a published dependent needs one)"
        );
    }
}

/// `cargo metadata`-shaped JSON with manifest paths, for copy discovery.
fn metadata_with_paths(
    packages: &[(&str, Option<&str>, bool, &str)],
    members: &[&str],
    edges: &[(&str, &str, &[Option<&str>])],
) -> serde_json::Value {
    let plain: Vec<(&str, Option<&str>, bool)> =
        packages.iter().map(|(n, s, p, _)| (*n, *s, *p)).collect();
    let mut meta = metadata(&plain, members, edges);
    for (package, (_, _, _, dir)) in meta["packages"]
        .as_array_mut()
        .expect("packages")
        .iter_mut()
        .zip(packages)
    {
        package["manifest_path"] = json!(format!("/ws/{dir}/Cargo.toml"));
    }
    meta
}

#[test]
fn the_leg_finds_every_published_copy_a_publishable_member_reaches() {
    let meta = metadata_with_paths(
        &[
            ("openapp", None, true, "crates/openapp"),
            ("openapp-paint", None, true, "crates/openapp-paint"),
            ("tool", None, false, "xtask"),
            ("openapp-skia-safe", None, true, "third_party/skia-safe"),
            (
                "openapp-skia-bindings",
                None,
                true,
                "third_party/skia-bindings",
            ),
            ("openapp-winit", None, true, "vendor/winit"),
            ("dev-copy", None, true, "vendor/dev-copy"),
            ("tool-copy", None, true, "vendor/tool-copy"),
            ("private-copy", None, false, "vendor/private-copy"),
            ("itoa", REGISTRY, true, "registry/itoa"),
        ],
        &["openapp", "openapp-paint", "tool"],
        &[
            ("openapp", "openapp-paint", &[None]),
            ("openapp", "openapp-winit", &[None]),
            // A copy reached through another copy, at build time.
            ("openapp-paint", "openapp-skia-safe", &[None]),
            (
                "openapp-skia-safe",
                "openapp-skia-bindings",
                &[Some("build")],
            ),
            ("openapp-paint", "itoa", &[None]),
            ("openapp-paint", "private-copy", &[None]),
            // Not shipped: a dev edge, and an edge from an unpublished member.
            ("openapp", "dev-copy", &[Some("dev")]),
            ("tool", "tool-copy", &[None]),
        ],
    );
    let copies = published_copies(&meta);
    let names: Vec<&str> = copies.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        ["openapp-skia-bindings", "openapp-skia-safe", "openapp-winit", "private-copy"],
        "members are not copies, registry crates are not copies, dev and unpublished edges ship nothing"
    );
    assert_eq!(
        copies[2],
        PublishedCopy {
            name: "openapp-winit".into(),
            dir: PathBuf::from("/ws/vendor/winit"),
            publishable: true
        }
    );
    assert!(
        !copies[3].publishable,
        "a copy declared publish = false is reported as such (the leg makes it a finding)"
    );
}

#[test]
fn the_staged_manifest_makes_the_copies_members() {
    let root = r#"
        [workspace]
        members = ["crates/a", "crates/b"]
        exclude = ["fuzz", "vendor/winit", "third_party/skia-safe"]
        [workspace.dependencies]
        winit = { package = "openapp-winit", version = "=0.30.13", path = "vendor/winit" }
        [patch.crates-io]
        other = { path = "vendor/other" }
    "#;
    let staged: toml::Table = staged_manifest(
        root,
        &["vendor/winit".into(), "third_party/skia-safe".into()],
    )
    .expect("stage")
    .parse()
    .expect("the staged manifest parses");
    let list = |key: &str| -> Vec<String> {
        staged["workspace"][key]
            .as_array()
            .expect("array")
            .iter()
            .map(|v| v.as_str().expect("path").to_owned())
            .collect()
    };
    assert_eq!(
        list("members"),
        [
            "crates/a",
            "crates/b",
            "vendor/winit",
            "third_party/skia-safe"
        ]
    );
    assert_eq!(
        list("exclude"),
        ["fuzz"],
        "a staged copy is no longer excluded; the rest stays excluded"
    );
    assert_eq!(
        staged["workspace"]["dependencies"]["winit"]["package"].as_str(),
        Some("openapp-winit"),
        "everything else is kept"
    );
    assert_eq!(
        patched_crates(&toml::to_string(&staged).expect("serialize")).expect("parse"),
        names(&["other"]),
        "the patch table, if any, is kept and still read"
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
