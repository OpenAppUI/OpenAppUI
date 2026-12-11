//! `cargo xtask api-baseline` — the public-API ceiling (audit stage S2, hazard A16).
//!
//! ## What it records
//!
//! Every gate that existed before this one is a FLOOR: it keeps the surface from
//! shrinking. Nothing recorded the surface itself, so an addition, a signature
//! change, a bound change or a derive change shipped green. This leg records
//! the public API of the `openapp` umbrella as checked-in text under `api/`,
//! one line per public item, and fails when the rendering of the current tree
//! differs from the checked-in text. A baseline diff in a pull request is the
//! review artefact for an API change.
//!
//! The release ships ONE package (owner ruling): the umbrella is the only
//! semver boundary and the `=`-pinned sub-crates are internal, so only the
//! umbrella is rendered. Every sub-crate item an app can reach is rendered at
//! its umbrella path (cross-crate re-exports resolve through the dependency
//! corpus).
//!
//! The rendering comes from rustdoc JSON (`cargo +nightly rustdoc -p <crate>
//! --lib -- -Z unstable-options --output-format json`), driven here and parsed
//! with the existing `serde_json` dependency rather than `rustdoc-types` or
//! `cargo public-api`: no new dependency, no network, and no pin to one rustdoc
//! `FORMAT_VERSION` (a `rustdoc-types` pin breaks on the next nightly that bumps
//! the format; this reader names the fields it uses and fails loudly on a shape
//! it does not know). Each line is `<public path>: <kind> <signature>`:
//!
//! - structs / unions with their generics and shape, one `field` line per pub
//!   field, `[private fields]` when some are hidden;
//! - enums, one `variant` line each; `[non_exhaustive]` on the type and on each
//!   variant that carries it;
//! - traits with bounds, `[unsafe]` / `[auto]` / dyn-compatibility, one line per
//!   trait item marked `required` / `provided`, and the trait's impls for types
//!   that are not themselves on the surface (blanket and foreign-type impls);
//! - fns with qualifiers, generics, bounds and where-clauses;
//! - every non-blanket trait impl of a surface type, its inherent items, and
//!   its auto traits (`Send`, `Sync`, `Unpin`, `UnwindSafe`, `RefUnwindSafe`,
//!   conditional ones with their where-clause);
//! - consts with their value, statics, type aliases, macros, proc macros;
//! - re-exports resolved: an item is rendered in full at its primary public
//!   path (fewest segments, then lexicographic) with its canonical definition
//!   path; every further path is one `re-export of <primary>` line; a
//!   re-export rustdoc cannot resolve is one `re-export <source>` line.
//!
//! `#[doc(hidden)]` items are not rendered (rustdoc strips them). Lines are
//! sorted and de-duplicated, so the file is byte-stable across runs.
//!
//! ## Feature worlds
//!
//! The umbrella (`openapp`) is rendered once per feature world: `default`
//! (`api/openapp.txt`) and one file per row of
//! [`EXTRA_WORLDS`](crate::api_baseline::EXTRA_WORLDS)
//! (`api/openapp.<label>.txt`) = default plus every feature of the row that the
//! umbrella manifest declares at run time (a name the manifest lacks is
//! reported, not invented):
//!
//! - `devtools` — the inspector surface;
//! - `hot-reload` — watched themes, assets and catalogs, rebuild requests;
//! - `async` — the smol spawner beside the default tokio one;
//! - `testing` — the public test facade and its deliberately enabled
//!   test-support closure.
//!
//! Never `--all-features`. The feature set
//! used is written in each file's header, so a change of the world is a diff.
//! rustdoc runs with `--cfg docsrs`, so an item a crate annotates with
//! `cfg_attr(docsrs, doc(cfg(…)))` carries a `[cfg(…)]` flag; rustdoc JSON
//! does not record the cfg of an unannotated item, so the umbrella's
//! feature-gated surface is otherwise the difference between a world file and
//! `api/openapp.txt`.
//!
//! ## Host
//!
//! rustdoc documents the host it runs on. The umbrella is host-neutral by
//! policy P4 (`cargo xtask audit-host-neutral`), so its files carry no host and
//! a diff on another host is a P4 finding.
//!
//! ## Modes and exit codes
//!
//! - `--check` (default): render into a temporary directory and diff against
//!   `api/`; every difference, missing baseline or stale baseline is a finding,
//!   printed as a unified diff with `+added / -removed / ~changed` counts.
//! - `--write`: regenerate `api/` after an intentional surface change.
//! - `--toolchain <name>` (default `nightly`). Every other `api/*.txt` is a
//!   stale baseline finding (a sub-crate file included).
//!
//! Exit 0 clean, 1 findings, 2 tool error, `EXIT_SKIP` (3) when the nightly
//! toolchain is absent — `scripts/legs.toml` declares that code as a skip, so
//! `cargo xtask audit-all` passes on a stable-only host. rustdoc writes its JSON
//! into the normal target directory (`<target>/doc/<crate>.json`); nothing is
//! installed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::Value;

/// The dedicated exit code for "could not run here" (no nightly toolchain;
/// for `semver-checks`, no tool or no release tag). `scripts/legs.toml`
/// declares it as `skip_exit` for both legs.
pub const EXIT_SKIP: i32 = 3;

/// The one semver boundary: the only crate rendered, once per feature world.
pub const UMBRELLA: &str = "openapp";

/// The umbrella's feature worlds beside `default`: `(label, features)`, rendered
/// to `api/openapp.<label>.txt` with the features on top of `default`. Only the
/// names the umbrella manifest declares at run time are used. `async-tokio` is
/// a default feature, so the `async` world renders both spawners.
pub const EXTRA_WORLDS: &[(&str, &[&str])] = &[
    ("devtools", &["devtools"]),
    ("hot-reload", &["hot-reload"]),
    ("async", &["async-smol"]),
    ("testing", &["ui-testing"]),
];

/// The baseline directory, relative to the workspace root.
pub const API_DIR: &str = "api";

const DEFAULT_TOOLCHAIN: &str = "nightly";

/// The stable auto traits recorded per surface type. rustdoc also lists
/// nightly-only ones (`Freeze`, `UnsafeUnpin`, …) whose set moves with the
/// nightly, so they are left out.
const STABLE_AUTO_TRAITS: &[&str] = &["RefUnwindSafe", "Send", "Sync", "Unpin", "UnwindSafe"];

/// Compiler-internal marker impls (`#[derive(PartialEq)]` adds
/// `StructuralPartialEq`): not API, and their names move with the nightly.
const COMPILER_MARKERS: &[&str] = &[
    "StructuralPartialEq",
    "StructuralEq",
    "Freeze",
    "UnsafeUnpin",
];

/// Binary entry point: trailing argv after the subcommand.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

#[derive(Debug)]
struct Options {
    write: bool,
    toolchain: String,
}

fn parse_args(args: &[String]) -> Result<Option<Options>, String> {
    let mut options = Options {
        write: false,
        toolchain: DEFAULT_TOOLCHAIN.into(),
    };
    let mut mode = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--write" | "--check" => {
                if mode
                    .replace(arg.clone())
                    .is_some_and(|previous| previous != *arg)
                {
                    return Err("--write and --check are exclusive".into());
                }
                options.write = arg == "--write";
            }
            "--toolchain" => {
                options.toolchain = iter.next().ok_or("--toolchain needs a value")?.clone()
            }
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Some(options))
}

fn print_help() {
    eprintln!(
        "usage: cargo xtask api-baseline [--check | --write] [--toolchain <name>]\n\
         \n\
         Renders the public API of the openapp umbrella in each feature world from rustdoc\n\
         JSON (nightly) and compares it with api/openapp[.<world>].txt. --check (default) diffs, --write regenerates\n\
         after an intentional surface change. Exit 0 clean, 1 findings, 2 tool error,\n\
         3 nightly toolchain absent (a skip)."
    );
}

/// One rendering job: the umbrella in one feature world.
#[derive(Debug, Clone)]
struct World {
    package: String,
    lib_name: String,
    label: Option<String>,
    features: Vec<String>,
}

impl World {
    fn file_name(&self) -> String {
        match &self.label {
            Some(label) => format!("{}.{label}.txt", self.package),
            None => format!("{}.txt", self.package),
        }
    }
    fn display(&self) -> String {
        format!(
            "{} ({})",
            self.package,
            self.label.as_deref().unwrap_or("default")
        )
    }
}

/// Entry point with explicit arguments.
pub fn run_with_args(args: &[String]) -> i32 {
    let options = match parse_args(args) {
        Ok(Some(options)) => options,
        Ok(None) => return 0,
        Err(error) => {
            eprintln!("[api-baseline] {error}");
            print_help();
            return 2;
        }
    };
    let root = crate::walk::resolve_workspace_root();
    if !toolchain_installed(&options.toolchain) {
        eprintln!(
            "[api-baseline] SKIP: nightly toolchain absent (`{}` is not installed per `rustup toolchain list`); \
             rustdoc JSON needs it. Install with `rustup toolchain install nightly --profile minimal`. Exit {EXIT_SKIP} = skip.",
            options.toolchain
        );
        return EXIT_SKIP;
    }
    match run_inner(&root, &options) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("[api-baseline] tool error: {error}");
            2
        }
    }
}

/// Whether `rustup toolchain list` names `toolchain` (an exact name or the
/// name followed by `-<host triple>`). No rustup → absent.
pub fn toolchain_installed(toolchain: &str) -> bool {
    let Ok(output) = Command::new("rustup")
        .args(["toolchain", "list"])
        .env_remove("RUSTUP_TOOLCHAIN")
        .output()
    else {
        return false;
    };
    output.status.success() && toolchain_listed(&String::from_utf8_lossy(&output.stdout), toolchain)
}

fn toolchain_listed(listing: &str, toolchain: &str) -> bool {
    listing
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .any(|name| {
            name == toolchain
                || name
                    .strip_prefix(toolchain)
                    .and_then(|rest| rest.strip_prefix('-'))
                    .is_some_and(is_host_triple)
        })
}

/// `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`: an arch then two or
/// more parts (a dated toolchain's `2026-10-01-…` is not one).
fn is_host_triple(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() >= 3
        && parts[0].starts_with(|ch: char| ch.is_ascii_alphabetic())
        && parts.iter().all(|part| !part.is_empty())
}

