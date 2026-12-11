//! `cargo xtask hot <app-dir> [--print] [-- <dx args>]` — run an app under
//! `dx serve --hot-patch` (hot reload tier 3) with the settings patching needs.
//!
//! The command it runs, flag by flag (an app outside this repository can run
//! the same `dx` line directly; `--print` writes it out without running it):
//!
//! - `dx serve --hot-patch`: build and launch the app, then recompile and patch
//!   changed functions into the running process on every save.
//! - `--platform <macos|linux|windows>`: the desktop platform of this host.
//! - `--always-on-top false`: `dx` otherwise pins the app window above every
//!   other window while it serves.
//! - `--rustc-args=-Cincremental=<app>/target/hot-patch-incremental`: the tip
//!   crate builds incrementally, because a patch recompiles it on every save.
//!   The flag is passed whatever the app's `[profile.dev]` says: an
//!   `incremental = true` there is switched off by `CARGO_INCREMENTAL=0` in the
//!   environment, and the flag is not.
//! - `--features hot-patch`: passed when the app declares that feature (it
//!   turns on the framework's patch hooks).
//! - `CARGO_TARGET_DIR=<app>/target` (environment): `dx` loads only the rlibs
//!   under the app's own directory into the patchable binary, so the target
//!   directory sits under the app.
//!
//! The layout it requires:
//! - the app is its OWN workspace: inside a larger one, `dx`'s patch replay walks
//!   the whole dependency graph, and a graph with dev-dependency cycles fails
//!   every patch;
//! - the UI compiles into the BIN target: `dx` never recompiles the tip
//!   package's lib target, so edits there are silently not patched;
//! - the `dx` on PATH is the release the pinned `subsecond` speaks to.
//!
//! [`plan`](crate::hot::plan) checks the layout and builds the command;
//! [`command_line`](crate::hot::command_line) renders it;
//! [`run_with_args`](crate::hot::run_with_args) checks `dx` and runs it in the
//! foreground, or prints it.

use std::path::{Path, PathBuf};

/// The `dx` invocation for one app.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// Directory `dx` runs in (the app's).
    pub cwd: PathBuf,
    /// Arguments after `dx`.
    pub args: Vec<String>,
    /// Environment `dx` (and the cargo it runs) needs.
    pub env: Vec<(String, String)>,
}

/// The `--platform` value for `dx` on `os` (`std::env::consts::OS`).
pub fn platform(os: &str) -> Result<&'static str, String> {
    match os {
        "macos" => Ok("macos"),
        "linux" => Ok("linux"),
        "windows" => Ok("windows"),
        other => Err(format!("hot patching has no dx platform for `{other}`")),
    }
}

/// Check `app`'s layout and build its `dx serve --hot-patch` command.
/// `extra` goes to `dx` as given.
pub fn plan(app: &Path, os: &str, extra: &[String]) -> Result<Plan, String> {
    let manifest_path = app.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let manifest: toml::Table = text
        .parse()
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    if manifest.get("package").and_then(|p| p.as_table()).is_none() {
        return Err(format!(
            "{}: not a package (hot patching runs one app)",
            manifest_path.display()
        ));
    }
    if !manifest.contains_key("workspace") {
        return Err(format!(
            "{}: give the app its own `[workspace]` table. Inside a larger workspace dx replays the \
             app's workspace dependents on every patch, and this repository's graph has \
             dev-dependency cycles dx rejects (\"Cycle in workspace dependency graph\").",
            manifest_path.display()
        ));
    }
    if manifest.contains_key("lib") || app.join("src/lib.rs").is_file() {
        return Err(format!(
            "{}: the package has a lib target. dx patches only the bin target and never recompiles \
             the package's own lib, so edits there would silently not apply: compile the UI into \
             the bin (`mod ui;` in src/main.rs).",
            manifest_path.display()
        ));
    }
    let has_feature = manifest
        .get("features")
        .and_then(|f| f.get("hot-patch"))
        .is_some();
    let target = app.join("target");
    let mut args: Vec<String> = vec![
        "serve".into(),
        "--hot-patch".into(),
        "--platform".into(),
        platform(os)?.into(),
        "--always-on-top".into(),
        "false".into(),
        format!(
            "--rustc-args=-Cincremental={}",
            target.join("hot-patch-incremental").display()
        ),
    ];
    if has_feature {
        args.extend(["--features".into(), "hot-patch".into()]);
    }
    args.extend(extra.iter().cloned());
    Ok(Plan {
        cwd: app.to_path_buf(),
        args,
        env: vec![("CARGO_TARGET_DIR".into(), target.display().to_string())],
    })
}

