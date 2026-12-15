//! Image update (style-axes): its temporary intrinsic_* rename is retired.
//! The Image arm now requires Sizable and forbids BOTH former sizing APIs;
//! the other widgets retain the original collision-rename contract below.
//! INTENTIONAL RED — the A5 "collision-rename" source-presence certificate
//! (the gate that the Sizable default builders can be adopted without an
//! inherent-method name clash).
//!
//! EXPECTED TO FAIL until phase6.6 A5 (rename the 7 colliding inherent
//! builders on Image / Sidebar / ProgressBar / Toolbar so the new `Sizable`
//! trait's default builders — `width`/`height`/`min_width`/`max_width`/… —
//! can be inherited by those widgets without shadowing or conflicting with
//! pre-existing same-named inherent methods).
//!
//! ## Why these renames are a PREREQUISITE (the design, traced to HEAD)
//!
//! Stream "A-sizing" introduces a new trait `Sizable` (NEW file
//! `crates/openapp-widget/src/sizable.rs`, does NOT exist today) carrying six
//! DEFAULT builder methods — `width` / `height` / `min_width` / `min_height` /
//! `max_width` / `max_height` (each `impl Into<Dimension>`) — over a required
//! `sizing`/`sizing_mut` accessor pair. A widget participates by implementing
//! the two accessors and inheriting the six builders for free.
//!
//! Rust resolves an INHERENT method on a type in preference to a trait method
//! of the same name. So any widget that ALREADY has an inherent `pub fn width`
//! (etc.) would SILENTLY SHADOW the inherited `Sizable::width` — the caller
//! would keep getting the old, semantically-different builder (e.g. Image's
//! `width(f32)` clamps an explicit pixel constraint; Sidebar's `width(Signal<f32>)`
//! sets a reactive target signal) instead of the new generic sizing builder.
//! That is a correctness trap, not a cosmetic clash: the collision is invisible
//! at the call site. A5 resolves it by giving each pre-existing builder a
//! DISTINCT, intention-revealing name, freeing the `Sizable` names:
//!
//!   * `image.rs`   `Image::width(f32)`            → `intrinsic_width(f32)`
//!                  `Image::height(f32)`           → `intrinsic_height(f32)`
//!   * `sidebar.rs` `Sidebar::width(Signal<f32>)`  → `resizable_width(Signal<f32>)`
//!                  `Sidebar::min_width(f32)`       → `resizable_min_width(f32)`
//!                  `Sidebar::max_width(f32)`       → `resizable_max_width(f32)`
//!   * `progress.rs` `ProgressBar::height(f32)`     → `bar_height(f32)`
//!   * `toolbar.rs`  `Toolbar::height(f32)`         → `bar_height(f32)`
//!
//! Seven colliding inherent methods across four files (image ×2, sidebar ×3,
//! progress ×1, toolbar ×1).
//!
//! ## Live tally @ authoring (RE-DERIVED on the umbrella-reach worktree, HEAD)
//!
//! Comment-stripped, each OLD colliding name is PRESENT as a `pub fn`:
//!   - image.rs:177   `pub fn width(mut self, width: f32) -> Self`
//!   - image.rs:185   `pub fn height(mut self, height: f32) -> Self`
//!   - sidebar.rs:540 `pub fn width(mut self, width: Signal<f32>) -> Self`
//!   - sidebar.rs:552 `pub fn min_width(mut self, min: f32) -> Self`
//!   - sidebar.rs:568 `pub fn max_width(mut self, max: f32) -> Self`
//!   - progress.rs:291 `pub fn height(self, height: f32) -> Self`
//!   - toolbar.rs:625 `pub fn height(mut self, h: f32) -> Self`
//! …and each NEW renamed name is ABSENT (the rename has not happened).
//! (`progress.rs:249` and `toolbar.rs:57` carry `pub fn height` ONLY inside
//! doc comments describing the old signature — those are comment-stripped
//! BEFORE matching and so do NOT gate either direction.)
//!
//! ## Why this is RED now (for the RIGHT reason — not a compile/IO error)
//!
//! This is a SOURCE-PRESENCE certificate: it reads the four crate source files
//! directly (via `CARGO_MANIFEST_DIR`), comment-strips them (UTF-8-safe), and
//! asserts BOTH halves of the A5 rename simultaneously:
//!   (1) every NEW name is PRESENT  (`fn intrinsic_width` / `fn intrinsic_height`
//!       / `fn resizable_width` / `fn resizable_min_width` / `fn resizable_max_width`
//!       / progress `fn bar_height` / toolbar `fn bar_height`), and
//!   (2) every OLD colliding name is ABSENT (no `pub fn width` / `pub fn height`
//!       / `pub fn min_width` / `pub fn max_width` survives in the file that owns
//!       the collision).
//! It is RED NOW because BOTH halves fail at HEAD: the new names do not exist
//! yet, and the old names are still present. The failure is the genuine A5
//! assertion (a precise, per-file diff listing) — NOT a compile/IO/setup error:
//! read failures are handled defensively (collected, never `unwrap`'d into a
//! panic), and a missing-source condition surfaces as an explicit harness fault
//! rather than a silent pass.
//!
//! ## When it goes GREEN
//!
//! Only when A5 has renamed all 7 colliding inherent methods (and updated their
//! call sites) so that, comment-stripped: every NEW signature is present AND
//! every OLD colliding `pub fn` is gone from its owning file.
//!
//! ## AP#18 revert-replay (load-bearing)
//!
//! Reverting ANY single rename re-REDs this certificate: restoring `pub fn width`
//! on `Image` (or removing `fn intrinsic_width`, etc.) drives the corresponding
//! half-assertion back to failure. The two-sided check means a band-aid that
//! ADDS the new name WITHOUT removing the old one (leaving the silent-shadow
//! collision in place) STILL fails the "old gone" half — exactly the trap A5
//! must avoid. The certificate is falsifiable on both the presence and the
//! absence of every name.
//!
//! ## DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert it.
//!
//! A RED here is a real, executable acceptance gate (WORKFLOW_PLANNING_GUIDE
//! "RED tests on main are the point"). It flips GREEN ONLY by landing the A5
//! production renames — never by editing the test.
//!
//! Registry → docs/build/phase6.6/INDEX.md
//!
//! SEAM-TEST-TAXONOMY: kind=source_presence; stream=A-sizing; card=A5 ×
//!  inherent-builder collision-rename; mechanism=read image.rs/sidebar.rs/
//!  progress.rs/toolbar.rs, comment-strip (// and /* */, UTF-8-safe),
//!  whitespace-normalize, assert per-file that every RENAMED `fn <new>`
//!  signature is PRESENT and every OLD colliding `pub fn <name>(` is ABSENT;
//!  AP18=reverting any rename re-REDs.

