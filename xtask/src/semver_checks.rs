//! `cargo xtask semver-checks` — cargo-semver-checks against the last release
//! tag (audit stage S2, hazard A16). Switched on at the first `v*` tag.
//!
//! The `api/` baselines (`cargo xtask api-baseline`) record the surface; this
//! leg judges a change against the last RELEASE with cargo-semver-checks'
//! lints: `cargo semver-checks check-release --baseline-rustdoc <tag JSON>
//! --current-rustdoc <tree JSON>` for the umbrella in each feature world
//! (default, and default plus each api-baseline world's features, names read
//! from the manifest). The release ships ONE package, so the umbrella is the only crate
//! judged (the sub-crates are internal, api Q). Explicit feature sets only: never `--all-features`, so
//! internal `__` features stay out.
//!
//! ## Why the leg builds the rustdoc JSON itself
//!
//! `cargo semver-checks check-release --baseline-rev <tag>` builds each side
//! in a generated placeholder project (`cargo new` + `cargo add --path`). That
//! project does not see this workspace's `[patch.crates-io]` (the vendored
//! skia-safe / skia-bindings fork) or its `Cargo.lock`, so `openapp-paint`
//! fails to compile there (`paint_lines` exists only in the fork). The leg
//! therefore builds both documents INSIDE a workspace with the nightly
//! toolchain — the current tree, and a temporary `git worktree` at the tag —
//! via [`crate::api_baseline`]'s single-crate runner, and hands them to the
//! tool. The tag side builds in `<target>/semver-checks-baseline`: cargo hashes
//! a path package by its path relative to the workspace root, so a worktree
//! sharing the tree's target directory would overwrite the tree's units.
//!
//! rustdoc JSON does not inline a cross-crate re-export, so the umbrella's own
//! document mostly holds `pub use` names: the tool's lints on it see the
//! umbrella's own items and the presence of its re-exports; the full composed
//! surface, every re-exported sub-crate item at its umbrella path, is the
//! `api/` diff.
//!
//! ## Skips
//!
//! No `v*` tag: "no baseline tag yet". No cargo-semver-checks: "tool absent".
//! No nightly: "nightly toolchain absent". Each exits
//! [`EXIT_SKIP`](crate::api_baseline::EXIT_SKIP) (3), which `scripts/legs.toml`
//! declares a skip, so `cargo xtask audit-all` passes until all three exist.
//! Exit 0 clean, 1 a semver violation, 2 tool error.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::api_baseline::{EXIT_SKIP, UMBRELLA};

/// Binary entry point: trailing argv after the subcommand.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

fn help() {
    eprintln!(
        "usage: cargo xtask semver-checks [--tag <v-tag>] [--toolchain <nightly>]\n\
         \n\
         Runs cargo-semver-checks (check-release) for the openapp umbrella (default features;\n\
         default + the api-baseline devtools world), the one published package, against the\n\
         newest `v*` tag. Never --all-features.\n\
         Both rustdoc JSON documents are built inside a workspace with nightly (the tree, and a\n\
         temporary worktree at the tag) so the workspace [patch] table applies.\n\
         \n\
         SWITCHED ON AT THE FIRST TAG: until a `v*` release tag exists this leg prints\n\
         \"no baseline tag yet\" and exits 3 (a skip); without cargo-semver-checks\n\
         (`cargo install --locked cargo-semver-checks`) it prints \"tool absent\", without\n\
         nightly \"nightly toolchain absent\", and exits 3.\n\
         Exit 0 clean, 1 semver violation, 2 tool error, 3 skip."
    );
}

/// One check: a label, the package and its explicit extra features.
struct Run {
    label: String,
    package: String,
    features: Vec<String>,
}

/// Entry point with explicit arguments.
pub fn run_with_args(args: &[String]) -> i32 {
    let mut tag = None;
    let mut toolchain = "nightly".to_string();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let value = |iter: &mut std::slice::Iter<'_, String>| iter.next().cloned();
        match arg.as_str() {
            "--tag" | "--toolchain" => match value(&mut iter) {
                Some(found) if arg == "--tag" => tag = Some(found),
                Some(found) => toolchain = found,
                None => {
                    eprintln!("[semver-checks] {arg} needs a value");
                    return 2;
                }
            },
            "-h" | "--help" => {
                help();
                return 0;
            }
            other => {
                eprintln!("[semver-checks] unknown argument {other}");
                help();
                return 2;
            }
        }
    }
    let root = crate::walk::resolve_workspace_root();
    let Some(tag) = tag.or_else(|| latest_release_tag(&root)) else {
        eprintln!(
            "[semver-checks] SKIP: no baseline tag yet (no `v*` release tag in this repository); \
             this leg switches on at the first release tag. Exit {EXIT_SKIP} = skip."
        );
        return EXIT_SKIP;
    };
    if !tool_installed(&root) {
        eprintln!(
            "[semver-checks] SKIP: tool absent — cargo-semver-checks is not installed \
             (`cargo install --locked cargo-semver-checks`); baseline tag would be {tag}. Exit {EXIT_SKIP} = skip."
        );
        return EXIT_SKIP;
    }
    if !crate::api_baseline::toolchain_installed(&toolchain) {
        eprintln!(
            "[semver-checks] SKIP: nightly toolchain absent (`{toolchain}`); the rustdoc JSON of both sides is built \
             with it. Exit {EXIT_SKIP} = skip."
        );
        return EXIT_SKIP;
    }
    match check(&root, &tag, &toolchain) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("[semver-checks] tool error: {error}");
            2
        }
    }
}

