//! REGRESSION PIN (GREENED by **sizing-ssot-42**, 2026-08-06) — SOURCE-PRESENCE
//! witness for the "SQUARE VOCABULARY" third of the S4 consolidation.
//!
//! Authored INTENTIONALLY RED at planning time; **sizing-ssot-42** landed the
//! three per-axis trait-default builders (`fill_main`/`hug_cross`/`fill_cross`
//! on `Sizable`, each delegating through the existing single-channel builders)
//! that flipped all four tests GREEN. This witness now stands as the PERMANENT
//! structural pin: deleting a builder, stubbing a body away from its mandated
//! single-channel delegation, or removing the `.fill()`/`.hug()` aggregates
//! re-REDs the corresponding test. The behavioral committed-rect lock rides
//! `crates/openapp-widgets/tests/behav_41/behav_ssot_square_vocabulary_rects.rs` (the
//! -42 card's own behavioral arms, authored once this API compiled).
//!
//! # What this pins (S4 — the Hug|Fill|Fixed "square" gets one obvious spelling per cell)
//! `docs/openapp-sizing-ssot-deficiency.md` entry S4 ("The resolver SSOT: one
//! `resolve_child_sizing`, defaults as data, square vocabulary", lines 88-101)
//! settles the square's user-facing vocabulary: today `.hug()` is MAIN-axis only
//! (cross-hug spells `.align_self(SelfAlign::Start)`) and there is no symmetric
//! per-axis spelling, so several square cells have no obvious call. S4 adds three
//! per-axis builders to [`crate::Sizable`] (`crates/openapp-widget/src/sizable.rs`),
//! each authored ONCE as a trait default that delegates through the EXISTING
//! single-channel builders (`flex_grow` / `flex_shrink` / `align_self`) so every
//! square cell reaches the ONE `LayoutStyle` channel the resolver composes:
//!
//! ```text
//! .fill_main()   ⇒ self.flex_grow(1.0).flex_shrink(1.0)      // absorb parent free MAIN extent
//! .hug_cross()   ⇒ self.align_self(SelfAlign::Start)         // size-to-content on the CROSS axis
//! .fill_cross()  ⇒ self.align_self(SelfAlign::Stretch)       // stretch to fill the CROSS axis
//! ```
//!
//! `.fill()` stays = `fill_main` + `fill_cross` (grow 1 + shrink 1 + Stretch) and
//! `.hug()` is unchanged (main-axis `flex_grow(0.0)`) — but the three NEW builders
//! give the previously-unspellable cells (cross-hug, cross-fill, main-fill without
//! a cross opinion) their one obvious name, and — crucially — each writes the SAME
//! single LayoutStyle channel, so the resolver (`resolve_child_sizing`) composes
//! them and they reach the committed-child-rect observable through the W1b overlay
//! on BOTH the arena and detached paths. The S4 card adds the behavioral
//! committed-rect arms in its OWN test once this API compiles (e.g.
//! `container().fill_cross()` in a `Row` commits full parent height;
//! `.hug_cross()` commits intrinsic height); THIS witness is the API-presence gate
//! that must green FIRST so those behavioral arms can even be written.
//!
//! # Why a SOURCE-PRESENCE witness (AP#15 house idiom for API-existence gaps)
//! `.fill_main()` / `.hug_cross()` / `.fill_cross()` are ABSENT-but-specified
//! methods. A behavioral RED that NAMES them cannot COMPILE (the methods do not
//! exist), so it could never run to assert a downstream observable — a stub-immune
//! behavioral witness cannot be authored against methods that do not exist yet.
//! Per the AP#15 source-presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! "RED tests … are the point" — formerly "RED tests on `main` are the point";
//! precedent `spec_red_p66_sizable_trait.rs` and `spec_red_p66_scrollviewport_size_stamp.rs`)
//! this witness reads the crate SOURCE at runtime via `std::fs::read_to_string`,
//! STRIPS comments FIRST (load-bearing: `crates/openapp-widget/src/sizable.rs:141`
//! already MENTIONS `fill_cross()` inside the `align_self` doc comment — a raw
//! substring scan would false-GREEN off that doc mention), and asserts each of the
//! three builders is present AND that its body carries the EXACT delegation the
//! square mandates (`fill_main` → `flex_grow(1.0)` + `flex_shrink(1.0)`;
//! `hug_cross` → `align_self(SelfAlign::Start)`; `fill_cross` →
//! `align_self(SelfAlign::Stretch)`). Pinning the delegation slice — not just the
//! `fn` head — is what makes it STUB-IMMUNE: a `fn fill_cross(self) -> Self { self }`
//! placeholder has the head but not the delegation, so it stays RED. The witness
//! references no crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so
//! it COMPILES today and FAILS at the genuine presence/delegation assertion — NOT
//! a compile error, NOT a missing-file panic (an absent source file yields an
//! empty string and fails the first assertion with a clear message).
//!
//! # The gap (HISTORICAL — the pre-42 tree this witness was authored against)
//! Before sizing-ssot-42, `crates/openapp-widget/src/sizable.rs` declared `fill`
//! / `hug` / `flex_grow` / `flex_shrink` / `align_self` but NO `fn fill_main`,
//! `fn hug_cross`, or `fn fill_cross` (confirmed at authoring time:
//! `grep -nE 'fn (fill_main|hug_cross|fill_cross)'` returned nothing; the sole
//! `fill_cross` token was the doc-comment mention inside the `align_self`
//! rustdoc). The three per-axis square spellings were genuinely absent; -42
//! landed them as trait defaults beside `.fill()`/`.hug()`.
//!
//! # AP#18 revert-replay (recorded at the -42 landing)
//! With the three builders landed, all four assertions are GREEN. Reverting the
//! production code (deleting a builder, or stubbing a body so it no longer
//! delegates to the mandated `flex_grow(1.0)`/`flex_shrink(1.0)`/
//! `align_self(SelfAlign::Start|Stretch)` channel) re-REDs this witness —
//! verified empirically at the landing (full sizable.rs revert → 4/4 RED at the
//! genuine presence assertions; per-builder `{ self }` stub probes → the
//! matching delegation test RED while the head stays found). The
//! band-aid-immune part: the assertion tracks the genuine per-axis delegation in
//! source (the exact single-channel writes the resolver composes), not a
//! return-value / trace proxy; comment-stripping ensures a doc-comment mention
//! alone cannot green it.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. It is the STANDING structural pin for the square vocabulary — any
//! regression that removes or hollows out the three per-axis builders (or the
//! `.fill()`/`.hug()` aggregates) must turn it RED again.
//!
//! # Registry
//! docs/build/sizing-ssot/INDEX.md

