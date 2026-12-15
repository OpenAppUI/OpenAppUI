//! `cargo xtask audit-publishable` — the packaging leg of public API audit stage
//! S1 (hazard A1). Three passes, each with its own findings:
//!
//! 1. **Package.** `cargo package --workspace --no-verify --allow-dirty`,
//!    excluding the `publish = false` members (examples, test crates, xtask)
//!    that cargo would otherwise package too: a published crate naming a
//!    `publish = false` crate, a path dependency without a version, missing
//!    metadata cargo refuses, an archive above the registry's upload cap.
//! 2. **Fork-dependent members.** The workspace builds against forks wired in
//!    through the root `[patch.crates-io]`, and cargo ignores a dependency's
//!    patch table: an app that takes a crate from the registry builds it
//!    against the stock crates. Every publishable member whose normal or build
//!    dependency closure reaches a patched package is a NAMED finding that
//!    names the patched packages. Such a member is never reported as passing.
//! 3. **Verify-build.** Every other publishable member is packaged AND built
//!    from its packaged sources against registry dependencies (`cargo package`
//!    without `--no-verify`), so the build an outside app gets is the build
//!    checked here. The set is closed under workspace dependencies (a member
//!    whose sibling is fork-dependent is fork-dependent too), so cargo's
//!    multi-package packaging resolves the siblings locally.
//!
//! **Published copies.** The patched third-party crates are not patched in: the
//! workspace depends on OpenApp's own copies by name (`openapp-winit`,
//! `openapp-skia-safe`, ...), path dependencies outside the members
//! (`vendor/*`, `third_party/*`). They are published first, then the members.
//! Cargo resolves an unpublished sibling locally only among the members of the
//! packaging workspace, so the passes run in a staged copy of the workspace
//! (hard links under `<target>/audit-publishable/workspace`) whose manifest makes
//! those copies members: every copy is packaged and verify-built with the
//! members that depend on it, from the same sources the registry will get. A
//! copy declared `publish = false` is a finding (no member that reaches it
//! could be published).
//!
//! Packaging needs the registry index. When the index is unreachable the leg
//! says so distinctly and retries `--offline` against the local registry
//! cache; an unreachable index alone is never a failure. The static twin is
//! `tests/misc_13/conf_api_publishable.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What one `cargo package` run says about the workspace.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every publishable member packaged.
    Clean,
    /// Cargo could not reach the registry index; packaging is undecided.
    IndexUnreachable(String),
    /// Cargo refused to package a member: the A1 class.
    PackagingFailed(String),
}

/// Network-shaped cargo errors (the index or a download, not the manifests).
const NETWORK_MARKERS: &[&str] = &[
    "failed to query replaced source registry",
    "failed to update registry",
    "Unable to update registry",
    "failed to download from",
    "failed to get successful HTTP response",
    "Couldn't resolve host",
    "Could not resolve host",
    "network failure seems to have happened",
    "failed to connect to",
    "Connection refused",
    "Operation timed out",
    "attempting to make an HTTP request, but --offline was specified",
    "no matching package named", // only network-shaped under --offline, see `classify`
];

/// The first `error:` block of cargo's stderr, for the report.
fn first_error(stderr: &str) -> String {
    let mut lines = stderr
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("error"));
    let mut out: Vec<&str> = lines.by_ref().take(12).collect();
    if out.is_empty() {
        out = stderr
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
    }
    out.join("\n")
}

/// Classify one run. `offline` is true for the `--offline` retry, where a
/// missing package can be a cold cache rather than a refused manifest.
pub fn classify(success: bool, stderr: &str, offline: bool) -> Verdict {
    if success {
        return Verdict::Clean;
    }
    let network = NETWORK_MARKERS.iter().any(|m| {
        if *m == "no matching package named" {
            offline && stderr.contains(m) && stderr.contains("offline")
        } else {
            stderr.contains(m)
        }
    });
    if network {
        Verdict::IndexUnreachable(first_error(stderr))
    } else {
        Verdict::PackagingFailed(first_error(stderr))
    }
}

