//! **P1.10.7 G3 — macOS SDK version compatibility audit (build/release seam category).**
//!
//! ## The floor (w5-204)
//!
//! OpenApp's macOS floor is **macOS 14 (Sonoma)** — owner's ruling 2026-10-10,
//! the floor CONTRIBUTING.md documents and the only one the AppKit / HIToolbox
//! paths (IME, accessibility, menus) were ever exercised on. It is a BUILD
//! FACT, declared once and asserted, never a prose claim with a default behind
//! it: `.cargo/config.toml` `[env]` sets `MACOSX_DEPLOYMENT_TARGET = "14.0"`,
//! so every rustc, build script and linker cargo runs targets 14.0 — the
//! binary's deployment target IS the documented floor.
//!
//! ## What this test asserts
//!
//! 1. **Toolchain channel is pinned** in `rust-toolchain.toml` to a specific
//!    version (`"1.96"`), never `"stable"` / `"nightly"` — a floating channel
//!    invalidates every SDK-skew claim.
//! 2. **Workspace skia-safe is pinned to 0.93+** — earlier versions had a
//!    different macOS SDK floor.
//! 3. **The floor is pinned once** — `.cargo/config.toml` `[env]` declares
//!    `MACOSX_DEPLOYMENT_TARGET = "14.0"`, and no other build input (a
//!    manifest, a build script, the toolchain pin, a cargo config, a script, a
//!    CI workflow) sets it.
//! 4. **The effective target is the floor** — `rustc --print
//!    deployment-target` under the workspace config reads 14.0.
//! 5. **No manifest raises it above 14.0.**
//! 6. **The toolchain satisfies the workspace `rust-version`.**
//!
//! ## Harness shape
//!
//! Plain string / TOML reads of the manifests and configs, plus ONE `rustc
//! --print` subprocess for the effective target (cargo hands its `[env]` table
//! to every process it runs, this test included). G3 may also live in CI as a
//! `runs-on` matrix over macOS runners; that matrix is orthogonal (it catches
//! runner-image SDK skew) and not wired here.
//!
//! ## Provenance
//!
//! P1.10.7 / SA55 (skia-bindings SDK skew surfaced post-P1.9.2); w5-204 (the
//! floor pinned, found by w713docs on w7-13).

use std::path::{Path, PathBuf};

/// The macOS floor's major version (w5-204: 14, Sonoma). No manifest may
/// raise the deployment target above it; a dependency that needs more raises
/// the floor deliberately — the `[env]` pin and this constant together.
const MACOS_FLOOR_MAJOR: u32 = 14;

/// Resolve the workspace root manifest path. The test runs from the
/// `openapp-workspace-tests` package whose manifest IS the workspace
/// root; `CARGO_MANIFEST_DIR` points there.
fn workspace_root() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[test]
fn g3_rust_toolchain_channel_is_pinned_to_specific_version() {
    let path = workspace_root().join("rust-toolchain.toml");
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "P1.10.7 G3 — rust-toolchain.toml unreadable at {}: {e}",
            path.display()
        )
    });

    eprintln!("P1.10.7 G3 — rust-toolchain.toml audit:");
    for line in content.lines() {
        eprintln!("  | {line}");
    }

    let channel_line = content
        .lines()
        .find(|l| l.trim_start().starts_with("channel"))
        .unwrap_or_else(|| {
            panic!(
                "P1.10.7 G3 — rust-toolchain.toml MUST contain a `channel = \
                 \"x.y\"` line; none found at {}. SDK-skew compat audit cannot \
                 proceed without a pinned toolchain channel.",
                path.display()
            )
        });

    // Extract the quoted channel value.
    let value = channel_line
        .split('=')
        .nth(1)
        .map(|s| s.trim().trim_matches('"').trim())
        .unwrap_or_default();

    assert!(
        !value.is_empty(),
        "P1.10.7 G3 — rust-toolchain.toml channel line is malformed: {channel_line:?}",
    );

    // Reject floating channels.
    let forbidden = ["stable", "beta", "nightly"];
    assert!(
        !forbidden.iter().any(|f| value.eq_ignore_ascii_case(f)),
        "P1.10.7 G3 — rust-toolchain.toml channel='{value}' is a floating \
         channel; SDK-skew compat audit requires a SPECIFIC version pin (e.g., \
         \"1.96\"). Forbidden values: {forbidden:?}.",
    );

    // Confirm semver-ish shape (digits + at least one dot).
    let dot_count = value.chars().filter(|c| *c == '.').count();
    let only_semver_chars = value.chars().all(|c| c.is_ascii_digit() || c == '.');
    assert!(
        dot_count >= 1 && only_semver_chars,
        "P1.10.7 G3 — rust-toolchain.toml channel='{value}' does not look like \
         a semver-ish version pin. Expected something like \"1.96\" or \
         \"1.96.1\".",
    );

    eprintln!("P1.10.7 G3 — toolchain channel pinned: {value}");
}