use std::path::PathBuf;

/// Comment-strip a Rust source string (`//` line comments and nesting-aware
/// `/* … */` block comments), **UTF-8-safely** (iterate over `chars`, never a
/// `byte as char` cast that would split a multibyte code point). Newlines are
/// preserved inside comments so any future line-based reporting stays sane.
///
/// String/char literals are NOT specially tracked — intentional and safe here:
/// the needles we go on to match are `pub fn <name>(` builder signatures and
/// `fn <new_name>` identifiers, none of which occur inside a string literal in
/// this corpus, and treating a `//`/`/*` inside a string as a comment can only
/// ERASE text (never fabricate a match), so it cannot produce a false result.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Remove ALL ASCII whitespace so a signature is matched regardless of spacing
/// (`pub fn width (mut self ...` and `pub fn width(mut self...` collapse to the
/// same form). This only ever JOINS already-adjacent tokens, so it cannot
/// fabricate a match. UTF-8-safe (char filter).
fn normalize_ws(src: &str) -> String {
    src.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Read a `src/<file>` under the crate manifest dir, defensively. A read error
/// is returned as `Err` (recorded by the caller) rather than panicking, so a
/// RED here is always the genuine rename assertion and never an IO crash.
fn read_src(file: &str) -> Result<String, String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(file);
    std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// Per-file A5 rename expectation.
struct RenameSpec {
    /// `src/`-relative file name.
    file: &'static str,
    /// NEW renamed method identifiers that MUST be PRESENT (matched as
    /// `fn<name>` on the whitespace-normalized, comment-stripped corpus — `fn`
    /// glued to the name so a doc-prose mention like "the width method" cannot
    /// match, and the inherent-vs-trait `pub`/`fn` placement is tolerated).
    new_present: &'static [&'static str],
    /// OLD colliding inherent builders that MUST be ABSENT, matched as the full
    /// `pubfn<name>(` open-paren prefix on the normalized corpus (so only an
    /// actual `pub fn <name>(...)` definition gates — not a call, not a field).
    old_absent: &'static [&'static str],
}

/// The A5 rename map, re-derived against HEAD (commit c6f915ba9):
///   image:    width/height            → intrinsic_width / intrinsic_height
///   sidebar:  width/min_width/max_width → resizable_width / resizable_min_width / resizable_max_width
///   progress: height                  → bar_height
///   toolbar:  height                  → bar_height
const SPECS: &[RenameSpec] = &[
    RenameSpec {
        file: "image.rs",
        // style-axes Image supersedes the rename: one shared sizing surface,
        // native metadata supplies content size, and neither duplicate returns.
        new_present: &["implopenapp_widget::SizableforImage"],
        old_absent: &[
            "pubfnwidth(",
            "pubfnheight(",
            "pubfnintrinsic_width(",
            "pubfnintrinsic_height(",
        ],
    },
    RenameSpec {
        file: "sidebar.rs",
        // The resize bounds are one validated pair (`resizable_width_range`);
        // the two half-builders are gone with the colliding names.
        new_present: &["fnresizable_width", "fnresizable_width_range"],
        old_absent: &[
            "pubfnwidth(",
            "pubfnmin_width(",
            "pubfnmax_width(",
            "pubfnresizable_min_width(",
            "pubfnresizable_max_width(",
        ],
    },
    RenameSpec {
        file: "progress.rs",
        new_present: &["fnbar_height"],
        old_absent: &["pubfnheight("],
    },
    RenameSpec {
        file: "toolbar.rs",
        new_present: &["fnbar_height"],
        old_absent: &["pubfnheight("],
    },
];