fn check(root: &Path, tag: &str, toolchain: &str) -> Result<i32, String> {
    let runs = runs(root)?;
    let scratch =
        std::env::temp_dir().join(format!("openapp-semver-checks-{}", std::process::id()));
    let worktree = scratch.join("baseline");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|error| error.to_string())?;
    let added = Command::new("git")
        .current_dir(root)
        .args(["worktree", "add", "--quiet", "--detach"])
        .arg(&worktree)
        .arg(tag)
        .status()
        .map_err(|error| format!("git worktree add: {error}"))?;
    if !added.success() {
        return Err(format!("git worktree add {tag} failed"));
    }
    let result = check_in(root, &worktree, &scratch, tag, toolchain, &runs);
    let _ = Command::new("git")
        .current_dir(root)
        .args(["worktree", "remove", "--force"])
        .arg(&worktree)
        .status();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

fn check_in(
    root: &Path,
    worktree: &Path,
    scratch: &Path,
    tag: &str,
    toolchain: &str,
    runs: &[Run],
) -> Result<i32, String> {
    let baseline_members = crate::roster::load(worktree).map_err(|error| error.to_string())?;
    // The tag side gets its own target directory: cargo hashes a path package by
    // its path RELATIVE to the workspace root, so a worktree sharing the main
    // target would overwrite the tree's units (and leave build scripts that
    // embed the deleted worktree's path). Kept under the normal target dir, and
    // reused across runs.
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let baseline_target = PathBuf::from(
        roster.metadata["target_directory"]
            .as_str()
            .ok_or("cargo metadata lacks target_directory")?,
    )
    .join("semver-checks-baseline");
    let mut failed = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        if !baseline_members
            .members
            .iter()
            .any(|member| member.name == run.package && member.published)
        {
            eprintln!(
                "[semver-checks] {}: not a publishable crate at {tag}; nothing to compare",
                run.label
            );
            continue;
        }
        let current: PathBuf = scratch.join(format!("{index}-current.json"));
        let baseline: PathBuf = scratch.join(format!("{index}-baseline.json"));
        crate::api_baseline::single_crate_json(
            root,
            None,
            toolchain,
            &run.package,
            &run.features,
            &current,
        )?;
        crate::api_baseline::single_crate_json(
            worktree,
            Some(&baseline_target),
            toolchain,
            &run.package,
            &run.features,
            &baseline,
        )?;
        eprintln!("[semver-checks] {} against {tag}", run.label);
        let status = cargo(root)
            .args(["semver-checks", "check-release", "--baseline-rustdoc"])
            .arg(&baseline)
            .arg("--current-rustdoc")
            .arg(&current)
            .status()
            .map_err(|error| format!("cargo semver-checks: {error}"))?;
        if !status.success() {
            failed.push(run.label.clone());
        }
    }
    if failed.is_empty() {
        eprintln!("[semver-checks] PASS: {} run(s) against {tag}", runs.len());
        Ok(0)
    } else {
        eprintln!("[semver-checks] FAIL against {tag}: {}", failed.join(", "));
        Ok(1)
    }
}

fn cargo(root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(root);
    // The parent `cargo run` pins its own toolchain and tool paths for children.
    for key in ["RUSTUP_TOOLCHAIN", "RUSTC", "RUSTDOC", "CARGO"] {
        command.env_remove(key);
    }
    command
}

/// The newest `v*` tag by version order, if any.
pub fn latest_release_tag(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["tag", "--list", "v*", "--sort=-v:refname"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

fn tool_installed(root: &Path) -> bool {
    cargo(root)
        .args(["semver-checks", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The checks, explicit feature sets only.
fn runs(root: &Path) -> Result<Vec<Run>, String> {
    let roster = crate::roster::load(root).map_err(|error| error.to_string())?;
    let umbrella = roster
        .members
        .iter()
        .find(|member| member.name == UMBRELLA)
        .ok_or("no umbrella member")?;
    let declared = umbrella
        .features
        .as_object()
        .ok_or("umbrella features are not a table")?;
    let mut out = vec![Run {
        label: format!("{UMBRELLA} (default)"),
        package: UMBRELLA.into(),
        features: Vec::new(),
    }];
    for (label, features) in crate::api_baseline::EXTRA_WORLDS {
        let extra: Vec<String> = features
            .iter()
            .filter(|name| declared.contains_key(**name))
            .map(|name| name.to_string())
            .collect();
        if !extra.is_empty() {
            out.push(Run {
                label: format!("{UMBRELLA} ({label})"),
                package: UMBRELLA.into(),
                features: extra,
            });
        }
    }
    Ok(out)
}