/// The umbrella's feature worlds: `default`, and per row of [`EXTRA_WORLDS`]
/// default plus every feature of the row its manifest declares. The umbrella is
/// the only crate rendered (one package, one semver boundary).
fn worlds(root: &Path) -> Result<Vec<World>, String> {
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let member = roster
        .members
        .iter()
        .find(|member| member.name == UMBRELLA && member.published)
        .ok_or_else(|| format!("{UMBRELLA} is not a publishable workspace member"))?;
    let lib = member
        .targets
        .iter()
        .find(|target| {
            target["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "lib"))
        })
        .and_then(|target| target["name"].as_str())
        .ok_or_else(|| format!("{} has no library target", member.name))?
        .replace('-', "_");
    let declared = member
        .features
        .as_object()
        .ok_or("umbrella features are not a table")?;
    let mut out = vec![World {
        package: member.name.clone(),
        lib_name: lib.clone(),
        label: None,
        features: Vec::new(),
    }];
    for (label, features) in EXTRA_WORLDS {
        let present: Vec<String> = features
            .iter()
            .filter(|name| declared.contains_key(**name))
            .map(|name| name.to_string())
            .collect();
        for absent in features
            .iter()
            .filter(|name| !declared.contains_key(**name))
        {
            eprintln!(
                "[api-baseline] note: `{absent}` is not a feature of the {UMBRELLA} manifest; the {label} world uses default + {}",
                present.join(",")
            );
        }
        if present.is_empty() {
            return Err(format!(
                "none of {features:?} (the {label} world) is a feature of {UMBRELLA}"
            ));
        }
        out.push(World {
            package: member.name.clone(),
            lib_name: lib.clone(),
            label: Some((*label).into()),
            features: present,
        });
    }
    Ok(out)
}

fn run_inner(root: &Path, options: &Options) -> Result<i32, String> {
    let worlds = worlds(root)?;
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let target_dir = PathBuf::from(
        roster.metadata["target_directory"]
            .as_str()
            .ok_or("cargo metadata lacks target_directory")?,
    );
    let api_dir = root.join(API_DIR);
    let out_dir = if options.write {
        api_dir.clone()
    } else {
        let dir = std::env::temp_dir().join(format!("openapp-api-baseline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    };
    std::fs::create_dir_all(&out_dir).map_err(|error| format!("{}: {error}", out_dir.display()))?;
    eprintln!(
        "[api-baseline] {} {} world(s) with `{}` rustdoc JSON into {}",
        if options.write { "writing" } else { "checking" },
        worlds.len(),
        options.toolchain,
        target_dir.join("doc").display()
    );
    let total = Instant::now();
    let mut timings = Vec::new();
    let mut rendered = BTreeMap::new();
    for world in &worlds {
        let started = Instant::now();
        let (json, deps) = rustdoc_json(root, &target_dir, &options.toolchain, world)?;
        let text = render_world(&json, &deps, world)?;
        let seconds = started.elapsed().as_secs_f64();
        let lines = text.lines().filter(|line| !line.starts_with('#')).count();
        eprintln!(
            "[api-baseline] {:<44} {:>6} lines  {:>7.1}s",
            world.display(),
            lines,
            seconds
        );
        timings.push((world.display(), lines, seconds));
        let path = out_dir.join(world.file_name());
        std::fs::write(&path, &text).map_err(|error| format!("{}: {error}", path.display()))?;
        rendered.insert(world.file_name(), text);
    }
    eprintln!(
        "[api-baseline] total {:.1}s for {} world(s)",
        total.elapsed().as_secs_f64(),
        timings.len()
    );
    if options.write {
        eprintln!(
            "[api-baseline] wrote {} baseline(s) under {}/",
            rendered.len(),
            API_DIR
        );
        return Ok(0);
    }
    let mut findings = 0usize;
    let mut summary = Summary::default();
    for (name, text) in &rendered {
        let path = api_dir.join(name);
        let old = match std::fs::read_to_string(&path) {
            Ok(old) => old,
            Err(_) => {
                println!("[api-baseline] FINDING: no baseline {API_DIR}/{name}; run `cargo xtask api-baseline --write`");
                findings += 1;
                continue;
            }
        };
        if old != *text {
            findings += 1;
            let (diff, counts) = unified_diff(&format!("{API_DIR}/{name}"), &old, text);
            print!("{diff}");
            println!("[api-baseline] FINDING: {API_DIR}/{name}: {counts}");
            summary.add(&counts);
        }
    }
    let expected: BTreeSet<String> = worlds.iter().map(World::file_name).collect();
    if let Ok(entries) = std::fs::read_dir(&api_dir) {
        let mut stale: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".txt") && !expected.contains(name))
            .collect();
        stale.sort();
        for name in stale {
            println!("[api-baseline] FINDING: stale baseline {API_DIR}/{name}: no umbrella world renders it (the umbrella is the one semver boundary)");
            findings += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&out_dir);
    if findings == 0 {
        eprintln!(
            "[api-baseline] PASS: {} baseline(s) byte-identical",
            rendered.len()
        );
        Ok(0)
    } else {
        println!("[api-baseline] FAIL: {findings} finding(s); totals {summary}");
        println!(
            "[api-baseline] an intentional surface change is recorded with `cargo xtask api-baseline --write`; the diff is the review artefact"
        );
        Ok(1)
    }
}

/// rustdoc JSON of ONE crate of the workspace at `root` (default features plus
/// `features`; never `--all-features`), copied to `out`. Built inside that
/// workspace, so its `[patch]` table and `Cargo.lock` apply; `target` overrides
/// the workspace's target directory. Shared with `cargo xtask semver-checks`,
/// which feeds such documents to cargo-semver-checks for the current tree and
/// for a worktree at the tag.
pub(crate) fn single_crate_json(
    root: &Path,
    target: Option<&Path>,
    toolchain: &str,
    package: &str,
    features: &[String],
    out: &Path,
) -> Result<(), String> {
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let target_dir = match target {
        Some(target) => target.to_path_buf(),
        None => PathBuf::from(
            roster.metadata["target_directory"]
                .as_str()
                .ok_or("cargo metadata lacks target_directory")?,
        ),
    };
    let member = roster
        .members
        .iter()
        .find(|member| member.name == package)
        .ok_or_else(|| format!("{package}: not a workspace member"))?;
    let lib = member
        .targets
        .iter()
        .find(|target| {
            target["kind"].as_array().is_some_and(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind == "lib" || kind == "proc-macro")
            })
        })
        .and_then(|target| target["name"].as_str())
        .ok_or_else(|| format!("{package}: no library target"))?
        .replace('-', "_");
    let json = target_dir.join("doc").join(format!("{lib}.json"));
    let _ = std::fs::remove_file(&json);
    let mut command = Command::new("rustup");
    command.current_dir(root).args([
        "run", toolchain, "cargo", "rustdoc", "--quiet", "-p", package, "--lib",
    ]);
    if !features.is_empty() {
        command.args(["--features", &features.join(",")]);
    }
    command.args([
        "--",
        "-Z",
        "unstable-options",
        "--output-format",
        "json",
        "--cfg",
        "docsrs",
    ]);
    for key in [
        "RUSTUP_TOOLCHAIN",
        "RUSTC",
        "RUSTDOC",
        "CARGO",
        "RUSTC_WORKSPACE_WRAPPER",
    ] {
        command.env_remove(key);
    }
    if let Some(target) = target {
        command.env("CARGO_TARGET_DIR", target);
    }
    let output = command
        .output()
        .map_err(|error| format!("rustup run {toolchain} cargo rustdoc: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| !line.contains("cargo:rerun-if-"))
            .collect();
        return Err(format!(
            "rustdoc JSON for {package} in {} failed:\n{}",
            root.display(),
            lines[lines.len().saturating_sub(40)..].join("\n")
        ));
    }
    std::fs::copy(&json, out)
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", json.display()))
}

/// The rustdoc JSON of one world: the crate's own document and, for the
/// umbrella, its workspace dependencies' documents in the same feature world.
fn rustdoc_json(
    root: &Path,
    target_dir: &Path,
    toolchain: &str,
    world: &World,
) -> Result<(Value, Vec<Value>), String> {
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let lib_of = |package: &str| -> Option<String> {
        let member = roster
            .members
            .iter()
            .find(|member| member.name == package)?;
        let lib = member.targets.iter().find(|target| {
            target["kind"].as_array().is_some_and(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind == "lib" || kind == "proc-macro")
            })
        })?;
        Some(lib["name"].as_str()?.replace('-', "_"))
    };
    let mut command = Command::new("rustup");
    command.current_dir(root);
    // The parent `cargo run` pins its own toolchain and tool paths for children.
    for key in [
        "RUSTUP_TOOLCHAIN",
        "RUSTC",
        "RUSTDOC",
        "CARGO",
        "RUSTC_WORKSPACE_WRAPPER",
    ] {
        command.env_remove(key);
    }
    let json_flags = [
        "-Z",
        "unstable-options",
        "--output-format",
        "json",
        "--cfg",
        "docsrs",
    ];
    let mut packages = vec![(world.package.clone(), world.lib_name.clone())];
    if world.package == UMBRELLA {
        // rustdoc JSON does not inline a cross-crate re-export, so the umbrella is
        // rendered from its own document plus every workspace crate in its normal
        // dependency closure, documented in ONE `cargo doc --no-deps`. Selecting a
        // package with `-p` switches its default features on, and a plain
        // `--features` name reaches every selected package that declares it
        // (`openapp/<feature>` does not select member features here), so
        // `umbrella_closure` proves both add nothing the umbrella world does not
        // already resolve: each document carries exactly the umbrella's features.
        for package in umbrella_closure(root, toolchain, world)? {
            let lib = lib_of(&package).ok_or_else(|| format!("{package}: no library target"))?;
            packages.push((package, lib));
        }
        command.args([
            "run",
            toolchain,
            "cargo",
            "doc",
            "--quiet",
            "--no-deps",
            "--lib",
        ]);
        if !world.features.is_empty() {
            command.args(["--features", &world.features.join(",")]);
        }
        for (package, _) in &packages {
            command.args(["-p", package]);
        }
        let mut rustdocflags = std::env::var("RUSTDOCFLAGS").unwrap_or_default();
        rustdocflags.push(' ');
        rustdocflags.push_str(&json_flags.join(" "));
        command.env("RUSTDOCFLAGS", rustdocflags.trim());
    } else {
        command.args([
            "run",
            toolchain,
            "cargo",
            "rustdoc",
            "--quiet",
            "-p",
            &world.package,
            "--lib",
        ]);
        command.arg("--").args(json_flags);
    }
    for (_, lib) in &packages {
        let _ = std::fs::remove_file(target_dir.join("doc").join(format!("{lib}.json")));
    }
    let output = command
        .output()
        .map_err(|error| format!("rustup run {toolchain} cargo: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| !line.contains("cargo:rerun-if-"))
            .collect();
        return Err(format!(
            "rustdoc JSON for {} failed ({}); last lines:\n{}",
            world.display(),
            output.status,
            lines[lines.len().saturating_sub(40)..].join("\n")
        ));
    }
    let mut documents = Vec::new();
    for (_, lib) in &packages {
        let path = target_dir.join("doc").join(format!("{lib}.json"));
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        documents.push(
            serde_json::from_slice::<Value>(&bytes)
                .map_err(|error| format!("{}: {error}", path.display()))?,
        );
    }
    let main = documents.remove(0);
    Ok((main, documents))
}

/// The workspace crates in the umbrella's normal dependency closure for one
/// world (`cargo tree -e normal`, host target), the umbrella itself excluded —
/// after proving that documenting them together adds no feature: every
/// feature reachable from a crate's `default`, and every requested world
/// feature it declares, is already resolved for it in the umbrella world.
fn umbrella_closure(root: &Path, toolchain: &str, world: &World) -> Result<Vec<String>, String> {
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let mut command = Command::new("rustup");
    command.current_dir(root).args([
        "run", toolchain, "cargo", "tree", "--quiet", "-p", UMBRELLA, "-e", "normal",
    ]);
    if !world.features.is_empty() {
        command.args(["--features", &world.features.join(",")]);
    }
    command.args(["--prefix", "none", "-f", "{p}|{f}"]);
    for key in ["RUSTUP_TOOLCHAIN", "RUSTC", "RUSTDOC", "CARGO"] {
        command.env_remove(key);
    }
    let output = command
        .output()
        .map_err(|error| format!("cargo tree: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo tree -p {UMBRELLA}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut resolved: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let (package, features) = line.split_once('|').unwrap_or((line, ""));
        let Some(name) = package.split_whitespace().next() else {
            continue;
        };
        if name == UMBRELLA || !roster.members.iter().any(|member| member.name == name) {
            continue;
        }
        let entry = resolved.entry(name.to_string()).or_default();
        entry.extend(
            features
                .split(',')
                .map(|feature| feature.trim_end_matches(" (*)").trim().to_string())
                .filter(|f| !f.is_empty()),
        );
    }
    for (name, features) in &resolved {
        let member = roster
            .members
            .iter()
            .find(|member| &member.name == name)
            .expect("closure member");
        let declared = member
            .features
            .as_object()
            .ok_or_else(|| format!("{name}: features are not a table"))?;
        let mut implied = BTreeSet::new();
        let mut stack: Vec<String> = vec!["default".into()];
        stack.extend(
            world
                .features
                .iter()
                .filter(|feature| declared.contains_key(*feature))
                .cloned(),
        );
        while let Some(feature) = stack.pop() {
            if feature.contains('/')
                || feature.starts_with("dep:")
                || !implied.insert(feature.clone())
            {
                continue;
            }
            stack.extend(
                declared
                    .get(&feature)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string),
            );
        }
        implied.remove("default");
        let leaked: Vec<&String> = implied
            .iter()
            .filter(|feature| declared.contains_key(*feature) && !features.contains(*feature))
            .collect();
        if !leaked.is_empty() {
            return Err(format!(
                "documenting {name} beside {UMBRELLA} would switch on {leaked:?}, which the {} world does not resolve for it; \
                 the composed umbrella rendering would be inexact",
                world.label.as_deref().unwrap_or("default")
            ));
        }
    }
    Ok(resolved.into_keys().collect())
}

fn render_world(json: &Value, deps: &[Value], world: &World) -> Result<String, String> {
    let lines = render_corpus(json, deps)?;
    let mut text = format!(
        "# public API of `{}`, rendered from rustdoc JSON by `cargo xtask api-baseline`\n",
        world.package
    );
    let features = if world.features.is_empty() {
        "default".to_string()
    } else {
        format!("default,{}", world.features.join(","))
    };
    text.push_str(&format!(
        "# world: {} (features: {features})\n",
        world.label.as_deref().unwrap_or("default")
    ));
    text.push_str("# regenerate after an intentional change: cargo xtask api-baseline --write\n");
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    Ok(text)
}

// ───────────────────────────── rendering ─────────────────────────────

fn id_key(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// The single key of a tagged rustdoc enum object (`{"struct": {…}}`), or the
/// string itself for a unit variant (`"plain"`).
fn tag(value: &Value) -> (&str, &Value) {
    match value {
        Value::Object(map) if map.len() == 1 => {
            let (key, inner) = map.iter().next().expect("one entry");
            (key.as_str(), inner)
        }
        Value::String(text) => (text.as_str(), &Value::Null),
        _ => ("", &Value::Null),
    }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One rustdoc JSON document of the corpus.
struct Doc<'a> {
    index: &'a serde_json::Map<String, Value>,
    paths: &'a serde_json::Map<String, Value>,
    /// Identity (`kind path`) → local id, for the crate's own items.
    local: HashMap<String, String>,
}

impl<'a> Doc<'a> {
    fn new(json: &'a Value) -> Result<(Self, String, String), String> {
        let index = json["index"]
            .as_object()
            .ok_or("rustdoc JSON lacks `index`")?;
        let paths = json["paths"]
            .as_object()
            .ok_or("rustdoc JSON lacks `paths`")?;
        let root_id = id_key(&json["root"]).ok_or("rustdoc JSON lacks `root`")?;
        let root = index
            .get(&root_id)
            .ok_or("root module missing from index")?;
        let crate_name = root["name"]
            .as_str()
            .ok_or("root module has no name")?
            .to_string();
        let mut local = HashMap::new();
        for (id, entry) in paths {
            if entry["crate_id"] == 0 && index.contains_key(id) {
                if let Some(identity) = identity_of(entry) {
                    local.entry(identity).or_insert_with(|| id.clone());
                }
            }
        }
        Ok((
            Doc {
                index,
                paths,
                local,
            },
            crate_name,
            root_id,
        ))
    }
}

/// `kind path` of a `paths` entry: the cross-document identity of an item
/// (the kind keeps the type and value namespaces apart).
fn identity_of(entry: &Value) -> Option<String> {
    let parts: Vec<&str> = entry["path"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let kind = entry["kind"].as_str().unwrap_or("item");
    (!parts.is_empty()).then(|| format!("{kind} {}", parts.join("::")))
}

struct Renderer<'a> {
    docs: Vec<Doc<'a>>,
    /// Crate (library) name → document.
    by_crate: HashMap<String, usize>,
    /// Item identity → its primary public path.
    primary: HashMap<String, String>,
    /// Every (public path, document, item id) found by the walk.
    entries: BTreeSet<(String, usize, String)>,
    /// External crate → the public path the surface re-exports it at
    /// (`serde` → `openapp::serde`).
    crate_reexports: HashMap<String, String>,
    /// Identities of the surface's types and traits (rendered at a primary path).
    surface_types: BTreeSet<String>,
    surface_traits: BTreeSet<String>,
    lines: BTreeSet<String>,
}

/// Render the public API of one rustdoc JSON document as sorted lines.
pub fn render(json: &Value) -> Result<Vec<String>, String> {
    render_corpus(json, &[])
}

/// Render the public API of `main`, resolving its re-exports of items from
/// other crates through `deps` (rustdoc JSON of those crates, built in the same
/// feature world). rustdoc JSON does not inline a cross-crate re-export; without
/// the dependency documents such an item is one `re-export <source>` line.
pub fn render_corpus(main: &Value, deps: &[Value]) -> Result<Vec<String>, String> {
    let mut docs = Vec::new();
    let mut by_crate = HashMap::new();
    let (doc, crate_name, root_id) = Doc::new(main)?;
    docs.push(doc);
    by_crate.insert(crate_name.clone(), 0);
    for dep in deps {
        let (doc, name, _) = Doc::new(dep)?;
        by_crate.entry(name).or_insert(docs.len());
        docs.push(doc);
    }
    let mut renderer = Renderer {
        docs,
        by_crate,
        primary: HashMap::new(),
        entries: BTreeSet::new(),
        crate_reexports: HashMap::new(),
        surface_types: BTreeSet::new(),
        surface_traits: BTreeSet::new(),
        lines: BTreeSet::new(),
    };
    // The crate root is itself a public path: an empty crate renders one line,
    // so an item-less baseline can only mean a broken or truncated file.
    let root_flags = flags(&renderer.docs[0].index[&root_id]);
    renderer
        .lines
        .insert(format!("{crate_name}: crate{root_flags}"));
    renderer.walk(0, &root_id, &crate_name, &mut Vec::new());
    for (path, doc, id) in &renderer.entries {
        let identity = renderer.identity(*doc, id);
        let better = match renderer.primary.get(&identity) {
            None => true,
            Some(current) => (segments(path), path) < (segments(current), current),
        };
        if better {
            renderer.primary.insert(identity, path.clone());
        }
    }
    let entries: Vec<(String, usize, String)> = renderer.entries.iter().cloned().collect();
    for (path, doc, id) in &entries {
        let identity = renderer.identity(*doc, id);
        if renderer.primary.get(&identity) == Some(path) {
            match tag(&renderer.docs[*doc].index[id]["inner"]).0 {
                "struct" | "enum" | "union" => renderer.surface_types.insert(identity),
                "trait" => renderer.surface_traits.insert(identity),
                _ => false,
            };
        }
    }
    let mut rendered = BTreeSet::new();
    for (path, doc, id) in &entries {
        let identity = renderer.identity(*doc, id);
        let primary = renderer.primary[&identity].clone();
        if primary == *path {
            if rendered.insert(identity) {
                renderer.item(*doc, id, path);
            }
        } else {
            renderer
                .lines
                .insert(format!("{path}: re-export of {primary}"));
        }
    }
    renderer.trait_impls();
    let mut lines: Vec<String> = renderer
        .lines
        .into_iter()
        .map(|line| squash(&line))
        .collect();
    lines.sort();
    lines.dedup();
    Ok(lines)
}

/// Crates whose whole public surface another crate re-exports at the same
/// paths: rustdoc records the defining crate (`serde_core::Serialize`), while
/// an app names the item through the facade (`serde::Serialize`).
const FACADE_CRATES: &[(&str, &str)] = &[("serde_core", "serde")];

/// A standard-library item as `module::Name` (`option::Option`, `io::Error`,
/// `fmt::Result`, `sync::Mutex`). rustdoc records the DEFINITION path of an
/// external item, and std's internal layout moves between nightlies (an item
/// changes crate — `std::io::Error` is `core::io::error::Error` on a 2026
/// nightly — or gains private modules — `std::sync::poison::mutex::Mutex`,
/// `alloc::rcs::arc::Arc`). The top-level public module plus the name is
/// stable across those moves and still tells `fmt::Result` from `io::Result`.
fn std_public(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split("::").collect();
    if parts.len() < 3 || !matches!(parts[0], "core" | "alloc" | "std") {
        return None;
    }
    let module = match (parts[1], parts[2]) {
        ("rcs", "arc") => "sync",
        ("rcs", other) => other,
        (module, _) => module,
    };
    Some(format!("{module}::{}", parts[parts.len() - 1]))
}

fn segments(path: &str) -> usize {
    path.matches("::").count()
}

fn non_exhaustive(item: &Value) -> bool {
    item["attrs"].as_array().is_some_and(|attrs| {
        attrs.iter().any(|attr| match attr {
            Value::String(text) => text.contains("non_exhaustive"),
            other => other.to_string().contains("non_exhaustive"),
        })
    })
}

/// The `#[doc(cfg(…))]` annotations of an item (present in rustdoc JSON when
/// the crate writes `cfg_attr(docsrs, doc(cfg(…)))`; the run passes
/// `--cfg docsrs`), as `cfg(…)` strings.
fn doc_cfgs(item: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for attr in item["attrs"].as_array().into_iter().flatten() {
        let text = match attr {
            Value::String(text) => text.clone(),
            other => tag(other).1.as_str().unwrap_or_default().to_string(),
        };
        let squashed = squash(&text);
        if let Some(start) = squashed.find("doc(cfg(") {
            let body = &squashed[start + 4..];
            let mut depth = 0usize;
            for (offset, ch) in body.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            out.push(body[..=offset].to_string());
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// ` [non_exhaustive]`, ` [deprecated]`, ` [cfg(…)]` as they apply.
fn flags(item: &Value) -> String {
    let mut flags = String::new();
    if non_exhaustive(item) {
        flags.push_str(" [non_exhaustive]");
    }
    if !item["deprecation"].is_null() {
        flags.push_str(" [deprecated]");
    }
    for cfg in doc_cfgs(item) {
        flags.push_str(&format!(" [{cfg}]"));
    }
    flags
}

fn trait_name(inner: &Value) -> Option<&str> {
    inner["trait"]["path"]
        .as_str()
        .map(|path| path.rsplit("::").next().unwrap_or(path))
}

impl Renderer<'_> {
    /// The cross-document identity of an item: `kind canonical-path` when
    /// rustdoc records a path for it, else a document-local key.
    fn identity(&self, doc: usize, id: &str) -> String {
        self.docs[doc]
            .paths
            .get(id)
            .and_then(identity_of)
            .unwrap_or_else(|| format!("#{doc}:{id}"))
    }

    fn canonical(&self, doc: usize, id: Option<&str>) -> Option<String> {
        let entry = self.docs[doc].paths.get(id?)?;
        let parts: Vec<&str> = entry["path"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        (!parts.is_empty()).then(|| parts.join("::"))
    }

    /// An external item's path through the surface's re-export of its crate:
    /// `serde_core::de::DeserializeOwned` reads `openapp::serde::de::DeserializeOwned`
    /// when the umbrella re-exports `serde` — the path an app writes.
    fn through_crate_reexport(&self, path: &str) -> Option<String> {
        let (krate, rest) = path.split_once("::")?;
        let facade = FACADE_CRATES
            .iter()
            .find(|(inner, _)| *inner == krate)
            .map_or(krate, |(_, facade)| *facade);
        self.crate_reexports
            .get(facade)
            .map(|reexport| format!("{reexport}::{rest}"))
    }

    fn canonical_suffix(&self, doc: usize, id: Option<&str>) -> String {
        self.canonical(doc, id)
            .map(|path| format!(" (canonical {path})"))
            .unwrap_or_default()
    }

    /// The (document, id) an id of `doc` names: itself when `doc` holds it,
    /// else the defining crate's own item when that crate is in the corpus.
    fn resolve(&self, doc: usize, id: &str) -> Option<(usize, String)> {
        if self.docs[doc].index.contains_key(id) {
            return Some((doc, id.to_string()));
        }
        let entry = self.docs[doc].paths.get(id)?;
        let krate = entry["path"].as_array()?.first()?.as_str()?;
        let target = *self.by_crate.get(krate)?;
        let local = self.docs[target].local.get(&identity_of(entry)?)?;
        Some((target, local.clone()))
    }

    fn walk(
        &mut self,
        doc: usize,
        module_id: &str,
        prefix: &str,
        stack: &mut Vec<(usize, String)>,
    ) {
        let key = (doc, module_id.to_string());
        if stack.contains(&key) || stack.len() > 32 {
            return;
        }
        let Some(module) = self.docs[doc].index.get(module_id) else {
            return;
        };
        let items: Vec<String> = module["inner"]["module"]["items"]
            .as_array()
            .map(|items| items.iter().filter_map(id_key).collect())
            .unwrap_or_default();
        stack.push(key);
        for id in items {
            let Some(item) = self.docs[doc].index.get(&id) else {
                continue;
            };
            if item["visibility"] != "public" {
                continue;
            }
            let (kind, inner) = tag(&item["inner"]);
            match kind {
                "use" => {
                    let inner = inner.clone();
                    self.walk_use(doc, &inner, prefix, stack);
                }
                "impl" => {}
                _ => {
                    let Some(name) = item["name"].as_str() else {
                        continue;
                    };
                    let path = format!("{prefix}::{name}");
                    self.entries.insert((path.clone(), doc, id.clone()));
                    if kind == "module" {
                        self.walk(doc, &id, &path, stack);
                    }
                }
            }
        }
        stack.pop();
    }

    fn walk_use(
        &mut self,
        doc: usize,
        use_item: &Value,
        prefix: &str,
        stack: &mut Vec<(usize, String)>,
    ) {
        let source = use_item["source"].as_str().unwrap_or_default();
        let target = id_key(&use_item["id"]);
        let resolved = target.as_deref().and_then(|id| self.resolve(doc, id));
        let kind_of = |this: &Self, (d, id): &(usize, String)| {
            tag(&this.docs[*d].index[id]["inner"]).0.to_string()
        };
        if use_item["is_glob"] == true {
            match resolved {
                Some(found) if kind_of(self, &found) == "module" => {
                    self.walk(found.0, &found.1, prefix, stack)
                }
                Some((d, id)) if kind_of(self, &(d, id.clone())) == "enum" => {
                    let variants: Vec<String> = self.docs[d].index[&id]["inner"]["enum"]
                        ["variants"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(id_key)
                        .collect();
                    for variant in variants {
                        if let Some(name) = self.docs[d]
                            .index
                            .get(&variant)
                            .and_then(|variant| variant["name"].as_str())
                        {
                            self.entries
                                .insert((format!("{prefix}::{name}"), d, variant.clone()));
                        }
                    }
                }
                _ => {
                    let suffix = self.canonical_suffix(doc, target.as_deref());
                    self.lines
                        .insert(format!("{prefix}::*: re-export {source}::*{suffix}"));
                }
            }
            return;
        }
        let name = use_item["name"].as_str().unwrap_or_default();
        let path = format!("{prefix}::{name}");
        match resolved {
            Some(found) => {
                let module = kind_of(self, &found) == "module";
                self.entries
                    .insert((path.clone(), found.0, found.1.clone()));
                if module {
                    self.walk(found.0, &found.1, &path, stack);
                }
            }
            None => {
                let canonical = self.canonical(doc, target.as_deref());
                if let Some(krate) = canonical
                    .as_deref()
                    .filter(|canonical| !canonical.contains("::"))
                {
                    self.crate_reexports
                        .entry(krate.to_string())
                        .or_insert_with(|| path.clone());
                }
                let suffix = canonical
                    .map(|canonical| format!(" (canonical {canonical})"))
                    .unwrap_or_default();
                self.lines
                    .insert(format!("{path}: re-export {source}{suffix}"));
            }
        }
    }

    /// The path to print for a referenced item: its primary public path, else
    /// its canonical path, else what the source wrote.
    fn name_of(&self, doc: usize, id: Option<String>, written: &str) -> String {
        if let Some(id) = id.as_deref() {
            if let Some(path) = self.primary.get(&self.identity(doc, id)) {
                return path.clone();
            }
            if let Some(path) = self.canonical(doc, Some(id)) {
                return std_public(&path)
                    .or_else(|| self.through_crate_reexport(&path))
                    .unwrap_or(path);
            }
        }
        written.to_string()
    }

    fn item(&mut self, doc: usize, id: &str, path: &str) {
        let item = &self.docs[doc].index[id];
        let (kind, inner) = tag(&item["inner"]);
        let canonical = self
            .canonical(doc, Some(id))
            .filter(|canonical| canonical != path);
        let canon = canonical
            .map(|canonical| format!(" (canonical {canonical})"))
            .unwrap_or_default();
        let flags = flags(item);
        match kind {
            "module" => {
                self.lines.insert(format!("{path}: mod{flags}{canon}"));
            }
            "struct" | "union" => {
                let generics = self.generics(doc, &inner["generics"]);
                let shape = if kind == "union" {
                    self.fields(doc, path, &inner["fields"]);
                    if inner["has_stripped_fields"] == true {
                        "{ .. } [private fields]".to_string()
                    } else {
                        "{ }".to_string()
                    }
                } else {
                    let (shape, shape_inner) = tag(&inner["kind"]);
                    match shape {
                        "unit" => ";".to_string(),
                        "tuple" => {
                            let mut parts = Vec::new();
                            let mut stripped = false;
                            for (position, field) in
                                shape_inner.as_array().into_iter().flatten().enumerate()
                            {
                                match id_key(field)
                                    .and_then(|field| self.docs[doc].index.get(&field))
                                {
                                    Some(field) => {
                                        let ty = self.ty(doc, &field["inner"]["struct_field"]);
                                        self.lines
                                            .insert(format!("{path}::{position}: field {ty}"));
                                        parts.push(ty);
                                    }
                                    None => {
                                        stripped = true;
                                        parts.push("_".into());
                                    }
                                }
                            }
                            format!(
                                "({}){}",
                                parts.join(", "),
                                if stripped { " [private fields]" } else { "" }
                            )
                        }
                        _ => {
                            self.fields(doc, path, &shape_inner["fields"]);
                            if shape_inner["has_stripped_fields"] == true {
                                "{ .. } [private fields]".into()
                            } else {
                                "{ }".into()
                            }
                        }
                    }
                };
                let where_clause = self.where_clause(doc, &inner["generics"]);
                self.lines.insert(format!(
                    "{path}: {kind}{generics} {shape}{where_clause}{flags}{canon}"
                ));
                self.impls(doc, path, &inner["impls"]);
            }
            "enum" => {
                let generics = self.generics(doc, &inner["generics"]);
                let where_clause = self.where_clause(doc, &inner["generics"]);
                let stripped = if inner["has_stripped_variants"] == true {
                    " [private variants]"
                } else {
                    ""
                };
                self.lines.insert(format!(
                    "{path}: enum{generics}{where_clause}{stripped}{flags}{canon}"
                ));
                for variant in inner["variants"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(id_key)
                {
                    if let Some(variant_item) = self.docs[doc].index.get(&variant) {
                        let name = variant_item["name"].as_str().unwrap_or("?");
                        self.variant(doc, &format!("{path}::{name}"), variant_item);
                    }
                }
                self.impls(doc, path, &inner["impls"]);
            }
            "variant" => self.variant(doc, path, item),
            "function" => {
                let line = self.function(doc, inner);
                self.lines.insert(format!("{path}: {line}{flags}{canon}"));
            }
            "trait" => self.trait_item(doc, path, inner, &flags, &canon),
            "trait_alias" => {
                let generics = self.generics(doc, &inner["generics"]);
                let bounds = self.bounds(doc, &inner["params"]);
                self.lines.insert(format!(
                    "{path}: trait-alias{generics} = {bounds}{flags}{canon}"
                ));
            }
            "type_alias" => {
                let generics = self.generics(doc, &inner["generics"]);
                let where_clause = self.where_clause(doc, &inner["generics"]);
                let ty = self.ty(doc, &inner["type"]);
                self.lines.insert(format!(
                    "{path}: type{generics} = {ty}{where_clause}{flags}{canon}"
                ));
            }
            "constant" => {
                let ty = self.ty(doc, &inner["type"]);
                let value = inner["const"]["expr"].as_str().unwrap_or("_");
                self.lines
                    .insert(format!("{path}: const {ty} = {value}{flags}{canon}"));
            }
            "static" => {
                let ty = self.ty(doc, &inner["type"]);
                let mutable = if inner["is_mutable"] == true {
                    "mut "
                } else {
                    ""
                };
                let unsafe_ = if inner["is_unsafe"] == true {
                    "unsafe "
                } else {
                    ""
                };
                self.lines.insert(format!(
                    "{path}: {unsafe_}static {mutable}{ty}{flags}{canon}"
                ));
            }
            "macro" => {
                let text = inner.as_str().unwrap_or_default();
                self.lines
                    .insert(format!("{path}: macro {text}{flags}{canon}"));
            }
            "proc_macro" => {
                let macro_kind = inner["kind"].as_str().unwrap_or("?");
                let helpers: Vec<&str> = inner["helpers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let helpers = if helpers.is_empty() {
                    String::new()
                } else {
                    format!(" [helpers: {}]", helpers.join(", "))
                };
                self.lines.insert(format!(
                    "{path}: proc-macro {macro_kind}{helpers}{flags}{canon}"
                ));
            }
            "extern_crate" => {
                let name = inner["name"].as_str().unwrap_or("?");
                self.lines
                    .insert(format!("{path}: extern-crate {name}{flags}"));
            }
            other => {
                self.lines.insert(format!("{path}: {other}{flags}{canon}"));
            }
        }
    }

    fn fields(&mut self, doc: usize, path: &str, fields: &Value) {
        for field in fields.as_array().into_iter().flatten().filter_map(id_key) {
            if let Some(field) = self.docs[doc].index.get(&field) {
                let name = field["name"].as_str().unwrap_or("?");
                let ty = self.ty(doc, &field["inner"]["struct_field"]);
                let flags = flags(field);
                self.lines
                    .insert(format!("{path}::{name}: field {ty}{flags}"));
            }
        }
    }

    fn variant(&mut self, doc: usize, path: &str, item: &Value) {
        let inner = &item["inner"]["variant"];
        let (shape, shape_inner) = tag(&inner["kind"]);
        let field = |this: &Self, field: &Value| {
            id_key(field).and_then(|field| this.docs[doc].index.get(&field))
        };
        let body = match shape {
            "tuple" => {
                let parts: Vec<String> = shape_inner
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| match field(self, id) {
                        Some(field) => self.ty(doc, &field["inner"]["struct_field"]),
                        None => "_".into(),
                    })
                    .collect();
                format!("({})", parts.join(", "))
            }
            "struct" => {
                let mut parts: Vec<String> = shape_inner["fields"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| field(self, id))
                    .map(|field| {
                        format!(
                            "{}: {}",
                            field["name"].as_str().unwrap_or("?"),
                            self.ty(doc, &field["inner"]["struct_field"])
                        )
                    })
                    .collect();
                if shape_inner["has_stripped_fields"] == true {
                    parts.push("..".into());
                }
                format!("{{ {} }}", parts.join(", "))
            }
            _ => String::new(),
        };
        let discriminant = inner["discriminant"]["expr"]
            .as_str()
            .map(|expr| format!(" = {expr}"))
            .unwrap_or_default();
        let flags = flags(item);
        self.lines.insert(format!(
            "{path}: variant{}{body}{discriminant}{flags}",
            if body.is_empty() { "" } else { " " }
        ));
    }

    fn function(&self, doc: usize, inner: &Value) -> String {
        let header = &inner["header"];
        let mut qualifiers = String::new();
        if header["is_const"] == true {
            qualifiers.push_str("const ");
        }
        if header["is_async"] == true {
            qualifiers.push_str("async ");
        }
        if header["is_unsafe"] == true {
            qualifiers.push_str("unsafe ");
        }
        qualifiers.push_str(&abi(&header["abi"]));
        let generics = self.generics(doc, &inner["generics"]);
        let where_clause = self.where_clause(doc, &inner["generics"]);
        format!(
            "{qualifiers}fn{generics}{}{where_clause}",
            self.signature(doc, &inner["sig"])
        )
    }

    fn signature(&self, doc: usize, sig: &Value) -> String {
        let mut inputs = Vec::new();
        for input in sig["inputs"].as_array().into_iter().flatten() {
            let name = input[0].as_str().unwrap_or("_");
            let ty = &input[1];
            inputs.push(if name == "self" {
                self.self_param(doc, ty)
            } else {
                format!("{name}: {}", self.ty(doc, ty))
            });
        }
        if sig["is_c_variadic"] == true {
            inputs.push("...".into());
        }
        let output = if sig["output"].is_null() {
            String::new()
        } else {
            format!(" -> {}", self.ty(doc, &sig["output"]))
        };
        format!("({}){output}", inputs.join(", "))
    }

    fn self_param(&self, doc: usize, ty: &Value) -> String {
        let (kind, inner) = tag(ty);
        if kind == "generic" && inner == "Self" {
            return "self".into();
        }
        if kind == "borrowed_ref" && inner["type"] == serde_json::json!({"generic": "Self"}) {
            let lifetime = inner["lifetime"]
                .as_str()
                .map(|lifetime| format!("{lifetime} "))
                .unwrap_or_default();
            let mutable = if inner["is_mutable"] == true {
                "mut "
            } else {
                ""
            };
            return format!("&{lifetime}{mutable}self");
        }
        format!("self: {}", self.ty(doc, ty))
    }

    fn trait_item(&mut self, doc: usize, path: &str, inner: &Value, item_flags: &str, canon: &str) {
        let generics = self.generics(doc, &inner["generics"]);
        let bounds = self.bounds(doc, &inner["bounds"]);
        let bounds = if bounds.is_empty() {
            String::new()
        } else {
            format!(": {bounds}")
        };
        let where_clause = self.where_clause(doc, &inner["generics"]);
        let mut marks = String::new();
        if inner["is_unsafe"] == true {
            marks.push_str(" [unsafe]");
        }
        if inner["is_auto"] == true {
            marks.push_str(" [auto]");
        }
        match inner
            .get("is_dyn_compatible")
            .or_else(|| inner.get("is_object_safe"))
        {
            Some(Value::Bool(true)) => marks.push_str(" [dyn-compatible]"),
            Some(Value::Bool(false)) => marks.push_str(" [not dyn-compatible]"),
            _ => {}
        }
        self.lines.insert(format!(
            "{path}: trait{generics}{bounds}{where_clause}{marks}{item_flags}{canon}"
        ));
        for member in inner["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(id_key)
        {
            let Some(member) = self.docs[doc].index.get(&member) else {
                continue;
            };
            let name = member["name"].as_str().unwrap_or("?");
            let member_flags = flags(member);
            let (kind, member_inner) = tag(&member["inner"]);
            let line = match kind {
                "function" => {
                    let provided = if member_inner["has_body"] == true {
                        "provided"
                    } else {
                        "required"
                    };
                    format!("trait-fn {provided} {}", self.function(doc, member_inner))
                }
                "assoc_type" => {
                    let generics = self.generics(doc, &member_inner["generics"]);
                    let bounds = self.bounds(doc, &member_inner["bounds"]);
                    let bounds = if bounds.is_empty() {
                        String::new()
                    } else {
                        format!(": {bounds}")
                    };
                    let where_clause = self.where_clause(doc, &member_inner["generics"]);
                    let (state, default) = match member_inner.get("type").filter(|ty| !ty.is_null())
                    {
                        Some(ty) => ("provided", format!(" = {}", self.ty(doc, ty))),
                        None => ("required", String::new()),
                    };
                    format!("trait-type {state}{generics}{bounds}{default}{where_clause}")
                }
                "assoc_const" => {
                    let ty = self.ty(doc, &member_inner["type"]);
                    match member_inner.get("value").and_then(Value::as_str) {
                        Some(value) => format!("trait-const provided {ty} = {value}"),
                        None => format!("trait-const required {ty}"),
                    }
                }
                other => format!("trait-{other}"),
            };
            self.lines
                .insert(format!("{path}::{name}: {line}{member_flags}"));
        }
    }

    /// Inherent items and stable auto traits of a surface type (trait impls
    /// come from [`Self::trait_impls`], which also sees other crates' impls).
    fn impls(&mut self, doc: usize, path: &str, impls: &Value) {
        let mut auto = Vec::new();
        for implementation in impls.as_array().into_iter().flatten().filter_map(id_key) {
            let Some(item) = self.docs[doc].index.get(&implementation) else {
                continue;
            };
            let inner = &item["inner"]["impl"];
            if !inner["blanket_impl"].is_null() {
                continue;
            }
            if inner["is_synthetic"] == true {
                let name = trait_name(inner).unwrap_or("?");
                if !STABLE_AUTO_TRAITS.contains(&name) {
                    continue;
                }
                let negative = if inner["is_negative"] == true {
                    "!"
                } else {
                    ""
                };
                let where_clause = self.where_clause(doc, &inner["generics"]);
                auto.push(format!(
                    "{negative}{name}{}",
                    if where_clause.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", where_clause.trim())
                    }
                ));
                continue;
            }
            if !inner["trait"].is_null() {
                continue;
            }
            let header = self.impl_header(doc, inner);
            let generic = !inner["generics"]["params"]
                .as_array()
                .is_none_or(Vec::is_empty)
                || !inner["generics"]["where_predicates"]
                    .as_array()
                    .is_none_or(Vec::is_empty)
                || !tag(&inner["for"]).1["args"].is_null();
            let context = if generic {
                format!(" [in {header}]")
            } else {
                String::new()
            };
            for member in inner["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(id_key)
            {
                let Some(member) = self.docs[doc].index.get(&member) else {
                    continue;
                };
                if member["visibility"] != "public" {
                    continue;
                }
                let name = member["name"].as_str().unwrap_or("?");
                let member_flags = flags(member);
                let (kind, member_inner) = tag(&member["inner"]);
                let line = match kind {
                    "function" => self.function(doc, member_inner),
                    "assoc_const" => {
                        let ty = self.ty(doc, &member_inner["type"]);
                        let value = member_inner["value"].as_str().unwrap_or("_");
                        format!("const {ty} = {value}")
                    }
                    "assoc_type" => format!("type = {}", self.ty(doc, &member_inner["type"])),
                    other => other.to_string(),
                };
                self.lines
                    .insert(format!("{path}::{name}: {line}{context}{member_flags}"));
            }
        }
        if !auto.is_empty() {
            auto.sort();
            self.lines
                .insert(format!("{path}: auto-traits {}", auto.join(", ")));
        }
    }

    /// Every trait impl in the corpus (each document's own impls) whose self
    /// type is a surface type — listed under the type — or, failing that, whose
    /// trait is a surface trait — listed under the trait. Blanket instances,
    /// synthetic auto-trait impls and compiler-internal markers are left out.
    fn trait_impls(&mut self) {
        let mut found = Vec::new();
        for (doc, document) in self.docs.iter().enumerate() {
            for item in document.index.values() {
                let (kind, inner) = tag(&item["inner"]);
                if kind != "impl"
                    || item.get("crate_id").is_some_and(|krate| *krate != 0)
                    || inner["trait"].is_null()
                {
                    continue;
                }
                if inner["is_synthetic"] == true || !inner["blanket_impl"].is_null() {
                    continue;
                }
                if trait_name(inner).is_some_and(|name| COMPILER_MARKERS.contains(&name)) {
                    continue;
                }
                let (for_kind, for_inner) = tag(&inner["for"]);
                let self_type = (for_kind == "resolved_path")
                    .then(|| id_key(&for_inner["id"]))
                    .flatten()
                    .map(|id| self.identity(doc, &id))
                    .filter(|identity| self.surface_types.contains(identity));
                let owner = self_type.or_else(|| {
                    id_key(&inner["trait"]["id"])
                        .map(|id| self.identity(doc, &id))
                        .filter(|identity| self.surface_traits.contains(identity))
                });
                if let Some(owner) = owner {
                    found.push(format!(
                        "{}: {}",
                        self.primary[&owner],
                        self.impl_header(doc, inner)
                    ));
                }
            }
        }
        self.lines.extend(found);
    }

    fn impl_header(&self, doc: usize, inner: &Value) -> String {
        let unsafe_ = if inner["is_unsafe"] == true {
            "unsafe "
        } else {
            ""
        };
        let generics = self.generics(doc, &inner["generics"]);
        let where_clause = self.where_clause(doc, &inner["generics"]);
        let for_ty = self.ty(doc, &inner["for"]);
        if inner["trait"].is_null() {
            return format!("{unsafe_}impl{generics} {for_ty}{where_clause}");
        }
        let negative = if inner["is_negative"] == true {
            "!"
        } else {
            ""
        };
        let trait_path = self.path(doc, &inner["trait"]);
        format!("{unsafe_}impl{generics} {negative}{trait_path} for {for_ty}{where_clause}")
    }

    fn path(&self, doc: usize, path: &Value) -> String {
        let written = path["path"]
            .as_str()
            .or_else(|| path["name"].as_str())
            .unwrap_or("?");
        let base = self.name_of(doc, id_key(&path["id"]), written);
        format!("{base}{}", self.generic_args(doc, &path["args"]))
    }

    fn generic_args(&self, doc: usize, args: &Value) -> String {
        let (kind, inner) = tag(args);
        match kind {
            "angle_bracketed" => {
                let mut parts: Vec<String> = inner["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|arg| {
                        let (kind, value) = tag(arg);
                        match kind {
                            "lifetime" => value.as_str().unwrap_or("'_").to_string(),
                            "type" => self.ty(doc, value),
                            "const" => value["expr"].as_str().unwrap_or("_").to_string(),
                            _ => "_".into(),
                        }
                    })
                    .collect();
                for constraint in inner["constraints"].as_array().into_iter().flatten() {
                    let name = constraint["name"].as_str().unwrap_or("?");
                    let args = self.generic_args(doc, &constraint["args"]);
                    let (binding, value) = tag(&constraint["binding"]);
                    parts.push(match binding {
                        "equality" => {
                            let (term, term_value) = tag(value);
                            let rendered = if term == "type" {
                                self.ty(doc, term_value)
                            } else {
                                term_value["expr"].as_str().unwrap_or("_").to_string()
                            };
                            format!("{name}{args} = {rendered}")
                        }
                        _ => format!("{name}{args}: {}", self.bounds(doc, value)),
                    });
                }
                if parts.is_empty() {
                    String::new()
                } else {
                    format!("<{}>", parts.join(", "))
                }
            }
            "parenthesized" => {
                let inputs: Vec<String> = inner["inputs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|ty| self.ty(doc, ty))
                    .collect();
                let output = if inner["output"].is_null() {
                    String::new()
                } else {
                    format!(" -> {}", self.ty(doc, &inner["output"]))
                };
                format!("({}){output}", inputs.join(", "))
            }
            "return_type_notation" => "(..)".into(),
            _ => String::new(),
        }
    }

    fn ty(&self, doc: usize, ty: &Value) -> String {
        let (kind, inner) = tag(ty);
        match kind {
            "resolved_path" => self.path(doc, inner),
            "dyn_trait" => {
                let mut parts: Vec<String> = inner["traits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|poly| {
                        format!(
                            "{}{}",
                            self.hrtb(&poly["generic_params"]),
                            self.path(doc, &poly["trait"])
                        )
                    })
                    .collect();
                if let Some(lifetime) = inner["lifetime"].as_str() {
                    parts.push(lifetime.to_string());
                }
                format!("dyn {}", parts.join(" + "))
            }
            "generic" | "primitive" => inner.as_str().unwrap_or("?").to_string(),
            "function_pointer" => {
                let hrtb = self.hrtb(&inner["generic_params"]);
                let header = &inner["header"];
                let unsafe_ = if header["is_unsafe"] == true {
                    "unsafe "
                } else {
                    ""
                };
                format!(
                    "{hrtb}{unsafe_}{}fn{}",
                    abi(&header["abi"]),
                    self.signature(doc, &inner["sig"])
                )
            }
            "tuple" => {
                let parts: Vec<String> = inner
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|ty| self.ty(doc, ty))
                    .collect();
                if parts.len() == 1 {
                    format!("({},)", parts[0])
                } else {
                    format!("({})", parts.join(", "))
                }
            }
            "slice" => format!("[{}]", self.ty(doc, inner)),
            "array" => format!(
                "[{}; {}]",
                self.ty(doc, &inner["type"]),
                inner["len"].as_str().unwrap_or("_")
            ),
            "pat" => self.ty(doc, &inner["type"]),
            "impl_trait" => format!("impl {}", self.bounds(doc, inner)),
            "infer" => "_".into(),
            "raw_pointer" => format!(
                "*{} {}",
                if inner["is_mutable"] == true {
                    "mut"
                } else {
                    "const"
                },
                self.ty(doc, &inner["type"])
            ),
            "borrowed_ref" => {
                let lifetime = inner["lifetime"]
                    .as_str()
                    .map(|lifetime| format!("{lifetime} "))
                    .unwrap_or_default();
                let mutable = if inner["is_mutable"] == true {
                    "mut "
                } else {
                    ""
                };
                format!("&{lifetime}{mutable}{}", self.ty(doc, &inner["type"]))
            }
            "qualified_path" => {
                let name = inner["name"].as_str().unwrap_or("?");
                let args = self.generic_args(doc, &inner["args"]);
                let self_type = self.ty(doc, &inner["self_type"]);
                if inner["trait"].is_null() {
                    format!("{self_type}::{name}{args}")
                } else {
                    format!(
                        "<{self_type} as {}>::{name}{args}",
                        self.path(doc, &inner["trait"])
                    )
                }
            }
            "" => "?".into(),
            other => format!("<{other}>"),
        }
    }

    fn hrtb(&self, params: &Value) -> String {
        let names: Vec<String> = params
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|param| param["name"].as_str().map(str::to_string))
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!("for<{}> ", names.join(", "))
        }
    }

    fn bounds(&self, doc: usize, bounds: &Value) -> String {
        let parts: Vec<String> = bounds
            .as_array()
            .into_iter()
            .flatten()
            .map(|bound| {
                let (kind, inner) = tag(bound);
                match kind {
                    "trait_bound" => {
                        let modifier = match inner["modifier"].as_str() {
                            Some("maybe") => "?",
                            Some("maybe_const") => "~const ",
                            _ => "",
                        };
                        format!(
                            "{}{modifier}{}",
                            self.hrtb(&inner["generic_params"]),
                            self.path(doc, &inner["trait"])
                        )
                    }
                    "outlives" => inner.as_str().unwrap_or("'_").to_string(),
                    "use" => {
                        let names: Vec<String> = inner
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|arg| match arg {
                                Value::String(text) => text.clone(),
                                other => tag(other).1.as_str().unwrap_or("?").to_string(),
                            })
                            .collect();
                        format!("use<{}>", names.join(", "))
                    }
                    other => format!("<{other}>"),
                }
            })
            .collect();
        parts.join(" + ")
    }

    fn generics(&self, doc: usize, generics: &Value) -> String {
        let mut parts = Vec::new();
        for param in generics["params"].as_array().into_iter().flatten() {
            let name = param["name"].as_str().unwrap_or("?");
            let (kind, inner) = tag(&param["kind"]);
            match kind {
                "lifetime" => {
                    let outlives: Vec<&str> = inner["outlives"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    parts.push(if outlives.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name}: {}", outlives.join(" + "))
                    });
                }
                "type" => {
                    if inner["is_synthetic"] == true {
                        continue; // `impl Trait` in argument position, rendered in the signature
                    }
                    let bounds = self.bounds(doc, &inner["bounds"]);
                    let mut text = if bounds.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name}: {bounds}")
                    };
                    if !inner["default"].is_null() {
                        text.push_str(&format!(" = {}", self.ty(doc, &inner["default"])));
                    }
                    parts.push(text);
                }
                "const" => {
                    let mut text = format!("const {name}: {}", self.ty(doc, &inner["type"]));
                    if let Some(default) = inner["default"].as_str() {
                        text.push_str(&format!(" = {default}"));
                    }
                    parts.push(text);
                }
                other => parts.push(format!("<{other}> {name}")),
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("<{}>", parts.join(", "))
        }
    }

    fn where_clause(&self, doc: usize, generics: &Value) -> String {
        let parts: Vec<String> = generics["where_predicates"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|predicate| {
                let (kind, inner) = tag(predicate);
                match kind {
                    "bound_predicate" => format!(
                        "{}{}: {}",
                        self.hrtb(&inner["generic_params"]),
                        self.ty(doc, &inner["type"]),
                        self.bounds(doc, &inner["bounds"])
                    ),
                    "lifetime_predicate" => {
                        let outlives: Vec<&str> = inner["outlives"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .collect();
                        format!(
                            "{}: {}",
                            inner["lifetime"].as_str().unwrap_or("'_"),
                            outlives.join(" + ")
                        )
                    }
                    "eq_predicate" => {
                        let (term, value) = tag(&inner["rhs"]);
                        let rhs = if term == "type" {
                            self.ty(doc, value)
                        } else {
                            value["expr"].as_str().unwrap_or("_").to_string()
                        };
                        format!("{} = {rhs}", self.ty(doc, &inner["lhs"]))
                    }
                    other => format!("<{other}>"),
                }
            })
            .collect();
        if parts.is_empty() {
            String::new()
        } else {
            format!(" where {}", parts.join(", "))
        }
    }
}

fn abi(abi: &Value) -> String {
    match abi {
        Value::String(text) if text == "Rust" => String::new(),
        Value::String(text) => format!("extern \"{text}\" "),
        Value::Object(map) => match map.iter().next() {
            Some((name, inner)) => {
                let name = if name == "Other" {
                    inner.as_str().unwrap_or("?").to_string()
                } else {
                    name.to_lowercase()
                };
                let name = if name == "c" { "C".to_string() } else { name };
                let unwind = if inner["unwind"] == true {
                    "-unwind"
                } else {
                    ""
                };
                format!("extern \"{name}{unwind}\" ")
            }
            None => String::new(),
        },
        _ => String::new(),
    }
}

// ───────────────────────────── diff ─────────────────────────────

/// `+added / -removed / ~changed` counts of one diff.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Lines whose key (path + kind) is new.
    pub added: usize,
    /// Lines whose key disappeared.
    pub removed: usize,
    /// Keys present on both sides with a different line.
    pub changed: usize,
}