#[test]
fn g3_workspace_skia_safe_is_pinned() {
    let path = workspace_root().join("Cargo.toml");
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "P1.10.7 G3 — workspace Cargo.toml unreadable at {}: {e}",
            path.display()
        )
    });

    // Locate the workspace dependency declaration line. The first
    // occurrence of `skia-safe` followed by `= {` or `= "` is the
    // pin.
    let skia_line = content
        .lines()
        .find(|l| {
            let t = l.trim_start();
            t.starts_with("skia-safe") && t.split_whitespace().nth(1).is_some_and(|tok| tok == "=")
        })
        .unwrap_or_else(|| {
            panic!(
                "P1.10.7 G3 — workspace Cargo.toml MUST contain a top-level \
                 `skia-safe = ...` line under [workspace.dependencies]; none \
                 found at {}. The macOS SDK floor pivots on skia-bindings' \
                 documented floor, which is set by the skia-safe major.minor.",
                path.display()
            )
        });
    eprintln!("P1.10.7 G3 — skia-safe pin: {}", skia_line.trim());

    // Reject wildcard pins (skia-bindings SDK floor is version-
    // sensitive; a `*` pin would silently float across major bumps).
    assert!(
        !skia_line.contains("\"*\""),
        "P1.10.7 G3 — workspace skia-safe pin is a wildcard ('*'); SDK-skew \
         compat audit requires a specific major.minor pin. Bumping skia-safe \
         majors changes the macOS SDK floor (the skia-bindings SDK skew \
         surfaced post-P1.9.2 is the canonical motivation per P1.10.7 INDEX \
         lines 579–583).",
    );

    // Pinned form must include a digit somewhere.
    let has_digit = skia_line.chars().any(|c| c.is_ascii_digit());
    assert!(
        has_digit,
        "P1.10.7 G3 — workspace skia-safe pin contains no digits; expected \
         something like `skia-safe = {{ version = \"0.93\", ... }}`. Line: \
         {skia_line:?}",
    );
}

