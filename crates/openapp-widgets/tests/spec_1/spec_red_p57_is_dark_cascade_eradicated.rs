//! INTENTIONAL RED — the luminance-GUESS ERADICATION CERTIFICATE
//! (the "smallpox" gate for the whole bug CLASS, not just one identifier).
//!
//! EXPECTED TO FAIL until phase5.7 p57-12 (eradicate the dark-GUESS
//! discriminator crate-wide + delete every helper/inline guess).
//!
//! ## The bug CLASS this certificates against (NOT a single name)
//!
//! The bug is a *luminance / exact-dark GUESS* used at PAINT time to pick a
//! light-vs-dark palette, because the real `Theme` (which knows its own mode)
//! never reached the widget. It appears under SEVERAL spellings — and a
//! certificate that only chased the literal `is_dark_cascade` would false-green
//! the moment the same guess were re-inlined or copied into a freshly-named
//! local helper. So this certificate chases the CLASS, catching ALL of:
//!
//!   1. the identifier `is_dark_cascade`
//!      — `pseudo_state_paint::is_dark_cascade(theme: &ComputedStyle) -> bool`
//!        (def at `pseudo_state_paint.rs:94`) + its callers;
//!   2. the identifier `is_dark_theme`
//!      — the copy-pasted local helpers (`avatar.rs:638`, `toolbar.rs:1749`,
//!        `segmented_control/mod.rs:540`) that do the SAME guess under a
//!        different name + their callers;
//!   3. the INLINE guess `*c == openapp_style::Theme::dark().background`
//!      — the bare comparison spelled out at a call site with no helper at all
//!        (`chip/chip_widget.rs:299`). Whitespace around `::` / `.` / `()` is
//!        NORMALIZED before matching, so the inline-chip case and any
//!        whitespace variant (e.g. `Theme :: dark () . background`) are caught.
//!
//! ## Live tally @ authoring (RE-DERIVED on the phase5.7 worktree)
//!
//! Comment-stripped, the bug class is present **30×**:
//!   - `is_dark_cascade`: **1 definition** (`pseudo_state_paint.rs:94`) +
//!     **22 callers** across 21 files (badge, breadcrumb, button ×3 incl.
//!     `:1724`, checkbox, chip_widget, chip/group, combobox, command_palette,
//!     disclosure_group, number, radio, rich_text_area, rich_text_field,
//!     slider, switch, text_area, text_field, toast ×2, tree) = **23**;
//!   - `is_dark_theme`: **3 helper defs** (avatar/toolbar/segmented_control) +
//!     **3 callers** = **6**;
//!   - inline `== Theme::dark().background`: **1** (chip/chip_widget.rs:299).
//!   → **30** live occurrences total.
//! (The stale "27 callers / 33 raw occurrences" framing in the prior draft was
//! WRONG — these are the numbers re-derived against the live tree. The failure
//! message below reports the *actual* count each run, not a baked literal.)
//!
//! Comments that merely DESCRIBE the pattern (`button.rs:245/255/1265/1641/
//! 1644 ///`+`//`, `text_area.rs:147/998/1000 //`, `text_field.rs:345/1203 //`,
//! `badge.rs:365`, `avatar.rs:635`, `toolbar.rs:1744-48`, `pseudo_state_paint`
//! doc lines, …) are NOT live code — comment-stripping (`//` and `/* */`,
//! UTF-8-safe) removes them BEFORE matching, so they do not gate.
//!
//! ## Why this is RED now (for the RIGHT reason — not a compile/IO error)
//!
//! Every spelling above *guesses* light-vs-dark from the luminance / exact
//! byte-equality of the cascaded `ComputedStyle.background`, because the real
//! `Theme` never reaches the widget at paint. It is a reconstruction of
//! information `from_theme` threw away — fragile (a custom dark-ish background
//! under a *light* theme mis-fires to the dark palette) and a SECOND, competing
//! source of theme truth (the "dual path" the user rejected). DECISIONS.md §6 /
//! **D8** rules the whole class **eradicated crate-wide** — "like smallpox":
//! every guess becomes `ctx.app_theme().is_dark()` (the AUTHORITATIVE mode bit
//! on the resolved `Theme`; guess → fact), the now-dead local helpers
//! (`avatar`/`toolbar`/`segmented_control` `is_dark_theme`) are DELETED, the
//! inline chip branch is COLLAPSED, and finally `fn is_dark_cascade` itself is
//! DELETED (p57-12, the last consumer).
//!
//! This certificate is the **inverse** of the usual source-presence idiom: it
//! asserts the bug class is **ABSENT** from `crates/openapp-widgets/src/`. It is
//! RED **now** because the class is PRESENT (30 live occurrences), so the
//! comment-stripped, UTF-8-safe corpus scan finds a non-zero count and the
//! assertion fails — listing the offending file:line set. It is NOT a
//! compile/IO/setup failure: read errors are handled defensively (collected,
//! never `unwrap`'d into a panic).
//!
//! ## When it goes GREEN
//!
//! Only when **p57-12** has converted the **last** consumer to
//! `ctx.app_theme().is_dark()`, DELETED every dead helper (`is_dark_cascade`
//! AND the three `is_dark_theme` copies), and collapsed the inline chip guess —
//! i.e. ZERO bug-class occurrences (any spelling) survive in the
//! comment-stripped `src/` corpus. The prereqs (p57-05/06/07 convert the four
//! D7 control families; p57-09 makes `Theme` mode authoritative; p57-10/11
//! convert the remaining controls-matrix + text/container families) all land
//! before p57-12 can green this.
//!
//! ## AP#18 revert-replay (load-bearing)
//!
//! Restoring ANY instance of the class — re-adding `fn is_dark_cascade`, any
//! caller, any `is_dark_theme` helper, or re-inlining the
//! `== Theme::dark().background` comparison — drives the comment-stripped count
//! back above zero and re-REDs this certificate. That is the whole point: the
//! smallpox-eradication is falsifiable across every spelling and stays defended.
//!
//! ## DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert it.
//!
//! A RED here is a real, executable acceptance gate (WORKFLOW_PLANNING_GUIDE
//! "RED tests on main are the point"). It flips GREEN ONLY by landing the
//! production eradication p57-12 specifies — never by editing the test.
//!
//! Registry → docs/build/phase5.7-ColorWiring/INDEX.md
//!
//! SEAM-TEST-TAXONOMY: kind=source_presence_certificate; cell=p57-12 ×
//!  luminance-guess-eradication; mechanism=walk every .rs under
//!  crates/openapp-widgets/src/ recursively, comment-strip (// and /* */,
//!  UTF-8-safe), whitespace-normalize, assert ZERO bug-class occurrences
//!  (`is_dark_cascade` | `is_dark_theme` | inline `== Theme::dark().background`,
//!  def OR caller OR inline); AP18=restoring ANY spelling re-REDs.