impl Summary {
    fn add(&mut self, other: &Summary) {
        self.added += other.added;
        self.removed += other.removed;
        self.changed += other.changed;
    }
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "+{} added / -{} removed / ~{} changed",
            self.added, self.removed, self.changed
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

/// The edit script between two line lists: the header (leading `#` lines) is
/// compared line by line, the sorted body by a merge walk (exact for sorted,
/// de-duplicated input; still a valid script otherwise).
fn edit_script(old: &[&str], new: &[&str]) -> Vec<Op> {
    let header = |lines: &[&str]| {
        lines
            .iter()
            .take_while(|line| line.starts_with('#'))
            .count()
    };
    let (old_header, new_header) = (header(old), header(new));
    let mut ops = Vec::new();
    if old[..old_header] == new[..new_header] {
        ops.extend((0..old_header).map(|i| Op::Equal(i, i)));
    } else {
        ops.extend((0..old_header).map(Op::Delete));
        ops.extend((0..new_header).map(Op::Insert));
    }
    let (mut i, mut j) = (old_header, new_header);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            ops.push(Op::Equal(i, j));
            i += 1;
            j += 1;
        } else if j >= new.len() || (i < old.len() && old[i] < new[j]) {
            ops.push(Op::Delete(i));
            i += 1;
        } else {
            ops.push(Op::Insert(j));
            j += 1;
        }
    }
    ops
}