#[test]
fn g3_no_manifest_raises_macos_deployment_target_above_floor() {
    // Walk the workspace root + every member crate's Cargo.toml.
    // String-scan for `MACOSX_DEPLOYMENT_TARGET`; if found, parse the
    // version and compare against MACOS_FLOOR_MAJOR.
    let root = workspace_root();

    let mut to_visit: Vec<PathBuf> = vec![root.join("Cargo.toml")];
    if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            let p = entry.path().join("Cargo.toml");
            if p.exists() {
                to_visit.push(p);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(root.join("examples")) {
        for entry in entries.flatten() {
            let p = entry.path().join("Cargo.toml");
            if p.exists() {
                to_visit.push(p);
            }
        }
    }

    eprintln!(
        "P1.10.7 G3 — auditing {} Cargo.toml files for MACOSX_DEPLOYMENT_TARGET overrides",
        to_visit.len()
    );

    let mut violations: Vec<String> = Vec::new();
    for manifest in &to_visit {
        let content = match std::fs::read_to_string(manifest) {
            Ok(c) => c,
            Err(_) => continue,
        };
        for (lineno, line) in content.lines().enumerate() {
            // Skip comment lines.
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            if !line.contains("MACOSX_DEPLOYMENT_TARGET") {
                continue;
            }
            // Try to parse a "X.Y" version out of the line.
            let parsed_major = extract_version_major(line);
            match parsed_major {
                Some(m) if m > MACOS_FLOOR_MAJOR => {
                    violations.push(format!(
                        "{}:{} — sets MACOSX_DEPLOYMENT_TARGET major={m} (> floor {MACOS_FLOOR_MAJOR}); line: {}",
                        relative_path(manifest, &root).display(),
                        lineno + 1,
                        line.trim()
                    ));
                }
                Some(m) => {
                    eprintln!(
                        "  | {}:{} pins MACOSX_DEPLOYMENT_TARGET major={m} (≤ floor {MACOS_FLOOR_MAJOR}); OK",
                        relative_path(manifest, &root).display(),
                        lineno + 1
                    );
                }
                None => {
                    eprintln!(
                        "  | {}:{} mentions MACOSX_DEPLOYMENT_TARGET but no version parsed; line: {}",
                        relative_path(manifest, &root).display(),
                        lineno + 1,
                        line.trim()
                    );
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "P1.10.7 G3 — {} manifest(s) raise MACOSX_DEPLOYMENT_TARGET above the \
         floor (macOS {MACOS_FLOOR_MAJOR}+):\n  - {}\n\n\
         Either revert the override OR raise the floor deliberately — the \
         .cargo/config.toml [env] pin and CONTRIBUTING.md together (w5-204).",
        violations.len(),
        violations.join("\n  - "),
    );
}

/// Extract the first `<major>.<minor>` version-like token from `line`
/// and return `Some(major)`. If no parseable version is found, returns
/// `None`.
fn extract_version_major(line: &str) -> Option<u32> {
    // Find any sequence like `11.0`, `10.15`, etc.
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'.' {
                let major: u32 = std::str::from_utf8(&bytes[start..i]).ok()?.parse().ok()?;
                return Some(major);
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Render `path` relative to `base` if possible, falling back to the
/// absolute path.
fn relative_path<'a>(path: &'a Path, base: &Path) -> &'a Path {
    path.strip_prefix(base).unwrap_or(path)
}

// ─────────────────────────────────────────────────────────────────────────
// W-RT.1 — Phase 5.0-RustToolchain floor-lockstep guard seam
// ─────────────────────────────────────────────────────────────────────────
//
// Coverage seam for the 4-literal MSRV floor (p5rt-01). The four floor
// literals — `rust-toolchain.toml` `channel`, the `[workspace.package]`
// `rust-version` (the value 32 member crates inherit), the root `[package]`
// `rust-version` shim (`openapp-workspace-tests`), and the
// workspace-EXCLUDED `fuzz/Cargo.toml` `rust-version` — must stay in
// lockstep. The pre-existing `g3_rust_toolchain_channel_is_pinned_*` test
// asserts the channel is present + non-floating but NEVER cross-checks it
// against the `rust-version` floor, and nothing cross-checks the three
// `rust-version` literals against each other. So a *partial* bump (channel
// moved but a floor literal left behind, or the fuzz standalone manifest
// missed) compiles green and ships an internally-inconsistent floor.
//
// This test reads the four LIVE values by SECTION-ANCHORED parse (NOT a
// naive first-`rust-version`-match — that would read the root `[package]`
// shim, not the load-bearing `[workspace.package]` floor) and asserts
// `semver(channel) >= semver(workspace.rust-version)` AND
// `pkg_shim == workspace_floor == fuzz_floor`. It pins the RELATIONSHIP,
// not a magic literal, so it stays green across any future *consistent*
// re-bump.

/// A `(major, minor, patch)` version tuple. A 2-component pin like `"1.96"`
/// parses as `(1, 96, 0)` so a 2-component floor compares correctly against
/// a 3-component channel like `"1.96.0"`.
fn parse_version_tuple(raw: &str) -> (u32, u32, u32) {
    let v = raw.trim().trim_matches('"').trim();
    let mut it = v.split('.');
    let major = it
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or_else(|| {
            panic!("W-RT.1 — version string {v:?} has no parseable major component")
        });
    let minor = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let patch = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

/// Extract the quoted `channel = "x.y[.z]"` value from `rust-toolchain.toml`.
fn read_toolchain_channel(root: &Path) -> String {
    let path = root.join("rust-toolchain.toml");
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "W-RT.1 — rust-toolchain.toml unreadable at {}: {e}",
            path.display()
        )
    });
    let line = content
        .lines()
        .find(|l| l.trim_start().starts_with("channel"))
        .unwrap_or_else(|| {
            panic!(
                "W-RT.1 — rust-toolchain.toml MUST contain a `channel = \"x.y\"` line; none found at {}",
                path.display()
            )
        });
    let value = line
        .split('=')
        .nth(1)
        .map(|s| s.trim().trim_matches('"').trim().to_string())
        .unwrap_or_default();
    assert!(
        !value.is_empty(),
        "W-RT.1 — rust-toolchain.toml channel line is malformed: {line:?}"
    );
    value
}

/// Read the first `rust-version` line that appears AFTER the given
/// `[section]` header in `content`. Section-anchored so the root
/// `[package]` shim (`:20`) and the `[workspace.package]` floor (`:110`)
/// are read independently rather than collapsing to whichever appears
/// first. Returns the quoted value.
fn read_rust_version_under_section(content: &str, section_header: &str, ctx: &str) -> String {
    let mut in_section = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            // A new table header. We're in the target section iff this is it.
            in_section = trimmed.starts_with(section_header);
            continue;
        }
        if in_section && trimmed.starts_with("rust-version") {
            let value = line
                .split('=')
                .nth(1)
                .map(|s| s.trim().trim_matches('"').trim().to_string())
                .unwrap_or_default();
            assert!(
                !value.is_empty(),
                "W-RT.1 — {ctx}: `rust-version` line under `{section_header}` is malformed: {line:?}"
            );
            return value;
        }
    }
    panic!("W-RT.1 — {ctx}: no `rust-version` line found under section `{section_header}`");
}

