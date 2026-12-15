//! phase7.4 C7 — the stale-deferral-prose sweep, as a COMMITTED guard test
//! (owner ruling OR-8: "The stale-prose sweep ships as a COMMITTED TEST … so it
//! guards against reintroduction").
//!
//! End-State #5 retired the "Phase 5" / `PendingAsync`-deferral FRAMING across
//! the four phase-7.4 crates (`openapp-async`, `openapp-net`, `openapp-paint`,
//! `openapp-widgets`): `ImageSource::Url` no longer "returns `PendingAsync` until
//! `openapp-async::Spawner` wires the async fetch (P4.5b / Phase 5)". C5/C6
//! re-derived that prose to name the async URL image loader; this test is the
//! capstone net that keeps it retired — it greps the four crates' `src/` +
//! `tests/` + `Cargo.toml` for the STALE-DEFERRAL PHRASING and fails on any hit,
//! independent of whether a matched file compiles or runs (the `with_theme`
//! lesson: a contract-flip campaign that runs only the default suite never
//! compiles/sees a `#[cfg(feature = …)]` or oddly-named test file — so the sweep
//! matches TEXT).
//!
//! # What is NOT swept (deliberately-kept surface — do NOT add these as patterns)
//!
//! - `ImageDecodeError::PendingAsync` — KEPT (End-State #5 / OR-8) as the
//!   *not-yet-loaded / synchronous-fallback* state; C5 re-derived its Display +
//!   rustdoc to name the loader, so the VARIANT is legitimate and the matchers on
//!   it are the re-derived contract, not deferral prose.
//! - `URL_VARIANT_WARNED` + `__url_variant_warned_for_test` — KEPT (OR-7
//!   "keep-and-re-derive"): the one-shot-warn guard machinery + `__test` probes
//!   survive; only the STALE framing of the warning message was retired.
//! - `Phase 5.7` / `Phase 5.8` / `Phase 5.0` (dotted sub-phase provenance) — this
//!   is accurate historical attribution, NOT a deferral (the card's disposition
//!   rule). The patterns below are phrase-specific so they never match these.
//! - `phase5_spawn_local_thread_affinity.rs` (openapp-async) — a legitimate
//!   Phase-5 `spawn_local` provenance test, unrelated to the URL/async-image gap.
//!
//! RED-for-the-right-reason: pre-C5/C6 the four crates carried ~15 stale hits
//! (the deferral warn/Display text, the `pending Phase 5` rustdoc, the
//! `image_url_variant_placeholder_until_phase5.rs` file). AP#18: reintroduce any
//! one stale line → the sweep re-REDs on that file:line (text-match, so a
//! feature-gated / non-compiling file is fully visible).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The four phase-7.4 crates whose `src/` + `tests/` + `Cargo.toml` are swept.
const SWEPT_CRATES: &[&str] = &[
    "openapp-async",
    "openapp-net",
    "openapp-paint",
    "openapp-widgets",
];

/// Case-insensitive stale-deferral PHRASES, matched AFTER [`normalize`] collapses
/// every hyphen / underscore / whitespace run to a single space (applied to both
/// the scanned line and each phrase). Normalization closes the pre-fix
/// reintroduction hole: a hyphenated `pending-Phase-5` Cargo.toml comment and the
/// DELETED test-file name `image_url_variant_placeholder_until_phase5` embedded in
/// a `//` src comment / `[[test]]` stanza were both invisible to a raw
/// space-delimited `contains`. Each phrase names ONLY the retired
/// `ImageSource::Url` deferral contract (a placeholder that returns `PendingAsync`
/// "until Phase 5 / P4.5b wires the async fetch") — never the kept `PendingAsync`
/// variant, the kept `URL_VARIANT_WARNED` guard, or dotted `Phase 5.7/5.8`
/// provenance. All return zero across the four crates today.
const STALE_PHRASES: &[&str] = &[
    "pending phase", // the deferral warn / Display text; normalize() also
    //                      catches the hyphenated `pending-Phase-5` spelling
    "phase 5 placeholder", // image_source rustdoc (hyphen/underscore spellings
    //                      collapse to this under normalize(), so the separate
    //                      hyphenated entry is no longer needed)
    "variant placeholder behavior", // the retired `Url-variant placeholder
    //                      behavior` Cargo.toml framing
    "placeholder until phase5", // the DELETED test file
    //                      `image_url_variant_placeholder_until_phase5` named on a
    //                      SINGLE line of a src comment / [[test]] stanza. (The
    //                      renamed test's split-across-two-lines lineage breadcrumb
    //                      is NOT a hit — neither line alone carries the phrase;
    //                      dotted `until phase5.2` provenance lacks `placeholder`.)
    "async decode pool", // the retired avatar "may promote to an async decode
    //                      pool keyed on ImageHash" deferral (the bare "Phase 5+"
    //                      era-marker is NOT swept — it is reused in unrelated
    //                      widget roadmap comments)
    "until phase 5", // "…placeholder until Phase 5…" (SPACE before the 5; dotted
    //                      `until phase5.2` provenance normalizes to `until phase5`
    //                      — no space — so it is NOT matched)
    "p4.5b",                   // "the P4.5b follow-up wires the async fetch"
    "url variant pending",     // "Url variant pending Phase 5" warn text
    "variant pending phase",   //   (loose)
    "wires the async fetch",   // the "follow-up wires …" deferral note
    "spawner wires the async", //   (the Display-body phrasing)
    "plan.md:741",             // the deferral's docs anchor
];

