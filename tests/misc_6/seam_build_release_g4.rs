//! **P1.10.7 G4 — Release-profile preserved invariants (build/release seam category).**
//!
//! ## What this test asserts
//!
//! Parses the workspace `Cargo.toml` and asserts that the
//! `[profile.release]` table still contains the four canonical pins
//! locked in by Phase 1.9 P1.9.3:
//!
//! - `opt-level = 3`
//! - `lto = "thin"`
//! - `codegen-units = 1`
//! - `strip = true`
//!
//! ## Why these four
//!
//! Per `Cargo.toml` lines 330–334 (the live values at this commit):
//!
//! ```toml
//! [profile.release]
//! opt-level    = 3
//! lto          = "thin"
//! codegen-units = 1
//! strip        = true
//! ```
//!
//! These are not arbitrary — `phase1_9_perf_baseline.rs` measures
//! against these settings. A regression that flips any of them
//! (e.g., `lto = false` for faster compile times) silently
//! invalidates every measured perf claim downstream:
//!
//! - `opt-level = 3` — full opt; rustc inlines + vectorizes.
//! - `lto = "thin"` — link-time optimization across crates; v0.1
//!   ships at "thin" because "fat" LTO regressed compile times
//!   without measurable runtime gain on the Phase 1.9 baseline.
//! - `codegen-units = 1` — single codegen unit; rustc can perform
//!   whole-crate optimization passes that disappear at codegen-units
//!   > 1.
//! - `strip = true` — strip debug symbols; smaller binaries +
//!   measurably faster startup on macOS (verified by the Phase 1.8
//!   smoke ship-gate's wall-clock budget).
//!
//! ## Choice of harness shape
//!
//! Per the P1.10.7 card spec: "G4 parses `Cargo.toml` and asserts
//! the four release-profile keys. Standard regex or toml-rs parse."
//!
//! G4 ships as a Rust integration test that PARSES `Cargo.toml` via a
//! thin string scan (no toml-rs dependency added — see G3 for the
//! same rationale). The scan scope is bounded:
//!
//! 1. Locate the `[profile.release]` section header.
//! 2. Capture lines until the next section header (`[`-prefixed) OR
//!    EOF.
//! 3. For each of the four canonical keys, find the line and check
//!    the value matches the expected literal.
//!
//! ## What this catches
//!
//! - Direct edits to `[profile.release]` that drop or relax a key.
//! - "Optimization budget" experiments shipped without atomic
//!   perf-baseline re-measurement.
//! - Accidental deletion of the section (e.g., via merge conflict).
//!
//! What this does NOT catch (out of scope):
//!
//! - Per-package overrides (`[profile.release.package.foo]`) that
//!   relax settings for a specific dep. Those are intentional escape
//!   hatches — but adding one requires a P1.10.x card, not a stealth
//!   manifest tweak. (G4 only audits the workspace-default
//!   `[profile.release]`; per-package overrides are NOT touched.)
//! - Cargo's own default-value drift (e.g., a future cargo MSRV bump
//!   changes the meaning of `lto = "thin"`). This is a cargo-level
//!   contract; G4 trusts cargo.
//!
//! ## Cost
//!
//! ~1 ms wall-clock; no subprocess, single-file string scan.
//!
//! ## Provenance
//!
//! P1.10.7 / SA55. Per INDEX lines 584–589: "Phase 1.9 P1.9.3
//! confirmed the release profile was already correctly tuned;
//! Phase 1.10's contract is this stays so."

use std::path::PathBuf;

/// Resolve the workspace root manifest. Same convention as G3.
fn workspace_cargo_toml() -> PathBuf {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    manifest_dir.join("Cargo.toml")
}

/// Extract the body of a top-level TOML section. Returns the
/// substring from the line AFTER `[<section_name>]` up to (exclusive)
/// the next `[`-prefixed header or EOF. Sub-tables like
/// `[profile.release.package.foo]` are NOT considered the same
/// section — they get their own header.
fn extract_section<'a>(content: &'a str, section_name: &str) -> Option<&'a str> {
    let header = format!("[{section_name}]");
    let header_pos = content.find(&header)?;
    let after_header = &content[header_pos + header.len()..];

    // Skip the rest of the header line (the `\n`).
    let body_start = match after_header.find('\n') {
        Some(nl) => nl + 1,
        None => return Some(""),
    };
    let body = &after_header[body_start..];

    // Find the next `\n[` (start of next section).
    let mut end = body.len();
    let bytes = body.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\n' && bytes[i + 1] == b'[' {
            end = i + 1;
            break;
        }
        i += 1;
    }
    Some(&body[..end])
}