fn cargo() -> Command {
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

/// crates.io refuses an upload above 10 MiB (`cargo publish`: "max upload size is: 10485760").
pub const MAX_UPLOAD_BYTES: u64 = 10 * 1024 * 1024;

/// The packaged archives above the registry's upload cap, as report lines.
pub fn oversized(archives: &[(String, u64)], limit: u64) -> Vec<String> {
    archives
        .iter()
        .filter(|(_, bytes)| *bytes > limit)
        .map(|(name, bytes)| {
            format!(
                "{name}: {:.1} MiB exceeds the {:.0} MiB upload cap",
                *bytes as f64 / 1048576.0,
                limit as f64 / 1048576.0
            )
        })
        .collect()
}

/// What `cargo metadata` says about the members: the target directory, the
/// `publish = false` names, and each publishable member's `.crate` file name.
struct Members {
    target: std::path::PathBuf,
    unpublished: Vec<String>,
    archives: Vec<String>,
}

/// Workspace members declared `publish = false` (`"publish": []` in metadata):
/// examples, the test crates, xtask. Cargo packages them too unless excluded.
fn unpublished_members(root: &Path, offline: bool) -> Result<Vec<String>, String> {
    Ok(members(root, offline)?.unpublished)
}

fn members(root: &Path, offline: bool) -> Result<Members, String> {
    let mut command = cargo();
    command
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps"]);
    if offline {
        command.arg("--offline");
    }
    let output = command
        .output()
        .map_err(|error| format!("spawn cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata JSON: {error}"))?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?;
    let hidden = |p: &&serde_json::Value| p["publish"].as_array().is_some_and(Vec::is_empty);
    Ok(Members {
        target: metadata["target_directory"]
            .as_str()
            .ok_or("cargo metadata: no target_directory")?
            .into(),
        unpublished: packages
            .iter()
            .filter(hidden)
            .filter_map(|p| p["name"].as_str().map(str::to_owned))
            .collect(),
        archives: packages
            .iter()
            .filter(|p| !hidden(p))
            .filter_map(|p| {
                Some(format!(
                    "{}-{}.crate",
                    p["name"].as_str()?,
                    p["version"].as_str()?
                ))
            })
            .collect(),
    })
}

/// Sizes of this run's archives under `<target>/package/`.
fn archive_sizes(root: &Path) -> Result<Vec<(String, u64)>, String> {
    let m = members(root, true).or_else(|_| members(root, false))?;
    m.archives
        .iter()
        .map(|name| {
            let path = m.target.join("package").join(name);
            std::fs::metadata(&path)
                .map(|meta| (name.clone(), meta.len()))
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .collect()
}

fn package(root: &Path, offline: bool) -> Result<Verdict, String> {
    let excluded = unpublished_members(root, offline)?;
    let mut command = cargo();
    command.current_dir(root).args([
        "package",
        "--workspace",
        "--no-verify",
        "--allow-dirty",
        "--quiet",
    ]);
    for name in &excluded {
        command.args(["--exclude", name]);
    }
    if offline {
        command.arg("--offline");
    }
    let output = command
        .output()
        .map_err(|error| format!("spawn cargo package: {error}"))?;
    Ok(classify(
        output.status.success(),
        &String::from_utf8_lossy(&output.stderr),
        offline,
    ))
}

/// The `[patch.crates-io]` names of the root manifest: the forks the workspace
/// builds against and a dependent app does not get.
pub fn patched_crates(root_manifest: &str) -> Result<BTreeSet<String>, String> {
    let manifest: toml::Table = root_manifest
        .parse()
        .map_err(|error| format!("root Cargo.toml: {error}"))?;
    Ok(manifest
        .get("patch")
        .and_then(|p| p.get("crates-io"))
        .and_then(toml::Value::as_table)
        .map(|table| table.keys().cloned().collect())
        .unwrap_or_default())
}

/// A publishable member that builds here only through the workspace patch table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkDependent {
    /// The member's package name.
    pub krate: String,
    /// The patched packages its normal and build dependency closure reaches.
    pub patched: Vec<String>,
}

impl ForkDependent {
    /// The named finding.
    pub fn render(&self) -> String {
        format!("{}: cannot be verify-built against registry dependencies — it builds here only through the \
                 workspace [patch.crates-io] entries for {}, which an app depending on it does not get",
            self.krate, self.patched.join(", "))
    }
}

/// What the leg verify-builds and what it reports as fork-dependent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Publishable members whose closure reaches no patched package, sorted:
    /// packaged and built from their packaged sources.
    pub verify: Vec<String>,
    /// One named finding per publishable member that reaches a patched package, sorted.
    pub fork_dependent: Vec<ForkDependent>,
}

/// Split the publishable members of `metadata` (the JSON of `cargo metadata
/// --format-version 1`, with the dependency resolve) by whether their normal
/// and build dependency closure reaches a path package named in `patched`.
/// Dev-dependencies are not part of a dependent's build and do not count.
pub fn plan(metadata: &serde_json::Value, patched: &BTreeSet<String>) -> Plan {
    let empty = Vec::new();
    let packages = metadata["packages"].as_array().unwrap_or(&empty);
    let by_id: std::collections::HashMap<&str, &serde_json::Value> = packages
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let nodes: std::collections::HashMap<&str, &serde_json::Value> = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let is_patched = |id: &str| {
        by_id.get(id).is_some_and(|p| {
            p["source"].is_null()
                && p["name"]
                    .as_str()
                    .is_some_and(|name| patched.contains(name))
        })
    };
    let publishable = |id: &str| {
        by_id
            .get(id)
            .is_some_and(|p| !p["publish"].as_array().is_some_and(Vec::is_empty))
    };
    let mut out = Plan::default();
    let members = metadata["workspace_members"].as_array().unwrap_or(&empty);
    for member in members
        .iter()
        .filter_map(serde_json::Value::as_str)
        .filter(|id| publishable(id))
    {
        let mut reached = BTreeSet::new();
        let mut seen = BTreeSet::from([member]);
        let mut stack = vec![member];
        while let Some(id) = stack.pop() {
            let Some(node) = nodes.get(id) else { continue };
            for dep in node["deps"].as_array().unwrap_or(&empty) {
                let Some(dep_id) = dep["pkg"].as_str() else {
                    continue;
                };
                let shipped = dep["dep_kinds"]
                    .as_array()
                    .unwrap_or(&empty)
                    .iter()
                    .any(|k| k["kind"].as_str() != Some("dev"));
                if !shipped || !seen.insert(dep_id) {
                    continue;
                }
                if is_patched(dep_id) {
                    reached.insert(by_id[dep_id]["name"].as_str().unwrap_or(dep_id).to_owned());
                }
                stack.push(dep_id);
            }
        }
        let name = by_id[member]["name"].as_str().unwrap_or(member).to_owned();
        if reached.is_empty() {
            out.verify.push(name);
        } else {
            out.fork_dependent.push(ForkDependent {
                krate: name,
                patched: reached.into_iter().collect(),
            });
        }
    }
    out.verify.sort();
    out.fork_dependent.sort_by(|a, b| a.krate.cmp(&b.krate));
    out
}

/// The `cargo` arguments that package and verify-build `plan.verify` (no
/// `--no-verify`), or none when nothing is verifiable.
pub fn verify_args(plan: &Plan) -> Vec<String> {
    if plan.verify.is_empty() {
        return Vec::new();
    }
    let mut args: Vec<String> = ["package", "--allow-dirty", "--quiet"]
        .map(str::to_owned)
        .into();
    for name in &plan.verify {
        args.extend(["-p".to_owned(), name.clone()]);
    }
    args
}

/// The resolved workspace metadata (the dependency graph the plan reads).
fn resolved_metadata(root: &Path, offline: bool) -> Result<serde_json::Value, String> {
    let mut command = cargo();
    command
        .current_dir(root)
        .args(["metadata", "--format-version", "1"]);
    if offline {
        command.arg("--offline");
    }
    let output = command
        .output()
        .map_err(|error| format!("spawn cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("cargo metadata JSON: {error}"))
}

fn verify(root: &Path, plan: &Plan, offline: bool) -> Result<Verdict, String> {
    let mut command = cargo();
    command.current_dir(root).args(verify_args(plan));
    if offline {
        command.arg("--offline");
    }
    let output = command
        .output()
        .map_err(|error| format!("spawn cargo package (verify): {error}"))?;
    Ok(classify(
        output.status.success(),
        &String::from_utf8_lossy(&output.stderr),
        offline,
    ))
}

/// Run one pass online, retrying `--offline` when the index is unreachable.
/// `Ok(None)` = undecided (index unreachable and the offline cache too cold).
fn online_then_offline(
    label: &str,
    mut pass: impl FnMut(bool) -> Result<Verdict, String>,
) -> Result<Option<String>, String> {
    match pass(false)? {
        Verdict::Clean => Ok(Some(String::new())),
        Verdict::PackagingFailed(error) => Err(format!("{label}: FAIL\n{error}")),
        Verdict::IndexUnreachable(error) => {
            eprintln!("[audit-publishable] {label}: INDEX UNREACHABLE — the registry index could not be reached:\n{error}");
            eprintln!("[audit-publishable] {label}: retrying --offline against the local registry cache...");
            match pass(true)? {
                Verdict::Clean => Ok(Some(" (offline)".to_owned())),
                Verdict::IndexUnreachable(_) => Ok(None),
                Verdict::PackagingFailed(error) => Err(format!("{label}: FAIL offline\n{error}")),
            }
        }
    }
}

/// A path package outside the workspace members that a publishable member's
/// normal or build closure reaches: one of OpenApp's published third-party
/// copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedCopy {
    /// The package name (`openapp-winit`).
    pub name: String,
    /// The directory of its manifest.
    pub dir: PathBuf,
    /// False when the copy is declared `publish = false`.
    pub publishable: bool,
}

/// The non-member path packages reached through normal or build edges from a
/// publishable member of `metadata` (`cargo metadata --format-version 1` JSON,
/// with the resolve), sorted by name.
pub fn published_copies(metadata: &serde_json::Value) -> Vec<PublishedCopy> {
    let empty = Vec::new();
    let packages = metadata["packages"].as_array().unwrap_or(&empty);
    let by_id: std::collections::HashMap<&str, &serde_json::Value> = packages
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let nodes: std::collections::HashMap<&str, &serde_json::Value> = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let publishable = |id: &str| {
        by_id
            .get(id)
            .is_some_and(|p| !p["publish"].as_array().is_some_and(Vec::is_empty))
    };
    let mut copies = std::collections::BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut stack: Vec<&str> = members
        .iter()
        .copied()
        .filter(|id| publishable(id))
        .collect();
    while let Some(id) = stack.pop() {
        let Some(node) = nodes.get(id) else { continue };
        for dep in node["deps"].as_array().unwrap_or(&empty) {
            let Some(dep_id) = dep["pkg"].as_str() else {
                continue;
            };
            let shipped = dep["dep_kinds"]
                .as_array()
                .unwrap_or(&empty)
                .iter()
                .any(|k| k["kind"].as_str() != Some("dev"));
            if !shipped || !seen.insert(dep_id) {
                continue;
            }
            if let Some(package) = by_id.get(dep_id)
                && package["source"].is_null()
                && !members.contains(dep_id)
            {
                let name = package["name"].as_str().unwrap_or(dep_id).to_owned();
                let dir = package["manifest_path"]
                    .as_str()
                    .map(|m| Path::new(m).parent().unwrap_or(Path::new(m)).to_path_buf())
                    .unwrap_or_default();
                copies.insert(
                    name.clone(),
                    PublishedCopy {
                        name,
                        dir,
                        publishable: publishable(dep_id),
                    },
                );
            }
            stack.push(dep_id);
        }
    }
    copies.into_values().collect()
}

/// The root manifest of the staged workspace: `copies` (paths relative to the
/// root, `/`-separated) join `workspace.members` and leave `workspace.exclude`.
pub fn staged_manifest(root_manifest: &str, copies: &[String]) -> Result<String, String> {
    let mut manifest: toml::Table = root_manifest
        .parse()
        .map_err(|error| format!("root Cargo.toml: {error}"))?;
    let workspace = manifest
        .get_mut("workspace")
        .and_then(toml::Value::as_table_mut)
        .ok_or("root Cargo.toml: no [workspace]")?;
    if let Some(exclude) = workspace
        .get_mut("exclude")
        .and_then(toml::Value::as_array_mut)
    {
        exclude.retain(|path| !path.as_str().is_some_and(|p| copies.iter().any(|c| c == p)));
    }
    let members = workspace
        .entry("members")
        .or_insert_with(|| toml::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or("root Cargo.toml: workspace.members is not an array")?;
    for copy in copies {
        if !members.iter().any(|m| m.as_str() == Some(copy)) {
            members.push(toml::Value::String(copy.clone()));
        }
    }
    toml::to_string(&manifest).map_err(|error| format!("staged Cargo.toml: {error}"))
}

/// Mirror `from` into `to` with hard links (copies where a link fails), leaving
/// out `.git` and every `target` directory.
fn link_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        let (source, dest) = (entry.path(), to.join(&name));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            link_tree(&source, &dest)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&source)?, &dest)?;
            #[cfg(not(unix))]
            if source.is_file() {
                std::fs::copy(&source, &dest)?;
            }
        } else if std::fs::hard_link(&source, &dest).is_err() {
            std::fs::copy(&source, &dest)?;
        }
    }
    Ok(())
}