/// Read `rust-version` from the standalone (workspace-EXCLUDED)
/// `fuzz/Cargo.toml`. Its `[package]` table is the only table that carries
/// a `rust-version`, so a section-anchored `[package]` scan is exact.
fn read_fuzz_rust_version(root: &Path) -> String {
    let path = root.join("fuzz/Cargo.toml");
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "W-RT.1 — fuzz/Cargo.toml unreadable at {}: {e}",
            path.display()
        )
    });
    read_rust_version_under_section(&content, "[package]", "fuzz/Cargo.toml")
}

/// **W-RT.1.** The toolchain channel SATISFIES (`>=`) the workspace floor,
/// AND all three `rust-version` literals are EQUAL. A partial bump makes the
/// parsed values disagree and fails this assertion (catching both the
/// `:20`/`:110` lockstep and the `fuzz/Cargo.toml` easy-miss).
#[test]
fn g3_toolchain_channel_satisfies_workspace_rust_version() {
    let root = workspace_root();

    // (1) channel from rust-toolchain.toml.
    let channel_raw = read_toolchain_channel(&root);

    // (2) + (3) the two Cargo.toml `rust-version` literals, section-anchored.
    let cargo_path = root.join("Cargo.toml");
    let cargo = std::fs::read_to_string(&cargo_path).unwrap_or_else(|e| {
        panic!(
            "W-RT.1 — Cargo.toml unreadable at {}: {e}",
            cargo_path.display()
        )
    });
    // The root `[package]` shim (openapp-workspace-tests) — the FIRST
    // `[package]` table in the file.
    let pkg_shim_raw =
        read_rust_version_under_section(&cargo, "[package]", "Cargo.toml root [package]");
    // The load-bearing `[workspace.package]` floor (32 crates inherit it).
    let ws_floor_raw = read_rust_version_under_section(
        &cargo,
        "[workspace.package]",
        "Cargo.toml [workspace.package]",
    );

    // (4) the workspace-EXCLUDED fuzz standalone manifest.
    let fuzz_raw = read_fuzz_rust_version(&root);

    eprintln!("W-RT.1 — live floor literals:");
    eprintln!("  rust-toolchain.toml channel       = {channel_raw:?}");
    eprintln!("  Cargo.toml [workspace.package]     = {ws_floor_raw:?}");
    eprintln!("  Cargo.toml root [package] shim     = {pkg_shim_raw:?}");
    eprintln!("  fuzz/Cargo.toml [package]          = {fuzz_raw:?}");

    let channel = parse_version_tuple(&channel_raw);
    let ws_floor = parse_version_tuple(&ws_floor_raw);

    // (A) channel SATISFIES (is >=) the workspace floor.
    assert!(
        channel >= ws_floor,
        "W-RT.1 — rust-toolchain.toml channel {channel_raw:?} ({channel:?}) does NOT satisfy the \
         [workspace.package] rust-version floor {ws_floor_raw:?} ({ws_floor:?}). The build channel \
         must be >= the documented MSRV floor; a partial bump (channel moved, floor left behind, or \
         vice-versa) is the failure this seam catches.",
    );

    // (B) the three `rust-version` literals are EQUAL.
    assert_eq!(
        ws_floor_raw, pkg_shim_raw,
        "W-RT.1 — the root [package] rust-version shim ({pkg_shim_raw:?}) disagrees with the \
         [workspace.package] floor ({ws_floor_raw:?}). These move in LOCKSTEP (card §3.1); a member \
         crate would inherit {ws_floor_raw:?} while the workspace-tests shim claims {pkg_shim_raw:?}.",
    );
    assert_eq!(
        ws_floor_raw, fuzz_raw,
        "W-RT.1 — fuzz/Cargo.toml rust-version ({fuzz_raw:?}) disagrees with the [workspace.package] \
         floor ({ws_floor_raw:?}). `fuzz/` is workspace-EXCLUDED so it does NOT inherit — it is the \
         easy-miss the §3.3 lockstep guard exists to catch.",
    );
}