/// The key a line is paired on for `~changed`: its path and kind word.
fn line_key(line: &str) -> &str {
    match line.find(": ") {
        Some(colon) => {
            let after = &line[colon + 2..];
            let word = after.find(' ').map_or(after.len(), |space| space);
            &line[..colon + 2 + word]
        }
        None => line,
    }
}

/// A unified diff (3 lines of context) and its summary counts.
pub fn unified_diff(name: &str, old: &str, new: &str) -> (String, Summary) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let ops = edit_script(&old_lines, &new_lines);
    let mut out = format!("--- {name} (baseline)\n+++ {name} (current tree)\n");
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Equal(..)))
        .map(|(at, _)| at)
        .collect();
    let mut cursor = 0;
    while cursor < changed.len() {
        let start = changed[cursor].saturating_sub(3);
        let mut end = changed[cursor];
        while cursor < changed.len() && changed[cursor] <= end + 6 {
            end = changed[cursor];
            cursor += 1;
        }
        let end = (end + 3).min(ops.len() - 1);
        let hunk = &ops[start..=end];
        let old_start = hunk.iter().find_map(|op| match op {
            Op::Equal(i, _) | Op::Delete(i) => Some(*i),
            _ => None,
        });
        let new_start = hunk.iter().find_map(|op| match op {
            Op::Equal(_, j) | Op::Insert(j) => Some(*j),
            _ => None,
        });
        let old_count = hunk
            .iter()
            .filter(|op| !matches!(op, Op::Insert(_)))
            .count();
        let new_count = hunk
            .iter()
            .filter(|op| !matches!(op, Op::Delete(_)))
            .count();
        out.push_str(&format!(
            "@@ -{},{old_count} +{},{new_count} @@\n",
            old_start.map_or(0, |i| i + 1),
            new_start.map_or(0, |j| j + 1)
        ));
        for op in hunk {
            match op {
                Op::Equal(i, _) => out.push_str(&format!(" {}\n", old_lines[*i])),
                Op::Delete(i) => out.push_str(&format!("-{}\n", old_lines[*i])),
                Op::Insert(j) => out.push_str(&format!("+{}\n", new_lines[*j])),
            }
        }
    }
    let mut removed: BTreeMap<&str, usize> = BTreeMap::new();
    let mut added: BTreeMap<&str, usize> = BTreeMap::new();
    for op in &ops {
        match op {
            Op::Delete(i) if !old_lines[*i].starts_with('#') => {
                *removed.entry(line_key(old_lines[*i])).or_default() += 1
            }
            Op::Insert(j) if !new_lines[*j].starts_with('#') => {
                *added.entry(line_key(new_lines[*j])).or_default() += 1
            }
            _ => {}
        }
    }
    let mut summary = Summary::default();
    for (key, count) in &removed {
        let paired = added.get(key).copied().unwrap_or(0).min(*count);
        summary.changed += paired;
        summary.removed += count - paired;
    }
    for (key, count) in &added {
        summary.added += count - removed.get(key).copied().unwrap_or(0).min(*count);
    }
    (out, summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=api-baseline renders a synthetic rustdoc document: re-export resolved to a primary path, non_exhaustive flags, pub fields, required/provided trait items, auto traits, blanket impls skipped
    #[test]
    fn renders_a_synthetic_rustdoc_document() {
        let doc = json!({
            "root": 0,
            "format_version": 61,
            "index": {
                "0": {"name": "demo", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"module": {"items": [1, 2, 10, 20]}}},
                "1": {"name": "inner", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"module": {"items": [3]}}},
                "2": {"name": null, "visibility": "public", "attrs": [], "deprecation": null, "inner": {"use": {"source": "inner::Point", "name": "Point", "id": 3, "is_glob": false}}},
                "3": {"name": "Point", "visibility": "public", "attrs": ["non_exhaustive"], "deprecation": null,
                      "inner": {"struct": {"kind": {"plain": {"fields": [4], "has_stripped_fields": true}}, "generics": {"params": [], "where_predicates": []}, "impls": [5, 6, 7, 8]}}},
                "4": {"name": "x", "visibility": "public", "attrs": [{"other": "#[doc(cfg(feature = \"bidi\"))]"}], "deprecation": null, "inner": {"struct_field": {"primitive": "f32"}}},
                "5": {"name": null, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": {"params": [], "where_predicates": []}, "trait": {"path": "Send", "id": 90, "args": null}, "for": {"resolved_path": {"path": "Point", "id": 3, "args": null}}, "items": [], "is_negative": false, "is_synthetic": true, "blanket_impl": null}}},
                "6": {"name": null, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": {"params": [], "where_predicates": []}, "trait": {"path": "Clone", "id": 91, "args": null}, "for": {"resolved_path": {"path": "Point", "id": 3, "args": null}}, "items": [], "is_negative": false, "is_synthetic": false, "blanket_impl": null}}},
                "7": {"name": null, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": {"params": [], "where_predicates": []}, "trait": {"path": "Into", "id": 92, "args": null}, "for": {"resolved_path": {"path": "Point", "id": 3, "args": null}}, "items": [], "is_negative": false, "is_synthetic": false, "blanket_impl": {"generic": "T"}}}},
                "8": {"name": null, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": {"params": [], "where_predicates": []}, "trait": null, "for": {"resolved_path": {"path": "Point", "id": 3, "args": null}}, "items": [9], "is_negative": false, "is_synthetic": false, "blanket_impl": null}}},
                "9": {"name": "new", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"function": {"sig": {"inputs": [["x", {"primitive": "f32"}]], "output": {"generic": "Self"}, "is_c_variadic": false}, "generics": {"params": [], "where_predicates": []}, "header": {"is_const": true, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": true}}},
                "10": {"name": "Shape", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"trait": {"is_auto": false, "is_unsafe": false, "is_dyn_compatible": true, "items": [11, 12], "generics": {"params": [], "where_predicates": []}, "bounds": [], "implementations": []}}},
                "11": {"name": "area", "visibility": "default", "attrs": [], "deprecation": null, "inner": {"function": {"sig": {"inputs": [["self", {"borrowed_ref": {"lifetime": null, "is_mutable": false, "type": {"generic": "Self"}}}]], "output": {"primitive": "f32"}, "is_c_variadic": false}, "generics": {"params": [], "where_predicates": []}, "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": false}}},
                "12": {"name": "name", "visibility": "default", "attrs": [], "deprecation": null, "inner": {"function": {"sig": {"inputs": [["self", {"borrowed_ref": {"lifetime": null, "is_mutable": false, "type": {"generic": "Self"}}}]], "output": null, "is_c_variadic": false}, "generics": {"params": [], "where_predicates": []}, "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": true}}},
                "20": {"name": "Mode", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"enum": {"generics": {"params": [], "where_predicates": []}, "has_stripped_variants": false, "variants": [21], "impls": []}}},
                "21": {"name": "Fast", "visibility": "default", "attrs": ["non_exhaustive"], "deprecation": null, "inner": {"variant": {"kind": "plain", "discriminant": null}}}
            },
            "paths": {
                "3": {"crate_id": 0, "path": ["demo", "inner", "Point"], "kind": "struct"},
                "90": {"crate_id": 1, "path": ["core", "marker", "Send"], "kind": "trait"},
                "91": {"crate_id": 1, "path": ["core", "clone", "Clone"], "kind": "trait"}
            }
        });
        let lines = render(&doc).unwrap();
        assert_eq!(
            lines,
            vec![
                "demo: crate",
                "demo::Mode: enum",
                "demo::Mode::Fast: variant [non_exhaustive]",
                "demo::Point: auto-traits Send",
                "demo::Point: impl clone::Clone for demo::Point",
                "demo::Point: struct { .. } [private fields] [non_exhaustive] (canonical demo::inner::Point)",
                "demo::Point::new: const fn(x: f32) -> Self",
                "demo::Point::x: field f32 [cfg(feature = \"bidi\")]",
                "demo::Shape: trait [dyn-compatible]",
                "demo::Shape::area: trait-fn required fn(&self) -> f32",
                "demo::Shape::name: trait-fn provided fn(&self)",
                "demo::inner: mod",
                "demo::inner::Point: re-export of demo::Point",
            ]
        );
    }

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=a cross-crate re-export (not inlined by rustdoc JSON) resolves through the dependency document: the item renders in full at the umbrella path, with the dependency crate's impls and umbrella-path type names
    #[test]
    fn resolves_cross_crate_reexports_through_the_corpus() {
        let generics = json!({"params": [], "where_predicates": []});
        let main = json!({
            "root": 0,
            "index": {
                "0": {"name": "umbrella", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"module": {"items": [1]}}},
                "1": {"name": null, "visibility": "public", "attrs": [], "deprecation": null, "inner": {"use": {"source": "dep::Size", "name": "Size", "id": 50, "is_glob": false}}}
            },
            "paths": {"50": {"crate_id": 1, "path": ["dep", "size", "Size"], "kind": "struct"}}
        });
        let dep = json!({
            "root": 0,
            "index": {
                "0": {"name": "dep", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"module": {"items": [7]}}},
                "7": {"name": "Size", "crate_id": 0, "visibility": "public", "attrs": [], "deprecation": null,
                      "inner": {"struct": {"kind": {"plain": {"fields": [], "has_stripped_fields": false}}, "generics": generics, "impls": [8]}}},
                "8": {"name": null, "crate_id": 0, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": generics, "trait": null, "for": {"resolved_path": {"path": "Size", "id": 7, "args": null}}, "items": [9], "is_negative": false, "is_synthetic": false, "blanket_impl": null}}},
                "9": {"name": "double", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"function": {"sig": {"inputs": [["self", {"generic": "Self"}]], "output": {"resolved_path": {"path": "Size", "id": 7, "args": null}}, "is_c_variadic": false}, "generics": generics, "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": true}}},
                "10": {"name": null, "crate_id": 0, "visibility": "default", "attrs": [], "deprecation": null, "inner": {"impl": {"is_unsafe": false, "generics": generics, "trait": {"path": "Default", "id": 60, "args": null}, "for": {"resolved_path": {"path": "Size", "id": 7, "args": null}}, "items": [], "is_negative": false, "is_synthetic": false, "blanket_impl": null}}}
            },
            "paths": {
                "7": {"crate_id": 0, "path": ["dep", "size", "Size"], "kind": "struct"},
                "60": {"crate_id": 1, "path": ["core", "default", "Default"], "kind": "trait"}
            }
        });
        assert_eq!(
            render(&main).unwrap(),
            vec![
                "umbrella: crate",
                "umbrella::Size: re-export dep::Size (canonical dep::size::Size)"
            ]
        );
        assert_eq!(
            render_corpus(&main, &[dep]).unwrap(),
            vec![
                "umbrella: crate",
                "umbrella::Size: impl default::Default for umbrella::Size",
                "umbrella::Size: struct { } (canonical dep::size::Size)",
                "umbrella::Size::double: fn(self) -> umbrella::Size",
            ]
        );
    }

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=an external item whose crate (or that crate's facade) the umbrella re-exports renders at the re-export path, so a bound reads the path an app writes
    #[test]
    fn external_items_render_through_the_umbrella_crate_reexport() {
        let bounded = |id: u32| json!({"params": [{"name": "T", "kind": {"type": {"bounds": [{"trait_bound": {"trait": {"path": "serde::Serialize", "id": id, "args": null}, "generic_params": [], "modifier": "none"}}], "default": null, "is_synthetic": false}}}], "where_predicates": []});
        let doc = |items: serde_json::Value, extra: serde_json::Value| {
            let mut index = json!({
                "0": {"name": "umbrella", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"module": {"items": items}}},
                "2": {"name": "store", "visibility": "public", "attrs": [], "deprecation": null, "inner": {"function": {"sig": {"inputs": [["value", {"generic": "T"}]], "output": null, "is_c_variadic": false}, "generics": bounded(80), "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": true}}}
            });
            for (key, value) in extra.as_object().unwrap() {
                index[key] = value.clone();
            }
            json!({
                "root": 0,
                "index": index,
                "paths": {
                    "70": {"crate_id": 2, "path": ["serde"], "kind": "module"},
                    "80": {"crate_id": 3, "path": ["serde_core", "ser", "Serialize"], "kind": "trait"}
                }
            })
        };
        let reexported = doc(
            json!([1, 2]),
            json!({"1": {"name": null, "visibility": "public", "attrs": [], "deprecation": null, "inner": {"use": {"source": "serde", "name": "serde", "id": 70, "is_glob": false}}}}),
        );
        let lines = render(&reexported).unwrap();
        assert!(
            lines.contains(
                &"umbrella::store: fn<T: umbrella::serde::ser::Serialize>(value: T)".to_string()
            ),
            "{lines:#?}"
        );
        let bare = doc(json!([2]), json!({}));
        let lines = render(&bare).unwrap();
        assert!(
            lines.contains(
                &"umbrella::store: fn<T: serde_core::ser::Serialize>(value: T)".to_string()
            ),
            "{lines:#?}"
        );
    }

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=api-baseline diff reports a one-line addition and a signature change with +added/-removed/~changed counts and a unified hunk
    #[test]
    fn diff_counts_added_removed_changed() {
        let old = "# header\na: fn()\nb: fn(x: u8)\nc: struct ;\n";
        let new = "# header\na: fn()\nb: fn(x: u16)\nd: const u8 = 1\n";
        let (diff, summary) = unified_diff("api/demo.txt", old, new);
        assert_eq!(
            summary,
            Summary {
                added: 1,
                removed: 1,
                changed: 1
            }
        );
        assert!(
            diff.contains("-b: fn(x: u8)\n")
                && diff.contains("+b: fn(x: u16)\n")
                && diff.contains("-c: struct ;\n"),
            "{diff}"
        );
        assert!(
            diff.starts_with(
                "--- api/demo.txt (baseline)\n+++ api/demo.txt (current tree)\n@@ -1,"
            ),
            "{diff}"
        );
        assert_eq!(unified_diff("x", old, old).1, Summary::default());
    }

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=std definition paths normalize to module::Name so a nightly's internal std moves do not churn the baselines
    #[test]
    fn std_paths_normalize_across_nightly_layouts() {
        assert_eq!(
            std_public("core::io::error::Error").as_deref(),
            Some("io::Error")
        );
        assert_eq!(
            std_public("std::io::error::Error").as_deref(),
            Some("io::Error")
        );
        assert_eq!(
            std_public("std::sync::poison::mutex::Mutex").as_deref(),
            Some("sync::Mutex")
        );
        assert_eq!(
            std_public("std::sync::mutex::Mutex").as_deref(),
            Some("sync::Mutex")
        );
        assert_eq!(
            std_public("alloc::rcs::arc::Arc").as_deref(),
            Some("sync::Arc")
        );
        assert_eq!(std_public("alloc::sync::Arc").as_deref(), Some("sync::Arc"));
        assert_eq!(std_public("alloc::rcs::rc::Rc").as_deref(), Some("rc::Rc"));
        assert_eq!(
            std_public("core::fmt::Result").as_deref(),
            Some("fmt::Result")
        );
        assert_eq!(std_public("openapp_geo::size::Size"), None);
    }

    // SEAM-WITNESS-DIAGNOSTIC: pure function over a synthetic input; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=nightly detection reads rustup's listing by exact name or name-plus-host-triple, so a missing nightly is a skip and a stable-only listing never matches
    #[test]
    fn toolchain_listing() {
        let listing = "stable-x86_64-unknown-linux-gnu (default)\nnightly-aarch64-apple-darwin\n1.96-x86_64-unknown-linux-gnu (active)\n";
        assert!(toolchain_listed(listing, "nightly"));
        assert!(toolchain_listed(listing, "1.96"));
        assert!(!toolchain_listed(
            "stable-x86_64-unknown-linux-gnu (default)\n",
            "nightly"
        ));
        assert!(!toolchain_listed(
            "nightly-2026-10-01-x86_64-unknown-linux-gnu\n",
            "nightly"
        ));
        assert!(toolchain_listed(
            "nightly-2026-10-01-x86_64-unknown-linux-gnu\n",
            "nightly-2026-10-01"
        ));
    }

    // SEAM-WITNESS-DIAGNOSTIC: reads the live Cargo roster; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the feature-gated hot-reload surface and the second async spawner each have a rendered world, so a change there is a baseline diff
    #[test]
    fn the_feature_gated_surfaces_have_their_own_worlds() {
        let root = crate::walk::resolve_workspace_root();
        let worlds = worlds(&root).expect("roster");
        // `async-tokio` is a default feature, so every world renders the tokio spawner.
        for feature in ["hot-reload", "async-smol"] {
            assert!(
                worlds
                    .iter()
                    .any(|world| world.label.is_some()
                        && world.features.iter().any(|f| f == feature)),
                "no rendered world enables `{feature}`: {:?}",
                worlds.iter().map(World::display).collect::<Vec<_>>()
            );
        }
    }

    // SEAM-WITNESS-DIAGNOSTIC: reads the live Cargo roster; no runtime toggle to revert
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the release ships ONE package, so the baseline renders the umbrella's feature worlds and no sub-crate world
    #[test]
    fn the_live_worlds_are_the_umbrella_worlds() {
        let root = crate::walk::resolve_workspace_root();
        let files: BTreeSet<String> = worlds(&root)
            .expect("roster")
            .iter()
            .map(World::file_name)
            .collect();
        let expected: BTreeSet<String> = std::iter::once(format!("{UMBRELLA}.txt"))
            .chain(
                EXTRA_WORLDS
                    .iter()
                    .map(|(label, _)| format!("{UMBRELLA}.{label}.txt")),
            )
            .collect();
        assert_eq!(
            files, expected,
            "the umbrella is the only semver boundary; a sub-crate baseline is noise"
        );
    }
}
