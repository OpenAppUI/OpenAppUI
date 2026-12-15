//! §3.10 CONFORMANCE — Seam-map rows 65 (G3) + 66 (G4): build/release
//! manifest pins audited cross-crate at the workspace root.
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)",
//! rows 65 + 66.
//!
//! DOC-CLAIMED CONTRACTS:
//!   Row 66 (G4): "Phase 1.9 P1.9.3 verified `[profile.release]` pins
//!   (`opt-level=3`, `lto="thin"`, `codegen-units=1`, `strip=true`) at
//!   workspace `Cargo.toml` ... for each of the four canonical keys,
//!   asserts the value matches the expected literal."
//!   Row 65 (G3): "(a) toolchain channel is a specific version (rejects
//!   floating `stable` / `nightly`); (b) workspace skia-safe is digit-
//!   pinned (rejects wildcards)."
//!
//! These are pure-text audits of the workspace manifest + toolchain
//! pin — a cross-crate concern (the whole workspace builds under these),
//! filed at the workspace root by the seam matrix
//! (`tests/seam_build_release_g{3,4}.rs`). Reading the manifest at test
//! time keeps the conformance assertion honest (it pins the LIVE value,
//! not a copy).

use std::path::PathBuf;

/// Resolve the workspace-root `Cargo.toml`. CARGO_MANIFEST_DIR for the
/// `openapp-workspace-tests` package IS the workspace root.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_root(file: &str) -> String {
    let path = workspace_root().join(file);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("ARCH §3.10 rows 65/66: could not read {path:?}: {e}"))
}

/// Extract the body of `[profile.release]` (lines up to the next
/// top-level `[section]`).
fn profile_release_body(manifest: &str) -> String {
    let mut out = String::new();
    let mut in_section = false;
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            if in_section {
                break;
            }
            in_section = trimmed.starts_with("[profile.release]");
            continue;
        }
        if in_section {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Row 66 (G4) — DOC FEATURE: the four `[profile.release]` pins match
/// their canonical literals. The measured perf budget
/// (`phase1_9_perf_baseline.rs`) assumes these four; G4 prevents drift.
///
/// CONFORMANT → GREEN. Cargo.toml `[profile.release]` carries
/// `opt-level=3`, `lto="thin"`, `codegen-units=1`, `strip=true`.
#[test]
fn g4_profile_release_carries_four_canonical_pins() {
    let manifest = read_root("Cargo.toml");
    let body = profile_release_body(&manifest);
    assert!(
        !body.is_empty(),
        "ARCH §3.10 row 66 (G4): [profile.release] section MUST exist in the \
         workspace Cargo.toml"
    );

    let normalized: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let expected: &[(&str, &str)] = &[
        ("opt-level", "opt-level=3"),
        ("lto", "lto=\"thin\""),
        ("codegen-units", "codegen-units=1"),
        ("strip", "strip=true"),
    ];
    for (key, literal) in expected {
        let want: String = literal.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            normalized.contains(&want),
            "ARCH §3.10 row 66 (G4): [profile.release] MUST pin `{key}` as `{literal}` \
             (the perf-baseline budget assumes it). Section body:\n{body}"
        );
    }
}

/// Row 65 (G3) sub-contract (a) — DOC FEATURE: "toolchain channel is a
/// specific version (rejects floating `stable` / `nightly`)".
///
/// CONFORMANT → GREEN. rust-toolchain.toml channel = "1.96".
#[test]
fn g3_toolchain_channel_is_digit_pinned_not_floating() {
    let toolchain = read_root("rust-toolchain.toml");
    let channel_line = toolchain
        .lines()
        .find(|l| l.trim_start().starts_with("channel"))
        .unwrap_or_else(|| {
            panic!("ARCH §3.10 row 65 (G3): rust-toolchain.toml MUST declare a `channel` pin")
        });
    let value = channel_line
        .split('=')
        .nth(1)
        .map(|v| v.trim().trim_matches('"'))
        .unwrap_or("");
    assert!(
        !value.is_empty() && value.chars().next().is_some_and(|c| c.is_ascii_digit()),
        "ARCH §3.10 row 65 (G3): toolchain channel MUST be a specific version (digit-led, \
         e.g. `1.96`), NOT a floating `stable`/`nightly`. Got `{value}`"
    );
}

/// Row 65 (G3) sub-contract (b) — DOC FEATURE: "workspace skia-safe is
/// digit-pinned (rejects wildcards — skia-bindings SDK floor is
/// version-sensitive)".
///
/// CONFORMANT → GREEN. `[workspace.dependencies] skia-safe = { version
/// = "0.97", ... }`.
#[test]
fn g3_workspace_skia_safe_is_digit_pinned_not_wildcard() {
    let manifest = read_root("Cargo.toml");
    let line = manifest
        .lines()
        .find(|l| {
            let t = l.trim_start();
            t.starts_with("skia-safe") && t.contains("version")
        })
        .unwrap_or_else(|| {
            panic!(
                "ARCH §3.10 row 65 (G3): workspace Cargo.toml MUST declare a versioned \
                 skia-safe workspace dependency"
            )
        });
    // Extract the version literal.
    let version = line
        .split("version")
        .nth(1)
        .and_then(|rest| rest.split('"').nth(1))
        .unwrap_or("");
    // `=0.158.0` is an exact pin (the published openapp-skia-safe copy whose
    // archives are keyed on its version): stricter than a digit-led caret
    // requirement, so the `=` is the one operator accepted before the digits.
    let digits = version.strip_prefix('=').unwrap_or(version);
    assert!(
        digits.chars().next().is_some_and(|c| c.is_ascii_digit()),
        "ARCH §3.10 row 65 (G3): skia-safe version MUST be digit-pinned (e.g. `0.97`, or \
         exactly `=0.158.0`), NOT a wildcard `*` or a range. Got `{version}` in line `{line}`"
    );
    assert!(
        !version.contains('*'),
        "ARCH §3.10 row 65 (G3): skia-safe version MUST NOT contain a wildcard. Got `{version}`"
    );
}