/// Stage the packaging workspace: a hard-linked mirror of `root` under
/// `<target>/audit-publishable/workspace` whose root manifest makes `copies`
/// members. Returns the staged root.
fn stage(root: &Path, target: &Path, copies: &[PublishedCopy]) -> Result<PathBuf, String> {
    let staged = target.join("audit-publishable").join("workspace");
    if staged.exists() {
        std::fs::remove_dir_all(&staged)
            .map_err(|error| format!("clear {}: {error}", staged.display()))?;
    }
    link_tree(root, &staged).map_err(|error| format!("stage {}: {error}", staged.display()))?;
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut relative = Vec::new();
    for copy in copies {
        let dir = copy.dir.canonicalize().unwrap_or_else(|_| copy.dir.clone());
        let rel = dir.strip_prefix(&canonical_root).map_err(|_| {
            format!(
                "{}: the copy at {} is outside the workspace folder",
                copy.name,
                copy.dir.display()
            )
        })?;
        relative.push(rel.to_string_lossy().replace('\\', "/"));
    }
    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|error| format!("read Cargo.toml: {error}"))?;
    let rewritten = staged_manifest(&manifest, &relative)?;
    let staged_manifest_path = staged.join("Cargo.toml");
    // A hard link: replace the file, never write through to the real manifest.
    std::fs::remove_file(&staged_manifest_path)
        .and_then(|()| std::fs::write(&staged_manifest_path, rewritten))
        .map_err(|error| format!("write {}: {error}", staged_manifest_path.display()))?;
    // Cargo rewrites the staged lockfile in place (the copies' dev-dependencies
    // join it once they are members): a real copy, so the repository's lockfile
    // is never written through the link. Packaging builds from its own copies
    // under `<target>/package`, never from the staged sources.
    let staged_lock = staged.join("Cargo.lock");
    if staged_lock.exists() {
        std::fs::remove_file(&staged_lock)
            .and_then(|()| std::fs::copy(root.join("Cargo.lock"), &staged_lock).map(drop))
            .map_err(|error| format!("copy {}: {error}", staged_lock.display()))?;
    }
    Ok(staged)
}

