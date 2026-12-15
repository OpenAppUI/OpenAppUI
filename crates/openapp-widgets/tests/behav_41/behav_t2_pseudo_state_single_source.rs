//! **Card T2 · Pseudo-state SINGLE SOURCE OF TRUTH — source-presence
//! certificate (comment-blind).** Pins A3-11 (17 files read
//! `pseudo_state_bits` directly, Combobox reads a discarded `_psr`) AND the
//! read-side-fold half of A3-03 (Chip / SegmentedControl / Combobox fold their
//! own `is_disabled` signal into the pseudo-state view with
//! `psr.disabled || self.is_disabled.get()`).
//!
//! OWNER RULING #3: pseudo-state is a UNIFICATION — exactly ONE reader
//! ([`crate::pseudo_state_paint`], which owns the sole
//! `arena.pseudo_state_bits(..)` call) and exactly ONE producer (the DISABLED
//! bit is seeded via `arena.poll_disabled(id, signal)`; a widget MUST NOT
//! compute its own pseudo-state bits from its `.disabled()` signal read-side).
//!
//! ## The two invariants (both re-derived against `src/` at authoring)
//!
//! 1. **Single reader.** After comment-stripping, the raw arena accessor
//!    `.pseudo_state_bits(` appears in NO `openapp-widgets/src` file EXCEPT
//!    `pseudo_state_paint.rs` (the reader module). At authoring, 17 other
//!    files call it directly (button, checkbox, switch, radio, slider, dial,
//!    range_slider, progress, lcd_display, menu_button, command_palette,
//!    code_area, find_bar, text_field, text_area, rich_text_field,
//!    rich_text_area) → RED.
//! 2. **No read-side disabled fold.** The `psr.disabled || self.is_disabled`
//!    fold (whitespace-normalized `disabled||self.is_disabled`) appears in NO
//!    file. At authoring, chip_widget.rs / segmented_control/mod.rs /
//!    combobox.rs each carry it → RED.
//!
//! ## Why RED now (for the RIGHT reason — not a compile/IO error)
//!
//! A SOURCE-PRESENCE certificate: it walks the crate `src/` tree (via
//! `CARGO_MANIFEST_DIR`), comment-strips each file (UTF-8-safe, `//` +
//! nesting-aware `/* … */`), whitespace-normalizes, and asserts the two
//! invariants. It is RED now because both fail at HEAD; it flips GREEN ONLY by
//! landing the T2 unification (route every reader through
//! `read_pseudo_state` / `read_pseudo_state_id`; seed DISABLED via
//! `poll_disabled`; delete the folds + the discarded `_psr`). Read failures
//! are collected, never `unwrap`'d, so a RED is always the genuine assertion.
//!
//! ## AP#18 revert-replay (load-bearing)
//!
//! Restoring ANY single direct `pseudo_state_bits` reader — or re-adding a
//! `psr.disabled || self.is_disabled` fold — re-REDs this certificate. A
//! band-aid that fixes only the wash but leaves a direct reader in place still
//! fails invariant 1.
//!
//! ## DO NOT delete / `#[ignore]` / weaken / invert.
//!
//! SEAM-TEST-TAXONOMY: kind=source_presence; stream=audit-2026-09; card=T2 ×
//!  pseudo-state SSOT; mechanism=walk openapp-widgets/src, comment-strip
//!  (// and /* */, UTF-8-safe), whitespace-normalize, assert (1)
//!  `.pseudo_state_bits(` present ONLY in pseudo_state_paint.rs and (2)
//!  `disabled||self.is_disabled` present in NO file; AP18=restoring any direct
//!  reader or fold re-REDs.

use std::path::{Path, PathBuf};

/// The ONE file allowed to call `arena.pseudo_state_bits(..)` — the reader.
const READER_FILE: &str = "pseudo_state_paint.rs";

/// Comment-strip a Rust source string (`//` line comments and nesting-aware
/// `/* … */` block comments), UTF-8-safely (iterate over `chars`). Newlines
/// are preserved. String/char literals are NOT tracked — safe here because
/// the needles never occur inside a string literal in this corpus (verified),
/// and treating a `//`/`/*` inside a string as a comment can only ERASE text.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Remove ALL ASCII whitespace so a call/fold is matched regardless of
/// spacing. Only JOINS already-adjacent tokens, so cannot fabricate a match.
fn normalize_ws(src: &str) -> String {
    src.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("entry in {}: {e}", dir.display()))?;
        let path = entry.path();
        let ft = entry
            .file_type()
            .map_err(|e| format!("file_type {}: {e}", path.display()))?;
        if ft.is_dir() {
            collect_rs(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

#[test]
fn pseudo_state_has_exactly_one_reader_and_no_disabled_fold() {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&src_root, &mut files).expect("walk openapp-widgets/src");
    files.sort();
    assert!(
        files.len() > 50,
        "sanity: expected many src files under {}, found {}",
        src_root.display(),
        files.len()
    );

    // Offenders keyed by invariant, reported together so one RED lists the
    // whole worklist.
    let mut direct_readers: Vec<String> = Vec::new();
    let mut disabled_folds: Vec<String> = Vec::new();
    let mut io_errors: Vec<String> = Vec::new();

    for path in &files {
        let rel = path
            .strip_prefix(&src_root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        let raw = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                io_errors.push(format!("{rel}: {e}"));
                continue;
            }
        };
        let code = normalize_ws(&strip_comments(&raw));

        // Invariant 1 — the raw arena accessor lives ONLY in the reader module.
        let is_reader = path.file_name().and_then(|n| n.to_str()) == Some(READER_FILE);
        if !is_reader && code.contains(".pseudo_state_bits(") {
            direct_readers.push(rel.clone());
        }

        // Invariant 2 — no widget folds its own disabled signal into the
        // pseudo-state view.
        if code.contains("disabled||self.is_disabled") {
            disabled_folds.push(rel.clone());
        }
    }

    assert!(
        io_errors.is_empty(),
        "source read errors (not the assertion): {io_errors:#?}"
    );
    assert!(
        direct_readers.is_empty() && disabled_folds.is_empty(),
        "pseudo-state SSOT violated (A3-11 / A3-03).\n\
         Files calling `arena.pseudo_state_bits(` directly (must route through \
         `read_pseudo_state` / `read_pseudo_state_id`; only `{READER_FILE}` may \
         call it): {direct_readers:#?}\n\
         Files folding `psr.disabled || self.is_disabled` read-side (must seed \
         DISABLED via `poll_disabled` and read `psr.disabled`): {disabled_folds:#?}"
    );
}