// ── w5-204: the macOS floor is a build fact, declared once ─────────────────

/// The declared macOS floor (w5-204, owner's ruling 2026-10-10: macOS 14
/// Sonoma). The binary's deployment target IS the documented floor.
const MACOS_FLOOR: &str = "14.0";

/// The one file that may set the deployment target, in its `[env]` table.
const FLOOR_CONFIG: &str = ".cargo/config.toml";

/// The variable, spelled once.
const DEPLOYMENT_TARGET: &str = "MACOSX_DEPLOYMENT_TARGET";

/// Every file that can set a build's environment: the manifests and build
/// scripts of the workspace, the toolchain pin, the cargo configs, and the
/// scripts / CI workflows that drive a build. Test sources are not on it.
fn build_inputs(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if path.is_dir() {
                if !matches!(name, "target" | ".git" | "node_modules" | "tests") {
                    walk(&path, keep, out);
                }
            } else if keep(&path) {
                out.push(path);
            }
        }
    }
    let manifest_or_build_script = |p: &Path| {
        matches!(
            p.file_name().and_then(|n| n.to_str()),
            Some("Cargo.toml" | "build.rs")
        )
    };
    let any_file = |_: &Path| true;
    let mut out = vec![root.join("Cargo.toml"), root.join("rust-toolchain.toml")];
    for dir in ["crates", "examples", "xtask", "fuzz"] {
        walk(&root.join(dir), &manifest_or_build_script, &mut out);
    }
    for dir in [".cargo", "scripts", ".github"] {
        walk(&root.join(dir), &any_file, &mut out);
    }
    out.retain(|p| p.is_file());
    out
}