/// `plan` as one shell line: its environment, then `dx` and its arguments, each
/// quoted when it needs to be, with a `cd` into the app directory first.
pub fn command_line(plan: &Plan) -> String {
    fn quote(word: &str) -> String {
        if !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c))
        {
            word.to_owned()
        } else {
            format!("'{}'", word.replace('\'', "'\\''"))
        }
    }
    let mut words = vec![
        "cd".to_owned(),
        quote(&plan.cwd.display().to_string()),
        "&&".to_owned(),
    ];
    words.extend(
        plan.env
            .iter()
            .map(|(key, value)| format!("{key}={}", quote(value))),
    );
    words.push("dx".to_owned());
    words.extend(plan.args.iter().map(|arg| quote(arg)));
    words.join(" ")
}

/// The `subsecond` version `Cargo.lock` pins (the `dx` release must match).
pub fn pinned_subsecond(lockfile: &str) -> Option<String> {
    let lock: toml::Table = lockfile.parse().ok()?;
    lock.get("package")?.as_array()?.iter().find_map(|p| {
        (p.get("name")?.as_str()? == "subsecond")
            .then(|| p.get("version")?.as_str().map(str::to_owned))?
    })
}

/// `cargo xtask hot <app-dir> [--print] [-- <dx args>]`. `--print` (before
/// the `--`) writes [`command_line`] to stdout and runs nothing.
pub fn run_with_args(args: &[String]) -> i32 {
    let split = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    let print = args[..split].iter().any(|arg| arg == "--print");
    let args: Vec<String> = args[..split]
        .iter()
        .filter(|arg| *arg != "--print")
        .chain(&args[split..])
        .cloned()
        .collect();
    let (app, extra) = match args.split_first() {
        Some((app, rest)) => (
            PathBuf::from(app),
            rest.strip_prefix(&["--".to_owned()])
                .unwrap_or(rest)
                .to_vec(),
        ),
        None => {
            eprintln!("usage: cargo xtask hot <app-dir> [--print] [-- <dx serve args>]");
            return 2;
        }
    };
    let app = app.canonicalize().unwrap_or(app);
    let plan = match plan(&app, std::env::consts::OS, &extra) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("xtask hot: {error}");
            return 1;
        }
    };
    if print {
        println!("{}", command_line(&plan));
        return 0;
    }
    let lock = std::fs::read_to_string(app.join("Cargo.lock"))
        .or_else(|_| {
            std::fs::read_to_string(crate::walk::resolve_workspace_root().join("Cargo.lock"))
        })
        .unwrap_or_default();
    let dx = std::process::Command::new("dx").arg("--version").output();
    match (dx, pinned_subsecond(&lock)) {
        (Err(_), pinned) => {
            let version = pinned
                .as_deref()
                .unwrap_or("<the pinned subsecond version>");
            eprintln!("xtask hot: `dx` is not on PATH. Install it with `cargo install dioxus-cli --version {version} --locked`.");
            return 1;
        }
        (Ok(out), Some(pinned)) if !String::from_utf8_lossy(&out.stdout).contains(&pinned) => {
            eprintln!(
                "xtask hot: dx reports `{}` but subsecond is pinned at {pinned}; patches need the matching release \
                 (`cargo install dioxus-cli --version {pinned} --locked`).",
                String::from_utf8_lossy(&out.stdout).trim()
            );
            return 1;
        }
        _ => {}
    }
    eprintln!(
        "xtask hot: dx {} (in {})",
        plan.args.join(" "),
        plan.cwd.display()
    );
    let status = std::process::Command::new("dx")
        .args(&plan.args)
        .current_dir(&plan.cwd)
        .envs(plan.env.iter().cloned())
        .status();
    match status {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("xtask hot: dx: {error}");
            1
        }
    }
}