/// Read a file at an absolute path; an ABSENT file yields an EMPTY string (NOT a
/// panic) so a not-yet-extended `src/sizable.rs` fails the downstream presence
/// assertion with a clear message rather than an `unwrap` panic (right-reason RED
/// discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `fill_cross` (present today at sizable.rs:141)
/// cannot false-GREEN the presence assertions. Simple two-state scanner —
/// sufficient for signature matching (these signatures contain no string
/// literals, so the naive scanner cannot mis-handle a `//` inside a string).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so delegation-slice
/// matching is robust to rustfmt line-wrapping / indentation / multi-line bodies.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-widget source file
/// (relative to this crate's manifest dir).
fn widget_src_norm(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

/// The normalized source slice of a single trait method's body region: from the
/// method's `fn <name>` head up to (not including) the NEXT ` fn ` that follows it
/// — so a delegation assertion is scoped to THIS method and cannot be satisfied by
/// a different method's body. Returns the tail-to-end if the method is the last one
/// before the trait close. Pre-condition: the caller has already asserted the
/// method head is present (so `find` cannot miss); an absent method reads as an
/// empty region here, which fails the delegation assertion with a clear message
/// rather than panicking.
fn method_region(norm: &str, fn_head: &str) -> String {
    let Some(start) = norm.find(fn_head) else {
        return String::new();
    };
    let rest = &norm[start..];
    // Search AFTER the head token (skip its own leading `fn `) for the next ` fn `.
    let after_head = &rest[fn_head.len()..];
    match after_head.find(" fn ") {
        Some(end) => rest[..fn_head.len() + end].to_string(),
        None => rest.to_string(),
    }
}

/// True if `hay` contains any of the accepted spellings (tolerant of the one
/// optional space rustfmt would never insert but a hand edit might).
fn contains_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| hay.contains(n))
}