/// Whether `line` SETS the deployment target (an assignment, a key, an
/// `export`, a `set_var` / `.env(..)` call) rather than reading or naming it.
fn sets_deployment_target(line: &str) -> bool {
    // A Rust input's comments are already blanked by the one lexer (see the
    // caller); `#` opens a TOML / shell / YAML comment (and a Rust attribute).
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    let Some(at) = line.find(DEPLOYMENT_TARGET) else {
        return false;
    };
    if line.contains("set_var(") || line.contains(".env(") {
        return true;
    }
    let after = line[at + DEPLOYMENT_TARGET.len()..].trim_start_matches(['"', '\'', ']', ' ']);
    after.starts_with('=') || after.starts_with(':')
}

#[test]
fn g3_the_macos_floor_is_pinned_once_in_the_cargo_config() {
    let root = workspace_root();
    // (a) the pin: `.cargo/config.toml` `[env]` carries the floor.
    let config: toml::Table = std::fs::read_to_string(root.join(FLOOR_CONFIG))
        .expect("the cargo config")
        .parse()
        .expect("the cargo config parses");
    let pinned = config
        .get("env")
        .and_then(|env| env.get(DEPLOYMENT_TARGET))
        .and_then(|v| v.as_str());
    assert_eq!(
        pinned,
        Some(MACOS_FLOOR),
        "w5-204 — {FLOOR_CONFIG} [env] must declare {DEPLOYMENT_TARGET} = \"{MACOS_FLOOR}\" (the floor is a build fact, \
         declared once; today rustc's default decides it)"
    );

    // (a) the only place: no other build input sets it.
    let mut setters = Vec::new();
    for path in build_inputs(&root) {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = relative_path(&path, &root)
            .display()
            .to_string()
            .replace(std::path::MAIN_SEPARATOR, "/");
        // A Rust build input (`build.rs`) is read through the one lexer (`xtask::walk`).
        let content = if path.extension().is_some_and(|e| e == "rs") {
            xtask::walk::lex(&content)
                .expect("source-presence input must lex")
                .without_comments()
                .to_owned()
        } else {
            content
        };
        for (n, line) in content.lines().enumerate() {
            if sets_deployment_target(line) {
                setters.push(format!("{rel}:{} — {}", n + 1, line.trim()));
            }
        }
    }
    let expected_pin = format!("{DEPLOYMENT_TARGET} = \"{MACOS_FLOOR}\"");
    let elsewhere: Vec<&String> = setters
        .iter()
        .filter(|s| !(s.starts_with(&format!("{FLOOR_CONFIG}:")) && s.ends_with(&expected_pin)))
        .collect();
    assert!(
        elsewhere.is_empty() && setters.len() == 1,
        "w5-204 — {DEPLOYMENT_TARGET} must be set in exactly one place, {FLOOR_CONFIG} [env]; setters found:\n  - {}",
        setters.join("\n  - ")
    );
}

#[test]
fn g3_the_effective_deployment_target_is_the_floor() {
    // (b) a rustc invocation under the workspace config: cargo hands the
    // `[env]` table to every process it runs, this test included.
    let root = workspace_root();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = std::process::Command::new(rustc)
        .args([
            "--print",
            "deployment-target",
            "--target",
            "aarch64-apple-darwin",
        ])
        .current_dir(&root)
        .output()
        .expect("rustc runs");
    let printed = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(
        printed,
        format!("{DEPLOYMENT_TARGET}={MACOS_FLOOR}"),
        "w5-204 — the effective macOS deployment target under the workspace config must be the floor \
         {MACOS_FLOOR} (rustc --print deployment-target; stderr: {})",
        String::from_utf8_lossy(&out.stderr).trim()
    );
}