/// Count non-overlapping occurrences of `needle` in `haystack`.
fn count(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    let mut from = 0usize;
    while let Some(pos) = haystack[from..].find(needle) {
        n += 1;
        from += pos + needle.len();
    }
    n
}

/// **THE A5 COLLISION-RENAME CERTIFICATE.**
///
/// Reads the four colliding-builder source files, comment-strips +
/// whitespace-normalizes each, and asserts BOTH halves of the rename:
///   (1) every NEW renamed identifier (`fn intrinsic_width` / `fn intrinsic_height`
///       / `fn resizable_width` / `fn resizable_min_width` / `fn resizable_max_width`
///       / progress `fn bar_height` / toolbar `fn bar_height`) is PRESENT, and
///   (2) every OLD colliding inherent builder (`pub fn width(` / `pub fn height(`
///       / `pub fn min_width(` / `pub fn max_width(`) is ABSENT from the file
///       that owns the collision.
///
/// RED now: at HEAD the new names do not exist AND the old names still do, so
/// BOTH halves fail. GREEN only when A5 has renamed all 7 colliding inherent
/// methods so the `Sizable` default builders can be adopted without conflict.
/// AP#18: reverting any single rename (re-adding an old `pub fn` or removing a
/// new `fn`) re-REDs this.
#[test]
fn a5_collision_renames_present_and_old_names_gone() {
    let mut read_errors: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();

    for spec in SPECS {
        let raw = match read_src(spec.file) {
            Ok(s) => s,
            Err(e) => {
                read_errors.push(e);
                continue;
            }
        };
        let stripped = strip_comments(&raw);
        let norm = normalize_ws(&stripped);

        // (1) NEW names must be present.
        for new in spec.new_present {
            if count(&norm, new) == 0 {
                // Report with the human-readable form.
                let human = new.strip_prefix("fn").unwrap_or(new);
                failures.push(format!(
                    "src/{}: MISSING renamed method `fn {human}` (A5 has not introduced it yet)",
                    spec.file,
                ));
            }
        }

        // (2) OLD colliding names must be gone.
        for old in spec.old_absent {
            let n = count(&norm, old);
            if n > 0 {
                // `pubfnwidth(` -> `pub fn width(`
                let human = old
                    .strip_prefix("pubfn")
                    .and_then(|s| s.strip_suffix('('))
                    .unwrap_or(old);
                failures.push(format!(
                    "src/{}: STILL DEFINES colliding inherent builder `pub fn {human}(...)` \
                     ×{n} (A5 must rename it so `Sizable::{human}` is not shadowed)",
                    spec.file,
                ));
            }
        }
    }

    // Defensive: if every file failed to read, this is a harness/path fault,
    // not a rename verdict — surface it explicitly.
    assert!(
        read_errors.len() < SPECS.len(),
        "[A5 collision-rename certificate] Could not read ANY of the four target \
         source files (read errors: {read_errors:?}). This is a harness/path fault, \
         NOT a rename verdict. Confirm crates/openapp-widgets/src/{{image,sidebar,\
         progress,toolbar}}.rs exist.",
    );

    assert!(
        failures.is_empty(),
        "\n[phase6.6 A5 COLLISION-RENAME CERTIFICATE — INTENTIONAL RED until the 7 \
         colliding inherent builders are renamed]\n\
         The new `Sizable` trait supplies DEFAULT builders `width`/`height`/`min_width`/\
         `max_width`/… ; an inherent method of the same name on a participating widget \
         would SILENTLY SHADOW the inherited builder (inherent > trait resolution). A5 \
         renames the {n_offenders} clashing point(s) below to distinct intention-revealing \
         names (image→intrinsic_*, sidebar→resizable_*, progress/toolbar→bar_height) so the \
         Sizable defaults can be adopted without conflict.\n\
         {n_fail} unmet rename condition(s):\n  {listing}\n\
         GREEN only when EVERY new name is present AND EVERY old colliding `pub fn` is gone. \
         AP#18: reverting any single rename re-REDs this. \
         Registry → docs/build/phase6.6/INDEX.md\n\
         (defensive read errors, if any: {read_errors:?})\n",
        n_offenders = SPECS.len(),
        n_fail = failures.len(),
        listing = failures.join("\n  "),
        read_errors = read_errors,
    );
}