// ─────────────────────────────────────────────────────────────────────────────
// S4 · square builder #1 — `.fill_main()` ⇒ flex_grow(1.0) + flex_shrink(1.0)
// The main-axis half of `.fill()`: absorb the parent's free MAIN extent WITHOUT
// asserting a cross-axis opinion. GREENED by sizing-ssot-42 (standing pin).
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn sizable_fill_main_delegates_grow_and_shrink() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "sizing-ssot S4: crates/openapp-widget/src/sizable.rs could not be read \
         (expected to exist on this tree). The S4 square-vocabulary card extends \
         this file with `.fill_main()`."
    );

    // Presence FIRST (clean right-reason assertion today — the method is absent).
    assert!(
        contains_any(&norm, &["fn fill_main(", "fn fill_main ("]),
        "sizing-ssot S4 (sizable.rs — square vocabulary): `Sizable` must declare \
         `fn fill_main(self) -> Self` (the main-axis half of `.fill()`). Absent \
         today (`grep 'fn fill_main'` misses). Green ONLY by landing the real \
         builder; a doc-comment mention does not count (comments stripped)."
    );

    // Delegation slice — STUB-IMMUNE: the body must delegate to BOTH single-channel
    // builders, so a `{ self }` placeholder head cannot green it. `fill_main` is
    // grow+shrink per S4 (`flex_grow(1.0).flex_shrink(1.0)`), the exact main-axis
    // writes the resolver composes.
    let region = method_region(&norm, "fn fill_main");
    assert!(
        contains_any(&region, &["flex_grow(1.0)", "flex_grow (1.0)"]),
        "sizing-ssot S4: `fn fill_main` must delegate `flex_grow(1.0)` (absorb the \
         parent's free MAIN extent). Its body does not — a stub head cannot green \
         this. Body region seen: {region:?}"
    );
    assert!(
        contains_any(&region, &["flex_shrink(1.0)", "flex_shrink (1.0)"]),
        "sizing-ssot S4: `fn fill_main` must delegate `flex_shrink(1.0)` (yield \
         below basis on overflow, matching `.fill()`'s main-axis half). Its body \
         does not. Body region seen: {region:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// S4 · square builder #2 — `.hug_cross()` ⇒ align_self(SelfAlign::Start)
// The symmetric cross-axis HUG that `.hug()` (main-only) cannot spell today:
// size-to-content on the CROSS axis. GREENED by sizing-ssot-42 (standing pin).
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn sizable_hug_cross_delegates_align_self_start() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "sizing-ssot S4: crates/openapp-widget/src/sizable.rs could not be read \
         (expected to exist on this tree). The S4 square-vocabulary card extends \
         this file with `.hug_cross()`."
    );

    assert!(
        contains_any(&norm, &["fn hug_cross(", "fn hug_cross ("]),
        "sizing-ssot S4 (sizable.rs — square vocabulary): `Sizable` must declare \
         `fn hug_cross(self) -> Self` (cross-axis size-to-content; the symmetric \
         partner `.hug()` cannot spell today). Absent today. Green ONLY by landing \
         the real builder; a doc mention does not count (comments stripped)."
    );

    // Delegation slice — STUB-IMMUNE and Start-vs-Stretch discriminating: `Start`
    // is NOT a substring of `Stretch`, so this cannot be satisfied by a
    // `SelfAlign::Stretch` write.
    let region = method_region(&norm, "fn hug_cross");
    assert!(
        contains_any(
            &region,
            &[
                "align_self(SelfAlign::Start)",
                "align_self(SelfAlign :: Start)"
            ],
        ),
        "sizing-ssot S4: `fn hug_cross` must delegate `align_self(SelfAlign::Start)` \
         (size-to-content on the CROSS axis — NOT `Stretch`). Its body does not — a \
         stub head, or a Stretch write, cannot green this. Body region seen: {region:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// S4 · square builder #3 — `.fill_cross()` ⇒ align_self(SelfAlign::Stretch)
// The cross-axis FILL half of `.fill()`, given its own obvious name (previously
// spelled only `.align_self(SelfAlign::Stretch)`). GREENED by sizing-ssot-42;
// the comment-stripping keeps a doc-comment mention alone from greening it.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn sizable_fill_cross_delegates_align_self_stretch() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "sizing-ssot S4: crates/openapp-widget/src/sizable.rs could not be read \
         (expected to exist on this tree). The S4 square-vocabulary card extends \
         this file with `.fill_cross()`."
    );

    // Presence AFTER comment-stripping is the load-bearing discriminator here: the
    // raw file already contains `fill_cross()` in the sizable.rs:141 doc comment, so
    // this can ONLY pass once a real `fn fill_cross` head exists in stripped source.
    assert!(
        contains_any(&norm, &["fn fill_cross(", "fn fill_cross ("]),
        "sizing-ssot S4 (sizable.rs — square vocabulary): `Sizable` must declare \
         `fn fill_cross(self) -> Self` (the cross-axis fill half of `.fill()`, given \
         its own name). Absent today — the only `fill_cross` token in the file is \
         the doc-comment mention at sizable.rs:141, which is stripped before \
         matching. Green ONLY by landing the real builder."
    );

    let region = method_region(&norm, "fn fill_cross");
    assert!(
        contains_any(
            &region,
            &[
                "align_self(SelfAlign::Stretch)",
                "align_self(SelfAlign :: Stretch)",
            ],
        ),
        "sizing-ssot S4: `fn fill_cross` must delegate \
         `align_self(SelfAlign::Stretch)` (stretch to fill the CROSS axis). Its body \
         does not — a stub head cannot green this. Body region seen: {region:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// S4 · the square is COMPLETE — all three new per-axis spellings co-exist with the
// unchanged `.fill()` / `.hug()`. Pins that the vocabulary is authored as a set
// (one obvious spelling per square cell), not a partial landing that leaves a cell
// unspellable. GREENED by sizing-ssot-42 (standing set-completeness pin).
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn sizable_square_vocabulary_is_complete() {
    let norm = widget_src_norm("src/sizable.rs");

    assert!(
        !norm.is_empty(),
        "sizing-ssot S4: crates/openapp-widget/src/sizable.rs could not be read \
         (expected to exist on this tree)."
    );

    for head in ["fn fill_main(", "fn hug_cross(", "fn fill_cross("] {
        let spaced = head.replace('(', " (");
        assert!(
            norm.contains(head) || norm.contains(&spaced),
            "sizing-ssot S4 (square vocabulary): `Sizable` is missing `{head})` — \
             the square must land as a SET so every Hug|Fill cell on both axes has \
             one obvious spelling. `.fill()`/`.hug()` stay; the three per-axis \
             builders are added together. Green ONLY by landing all three."
        );
    }

    // The unchanged corners must remain: `.fill()` and `.hug()` are NOT removed by
    // S4 (they compose the new per-axis builders). Guards against a refactor that
    // greens the three new spellings by DELETING the aggregate ones.
    assert!(
        contains_any(&norm, &["fn fill(self)", "fn fill (self)"]),
        "sizing-ssot S4: `.fill()` must remain on `Sizable` (= fill_main + \
         fill_cross). S4 adds the per-axis spellings; it does not remove the \
         aggregate `.fill()`."
    );
    assert!(
        contains_any(&norm, &["fn hug(self)", "fn hug (self)"]),
        "sizing-ssot S4: `.hug()` must remain on `Sizable` (main-axis \
         `flex_grow(0.0)`). S4 adds `.hug_cross()`; it does not remove `.hug()`."
    );
}