/// Find the value associated with `key` in `body`. Returns the
/// trimmed substring AFTER the `=` and any trailing-comment trim.
/// Comment-only lines (`# ...`) are skipped.
fn find_key_value<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        // Match `<key>` followed by whitespace + `=`.
        if !trimmed.starts_with(key) {
            continue;
        }
        let after_key = &trimmed[key.len()..];
        let after_key_trim = after_key.trim_start();
        if !after_key_trim.starts_with('=') {
            continue;
        }
        let after_eq = &after_key_trim[1..];

        // Strip any inline `# ...` comment.
        let value_str = match after_eq.find('#') {
            Some(c) => &after_eq[..c],
            None => after_eq,
        };
        return Some(value_str.trim());
    }
    None
}

#[test]
fn g4_release_profile_opt_level_is_3() {
    let path = workspace_cargo_toml();
    let content = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "P1.10.7 G4 — Cargo.toml unreadable at {}: {e}",
            path.display()
        )
    });

    let body = extract_section(&content, "profile.release").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `[profile.release]` section missing from {}. \
             The four release-profile invariants are unverifiable without \
             the section present.",
            path.display()
        )
    });
    eprintln!("P1.10.7 G4 — [profile.release] body audited:\n{body}");

    let value = find_key_value(body, "opt-level").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `opt-level` key missing from `[profile.release]` in \
             {}. v0.1 contract: opt-level = 3 (Phase 1.9 P1.9.3 perf baseline).",
            path.display()
        )
    });
    assert_eq!(
        value, "3",
        "P1.10.7 G4 — `[profile.release] opt-level` is `{value}`; expected `3`. \
         Lowering opt-level invalidates `phase1_9_perf_baseline.rs`'s measured \
         budget; raising it (e.g., to a non-existent value) is a typo.",
    );
}

#[test]
fn g4_release_profile_lto_is_thin() {
    let path = workspace_cargo_toml();
    let content = std::fs::read_to_string(&path).expect("Cargo.toml readable");
    let body = extract_section(&content, "profile.release").expect("[profile.release] present");

    let value = find_key_value(body, "lto").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `lto` key missing from `[profile.release]`. v0.1 \
             contract: lto = \"thin\" (Phase 1.9 perf baseline)."
        )
    });
    assert_eq!(
        value, "\"thin\"",
        "P1.10.7 G4 — `[profile.release] lto` is `{value}`; expected `\"thin\"`. \
         Phase 1.9 P1.9.3 evaluated `lto = \"fat\"` and rejected it (compile \
         time regression with no measurable runtime gain on the baseline). \
         `lto = false` is a release-quality regression; G4 catches the drift."
    );
}

#[test]
fn g4_release_profile_codegen_units_is_1() {
    let path = workspace_cargo_toml();
    let content = std::fs::read_to_string(&path).expect("Cargo.toml readable");
    let body = extract_section(&content, "profile.release").expect("[profile.release] present");

    let value = find_key_value(body, "codegen-units").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `codegen-units` key missing from `[profile.release]`. \
             v0.1 contract: codegen-units = 1."
        )
    });
    assert_eq!(
        value, "1",
        "P1.10.7 G4 — `[profile.release] codegen-units` is `{value}`; expected \
         `1`. codegen-units > 1 disables whole-crate optimization passes that \
         the Phase 1.9 perf baseline relies on."
    );
}

#[test]
fn g4_release_profile_strip_is_true() {
    let path = workspace_cargo_toml();
    let content = std::fs::read_to_string(&path).expect("Cargo.toml readable");
    let body = extract_section(&content, "profile.release").expect("[profile.release] present");

    let value = find_key_value(body, "strip").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `strip` key missing from `[profile.release]`. v0.1 \
             contract: strip = true (smaller binary, faster startup on macOS)."
        )
    });
    assert_eq!(
        value, "true",
        "P1.10.7 G4 — `[profile.release] strip` is `{value}`; expected `true`. \
         strip = false ships debug symbols in release binaries — measurably \
         slower startup on macOS, larger binary. The P1.8 smoke ship-gate's \
         wall-clock budget assumes strip = true."
    );
}

#[test]
fn g4_release_profile_full_section_witness() {
    // Witness test: print the full [profile.release] section to
    // stderr so CI logs include the live values for forensic
    // diffing. No assertion beyond "section exists" — the four
    // invariant tests above carry the load-bearing assertions.
    let path = workspace_cargo_toml();
    let content = std::fs::read_to_string(&path).expect("Cargo.toml readable");
    let body = extract_section(&content, "profile.release").unwrap_or_else(|| {
        panic!(
            "P1.10.7 G4 — `[profile.release]` section missing entirely from {}. \
             G4_FULL_SECTION witness cannot be emitted.",
            path.display()
        )
    });
    eprintln!("P1.10.7 G4 FULL_SECTION witness — current [profile.release] body:\n{body}");
    // Sanity-only assertion: body is non-empty.
    assert!(
        !body.trim().is_empty(),
        "P1.10.7 G4 — `[profile.release]` section exists but is empty in {}. \
         Empty section means cargo's defaults apply; v0.1 contract REQUIRES \
         the four explicit pins.",
        path.display()
    );
}