/// Run the leg. 0 = every pass clean (an unreachable index alone is not a
/// failure), 1 = a finding (packaging error, oversized archive, verify-build
/// error), 2 = could not run, 4 = BLOCKED: the only findings are members that
/// build here through the workspace `[patch.crates-io]` forks, which no
/// packaging pass can verify until those forks are published (a release
/// blocker the leg names on every run; `scripts/legs.toml` declares the exit
/// as `blocked_exit`, so audit-all reports it as BLOCKED, never as PASS).
pub fn run(root: &Path) -> i32 {
    let mut findings: Vec<String> = Vec::new();

    let resolved = match resolved_metadata(root, false).or_else(|_| resolved_metadata(root, true)) {
        Ok(m) => m,
        Err(error) => {
            eprintln!("[audit-publishable] {error}");
            return 2;
        }
    };
    let copies = published_copies(&resolved);
    for copy in copies.iter().filter(|c| !c.publishable) {
        findings.push(format!(
            "{}: a publishable member depends on this path package, which is declared publish = false",
            copy.name
        ));
    }
    let staged;
    let root = if copies.is_empty() {
        root
    } else {
        let target = Path::new(resolved["target_directory"].as_str().unwrap_or("target"));
        staged = match stage(root, target, &copies) {
            Ok(path) => path,
            Err(error) => {
                eprintln!("[audit-publishable] {error}");
                return 2;
            }
        };
        eprintln!(
            "[audit-publishable] published copies, packaged with the members: {}",
            copies
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        staged.as_path()
    };

    eprintln!(
        "[audit-publishable] pass 1: cargo package --workspace --no-verify (workspace {})",
        root.display()
    );
    match online_then_offline("package", |offline| package(root, offline)) {
        Ok(Some(mode)) => match size_findings(root) {
            Ok(over) if over.is_empty() => eprintln!("[audit-publishable] pass 1: every publishable member packaged{mode}, all under the upload cap"),
            Ok(over) => findings.push(format!("packaged, but crates.io would refuse the upload:\n  {}", over.join("\n  "))),
            Err(error) => { eprintln!("[audit-publishable] {error}"); return 2; }
        },
        Ok(None) => eprintln!("[audit-publishable] pass 1: INDEX UNREACHABLE (offline cache too cold to decide; no packaging error seen)"),
        Err(finding) => findings.push(finding),
    }

    let manifest = match std::fs::read_to_string(root.join("Cargo.toml")) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("[audit-publishable] read Cargo.toml: {error}");
            return 2;
        }
    };
    let patched = match patched_crates(&manifest) {
        Ok(names) => names,
        Err(error) => {
            eprintln!("[audit-publishable] {error}");
            return 2;
        }
    };
    let metadata = match resolved_metadata(root, false).or_else(|_| resolved_metadata(root, true)) {
        Ok(m) => m,
        Err(error) => {
            eprintln!("[audit-publishable] {error}");
            return 2;
        }
    };
    let plan = plan(&metadata, &patched);
    eprintln!(
        "[audit-publishable] pass 2: [patch.crates-io] = {}; {} fork-dependent, {} verifiable",
        patched.iter().cloned().collect::<Vec<_>>().join(", "),
        plan.fork_dependent.len(),
        plan.verify.len()
    );
    let fork_dependent: Vec<String> = plan
        .fork_dependent
        .iter()
        .map(ForkDependent::render)
        .collect();

    if plan.verify.is_empty() {
        eprintln!(
            "[audit-publishable] pass 3: no publishable member builds without the patch table"
        );
    } else {
        eprintln!(
            "[audit-publishable] pass 3: cargo {}",
            verify_args(&plan).join(" ")
        );
        match online_then_offline("verify-build", |offline| verify(root, &plan, offline)) {
            Ok(Some(mode)) => eprintln!("[audit-publishable] pass 3: {} members verify-built against registry dependencies{mode}", plan.verify.len()),
            Ok(None) => eprintln!("[audit-publishable] pass 3: INDEX UNREACHABLE (offline cache too cold to verify-build; undecided)"),
            Err(finding) => findings.push(finding),
        }
    }

    if !findings.is_empty() {
        eprintln!(
            "[audit-publishable] verdict: FAIL ({} findings)",
            findings.len() + fork_dependent.len()
        );
        for finding in findings.iter().chain(&fork_dependent) {
            eprintln!("  {finding}");
        }
        1
    } else if !fork_dependent.is_empty() {
        eprintln!("[audit-publishable] verdict: BLOCKED ({} members depend on the [patch.crates-io] forks; publish the forks, drop the patch table, rerun)", fork_dependent.len());
        for finding in &fork_dependent {
            eprintln!("  {finding}");
        }
        BLOCKED_EXIT
    } else {
        eprintln!("[audit-publishable] verdict: PASS");
        0
    }
}