use std::path::{Path, PathBuf};

/// The bare-identifier discriminators of the bug class (definition or call).
/// Both spellings do the identical luminance/exact-dark guess.
const IDENT_PATTERNS: &[&str] = &["is_dark_cascade", "is_dark_theme"];

/// The INLINE spelling of the guess, with whitespace AROUND the structural
/// punctuation removed (see `normalize_ws`). The corpus is normalized the same
/// way before matching, so `*c == openapp_style::Theme::dark().background` and
/// any whitespace variant (`openapp_style :: Theme :: dark () . background`)
/// both collapse to this exact needle.
const INLINE_PATTERN_NORMALIZED: &str = "==openapp_style::Theme::dark().background";

/// Recursively collect every `*.rs` file under `crates/openapp-widgets/src/`.
///
/// Read errors are handled DEFENSIVELY — an unreadable directory entry is
/// skipped and recorded, never `unwrap`'d into a panic. A genuine "src/ is
/// gone" condition surfaces as an empty file list (asserted below), not an IO
/// crash, so a RED here is always the genuine eradication assertion.
fn collect_rs_files(root: &Path, read_errors: &mut Vec<String>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                read_errors.push(format!("read_dir({}): {e}", dir.display()));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    read_errors.push(format!("dir-entry under {}: {e}", dir.display()));
                    continue;
                }
            };
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    files
}