/// Stale filename tokens (the `with_theme` lesson: a test whose NAME carries the
/// deferral, e.g. `image_url_variant_placeholder_until_phase5.rs`, is invisible
/// to a default-suite contract flip — match the name as text).
const STALE_FILENAME_TOKENS: &[&str] = &[
    "until_phase5",
    "placeholder_until",
    "variant_placeholder",
    "pending_async",
];

/// Workspace root = this package's manifest dir (`openapp-workspace-tests` lives
/// at the workspace root), so the crate paths resolve regardless of CWD.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Collapse every hyphen / underscore / whitespace run to a single space and
/// lowercase, trimming leading/trailing separators. Applied to BOTH the scanned
/// line and each [`STALE_PHRASES`] entry so the phrase corpus matches the retired
/// framing regardless of whether it appears space-, hyphen-, or
/// underscore-delimited. This closes the pre-fix reintroduction hole: the
/// hyphenated `pending-Phase-5` Cargo.toml comment and the underscored dead
/// test-file name `image_url_variant_placeholder_until_phase5` in a `//` comment
/// were both invisible to a raw space-delimited `contains`. `.` / `:` are
/// deliberately NOT collapsed (so `p4.5b`, `plan.md:741`, and the dotted
/// `Phase 5.7` provenance keep their shape).
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_sep = false;
    for ch in s.chars() {
        if ch == '-' || ch == '_' || ch.is_whitespace() {
            pending_sep = true;
        } else {
            if pending_sep && !out.is_empty() {
                out.push(' ');
            }
            pending_sep = false;
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

/// Collect every `.rs` / `.toml` file under `dir` (recursively). Missing dirs
/// (a crate with no `tests/`) are simply skipped.
fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs") | Some("toml")
        ) {
            out.push(path);
        }
    }
}

#[test]
fn no_stale_url_image_deferral_prose_survives() {
    let root = workspace_root();
    let mut files = Vec::new();
    for krate in SWEPT_CRATES {
        let base = root.join("crates").join(krate);
        for sub in ["src", "tests"] {
            collect_files(&base.join(sub), &mut files);
        }
        let manifest = base.join("Cargo.toml");
        if manifest.exists() {
            files.push(manifest);
        }
    }
    assert!(
        files.len() > 20,
        "sweep found only {} files under the four crates — the crate paths did not \
         resolve (expected many src/tests files). CWD/base misconfigured.",
        files.len()
    );

    // Pre-normalize the phrase corpus once (small, reused across every line).
    let norm_phrases: Vec<(&str, String)> =
        STALE_PHRASES.iter().map(|&p| (p, normalize(p))).collect();

    let mut hits: Vec<String> = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .display()
            .to_string();

        // Filename tokens (text-matched, so a non-compiling file is still seen).
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        for token in STALE_FILENAME_TOKENS {
            if name.contains(token) {
                hits.push(format!("{rel}: filename carries stale token `{token}`"));
            }
        }

        // File-content phrases: normalize the line (hyphen/underscore/whitespace
        // runs → single space, lowercased) BEFORE matching, so hyphenated
        // (`pending-Phase-5`) and underscored-in-a-comment
        // (`…_placeholder_until_phase5`) framings are seen — the reintroduction
        // hole the pre-fix sweep had. Per-line for a precise report.
        let Ok(contents) = std::fs::read_to_string(file) else {
            continue;
        };
        for (i, line) in contents.lines().enumerate() {
            let norm = normalize(line);
            for (phrase, norm_phrase) in &norm_phrases {
                if norm.contains(norm_phrase.as_str()) {
                    hits.push(format!("{rel}:{}: stale-deferral phrase `{phrase}`", i + 1));
                }
            }
        }
    }

    assert!(
        hits.is_empty(),
        "phase7.4 End-State #5: stale `ImageSource::Url` deferral prose must be \
         RETIRED across the four crates (the async URL image loader is the live \
         contract). {} surviving hit(s):\n  {}\n\nIf a hit is a NEW legitimate \
         use of one of these phrases, it must be reworded; these patterns name \
         only the retired deferral framing (the kept `PendingAsync` variant + \
         `URL_VARIANT_WARNED` guard are intentionally NOT swept).",
        hits.len(),
        hits.join("\n  ")
    );
}