/// The exit code of a BLOCKED run (`blocked_exit` in `scripts/legs.toml`).
pub const BLOCKED_EXIT: i32 = 4;

/// The archives of this run above the registry's upload cap.
fn size_findings(root: &Path) -> Result<Vec<String>, String> {
    Ok(oversized(&archive_sizes(root)?, MAX_UPLOAD_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_manifest_is_a_packaging_failure_not_a_network_one() {
        let stderr = "error: failed to prepare local package for uploading\n\nCaused by:\n  no matching package named `openapp-test-worker` found\n  location searched: crates.io index\n";
        assert!(
            matches!(classify(false, stderr, false), Verdict::PackagingFailed(e) if e.contains("openapp-test-worker"))
        );
        let unversioned = "error: all dependencies must have a version requirement specified when packaging.\ndependency `openapp-x` does not specify a version\n";
        assert!(matches!(
            classify(false, unversioned, false),
            Verdict::PackagingFailed(_)
        ));
    }

    #[test]
    fn an_unreachable_index_is_reported_distinctly() {
        let stderr = "error: failed to get `skia-safe` as a dependency of package `openapp-paint`\n\nCaused by:\n  failed to query replaced source registry `crates-io`\n\nCaused by:\n  download of config.json failed\n  [6] Couldn't resolve host name (Could not resolve host: index.crates.io)\n";
        assert!(matches!(
            classify(false, stderr, false),
            Verdict::IndexUnreachable(_)
        ));
        let cold = "error: no matching package named `winit` found\nlocation searched: `crates-io` index\nAs a reminder, you're using offline mode (--offline) which can sometimes cause surprising resolution failures";
        assert!(
            matches!(classify(false, cold, true), Verdict::IndexUnreachable(_)),
            "a cold offline cache is undecided"
        );
        assert!(
            matches!(classify(false, cold, false), Verdict::PackagingFailed(_)),
            "online, a missing package is a refusal"
        );
    }

    #[test]
    fn only_archives_over_the_cap_are_reported() {
        let sizes = [
            ("small-0.1.0.crate".to_owned(), 1024),
            ("exact-0.1.0.crate".to_owned(), MAX_UPLOAD_BYTES),
            ("big-0.1.0.crate".to_owned(), MAX_UPLOAD_BYTES + 1),
        ];
        let over = oversized(&sizes, MAX_UPLOAD_BYTES);
        assert!(
            over.len() == 1 && over[0].starts_with("big-0.1.0.crate"),
            "{over:?}"
        );
    }

    #[test]
    fn the_stage_never_writes_through_to_the_repository() {
        let base =
            std::env::temp_dir().join(format!("audit-publishable-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("ws");
        std::fs::create_dir_all(root.join("vendor/copy/src")).unwrap();
        std::fs::create_dir_all(root.join("target/old")).unwrap();
        let manifest = "[workspace]\nmembers = [\"a\"]\nexclude = [\"vendor/copy\"]\n";
        std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
        std::fs::write(root.join("Cargo.lock"), "version = 4\n").unwrap();
        std::fs::write(
            root.join("vendor/copy/Cargo.toml"),
            "[package]\nname = \"copy\"\n",
        )
        .unwrap();
        std::fs::write(root.join("target/old/artifact"), "x").unwrap();
        let copies = [PublishedCopy {
            name: "copy".into(),
            dir: root.join("vendor/copy"),
            publishable: true,
        }];
        let staged = stage(&root, &base.join("target"), &copies).expect("stage");
        // What cargo does in the stage: rewrite the lockfile in place.
        std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(staged.join("Cargo.lock"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, b"rewritten"))
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("Cargo.lock")).unwrap(),
            "version = 4\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("Cargo.toml")).unwrap(),
            manifest
        );
        let staged_manifest: toml::Table = std::fs::read_to_string(staged.join("Cargo.toml"))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            staged_manifest["workspace"]["members"]
                .as_array()
                .unwrap()
                .len(),
            2,
            "the copy is a staged member"
        );
        assert!(
            staged.join("vendor/copy/Cargo.toml").is_file(),
            "sources are mirrored"
        );
        assert!(
            !staged.join("target").exists(),
            "target directories are not mirrored"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn success_is_clean_whatever_cargo_printed() {
        assert_eq!(
            classify(true, "warning: manifest has no documentation\n", false),
            Verdict::Clean
        );
    }
}