/// Strip Rust comments (`//` line comments and `/* … */` block comments,
/// nesting-aware) from `src`, **UTF-8-safely**.
///
/// We iterate over `char_indices()`-equivalent (a `Vec<char>`) so multibyte
/// code points are never split (the naive `byte as char` cast in some sibling
/// witnesses corrupts UTF-8; this one does not). String/char literals are NOT
/// specially tracked — that is intentional and safe here: the things we go on
/// to match are the bare identifiers `is_dark_cascade` / `is_dark_theme` and the
/// `== openapp_style::Theme::dark().background` expression, none of which occur
/// inside any string literal in this corpus, and treating a `//`/`/*` inside a
/// string as a comment can only ERASE text (never fabricate an occurrence), so
/// it cannot produce a false RED for the eradicated class.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Remove ASCII whitespace that surrounds the structural punctuation of a Rust
/// path/expression (`::`, `.`, `(`, `)`, `==`) so that any spacing variant of
/// the inline guess collapses to the single canonical `INLINE_PATTERN_NORMALIZED`
/// needle. We delete ALL ASCII whitespace from the line-stripped corpus: that is
/// the simplest UTF-8-safe normalization that makes `Theme :: dark () . background`
/// and `Theme::dark().background` identical, and it cannot fabricate a match
/// (removing whitespace only ever joins adjacent tokens that were already
/// contiguous-modulo-spacing). The bare-identifier scan runs on the
/// NON-normalized corpus (whitespace is irrelevant to a substring identifier
/// match), so this aggressive collapse only affects the inline-expression scan.
fn normalize_ws(src: &str) -> String {
    src.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Count occurrences of `needle` in `haystack` (plain, overlapping-free
/// substring scan — every occurrence counts).
fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut count = 0usize;
    let mut from = 0usize;
    while let Some(pos) = haystack[from..].find(needle) {
        count += 1;
        from += pos + needle.len();
    }
    count
}

/// **THE ERADICATION CERTIFICATE (the "smallpox" gate for the whole class).**
///
/// Walks every `.rs` under `crates/openapp-widgets/src/`, comment-strips each
/// (UTF-8-safe), and asserts the corpus contains ZERO occurrences of the
/// luminance-GUESS bug class — across ALL three spellings:
///   * the identifier `is_dark_cascade` (def `fn is_dark_cascade` OR call),
///   * the identifier `is_dark_theme`   (the renamed-copy helpers OR call),
///   * the inline `== openapp_style::Theme::dark().background` comparison
///     (whitespace-normalized).
///
/// RED now: the class is present 30× (1 `is_dark_cascade` def + 22 callers; 3
/// `is_dark_theme` helper defs + 3 callers; 1 inline chip guess). GREEN only
/// when p57-12 has converted the last consumer to `ctx.app_theme().is_dark()`,
/// deleted every helper, and collapsed the inline guess. AP#18: restoring ANY
/// spelling re-REDs.
#[test]
fn luminance_guess_bug_class_is_eradicated_from_openapp_widgets_src() {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");

    let mut read_errors: Vec<String> = Vec::new();
    let files = collect_rs_files(&src_root, &mut read_errors);

    // Defensive sanity: src/ must contain *some* .rs (otherwise the whole scan
    // is vacuous and a "GREEN" would be meaningless). This is the only way the
    // scan can fail for a non-assertion reason, and we surface it explicitly
    // rather than silently passing.
    assert!(
        !files.is_empty(),
        "[p57-12 eradication certificate] Found ZERO .rs files under {} \
         (read errors: {:?}). The scan corpus is empty — this is a harness/path \
         fault, NOT eradication. Confirm crates/openapp-widgets/src/ exists.",
        src_root.display(),
        read_errors,
    );

    // Per-file, per-pattern comment-stripped occurrence counts.
    //   offenders: (relative path, total count in that file, per-pattern breakdown)
    let mut offenders: Vec<(String, usize, String)> = Vec::new();
    let mut total_occurrences = 0usize;
    for file in &files {
        let raw = match std::fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                // Defensive: a single unreadable file is recorded, not panicked.
                read_errors.push(format!("read_to_string({}): {e}", file.display()));
                continue;
            }
        };
        let stripped = strip_comments(&raw);
        let stripped_ws = normalize_ws(&stripped);

        let mut file_total = 0usize;
        let mut breakdown: Vec<String> = Vec::new();

        // Bare-identifier discriminators (whitespace-irrelevant substring scan).
        for pat in IDENT_PATTERNS {
            let n = count_occurrences(&stripped, pat);
            if n > 0 {
                breakdown.push(format!("{pat}×{n}"));
                file_total += n;
            }
        }

        // Inline guess (whitespace-normalized expression scan).
        let inline_n = count_occurrences(&stripped_ws, INLINE_PATTERN_NORMALIZED);
        if inline_n > 0 {
            breakdown.push(format!("inline(==Theme::dark().background)×{inline_n}"));
            file_total += inline_n;
        }

        if file_total > 0 {
            let rel = file
                .strip_prefix(&src_root)
                .unwrap_or(file)
                .to_string_lossy()
                .into_owned();
            offenders.push((rel, file_total, breakdown.join(", ")));
            total_occurrences += file_total;
        }
    }

    // Stable ordering, worst offenders first, for a readable failure message.
    offenders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let listing: Vec<String> = offenders
        .iter()
        .map(|(f, n, kinds)| format!("    src/{f}  ({n}×: {kinds})"))
        .collect();

    assert_eq!(
        total_occurrences,
        0,
        "\n[p57-12 ERADICATION CERTIFICATE — INTENTIONAL RED until the luminance-GUESS class is deleted crate-wide]\n\
         The dark-vs-light GUESS (`is_dark_cascade` | `is_dark_theme` helper copies | inline \
         `== Theme::dark().background`) is the dual-path bug class (DECISIONS.md §6 / D8). It must be \
         ERADICATED crate-wide regardless of name or inline-vs-helper form: every guess → \
         `ctx.app_theme().is_dark()` (guess → authoritative fact), then every helper fn \
         (`is_dark_cascade` at pseudo_state_paint.rs:94 + the 3 `is_dark_theme` copies) DELETED and the \
         inline chip branch collapsed.\n\
         FOUND {total_occurrences} comment-stripped bug-class occurrence(s) across {offender_count} \
         file(s) under crates/openapp-widgets/src/ — the class is still PRESENT.\n\
         Offending files (worst first):\n{listing}\n\
         GREEN only when p57-12 converts the LAST consumer AND deletes every helper/inline guess. \
         AP#18: re-adding ANY spelling (def, caller, helper, or inline) re-REDs this. \
         Registry → docs/build/phase5.7-ColorWiring/INDEX.md\n\
         (defensive read errors, if any: {read_errors:?})\n",
        offender_count = offenders.len(),
        listing = listing.join("\n"),
        read_errors = read_errors,
    );
}
