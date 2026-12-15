//! w6-02 anchor migration: popup measure now builds RootSolve with the same
//! live per-window scale pull; the old LayoutCtx constructor is retired.
//! SPEC guards for the **runtime layout-scale** seam of `openapp-widget`.
//!
//! The per-window `Runtime` now PULLS the real device scale from the live
//! window each frame (fixed in commit 4852b321: the dead `scale_factor: 1.0`
//! field was replaced by a `scale_provider` closure forwarding to
//! `WindowHandle::scale_factor()`, and the three per-frame context-build sites
//! read `self.scale_factor()`). These two witnesses began as intended-RED
//! truth-bombs and now stand **GREEN as the standing regression guard** for
//! that pull plumbing.
//!
//! HOUSE POLICY (precedent: `openapp-platform/tests/spec_red_lifecycle_main_
//! window.rs`, commit 4e72d7bb, + the `tests/spec_red_*.rs` family): each test
//! pins the DESIRED/documented contract. They were RED until the fix and are
//! now GREEN — do NOT weaken, `#[ignore]`, or delete them; they exist to catch
//! a regression of the per-frame pull back to a cached/frozen field.
//!
//! NOTE: a third witness, `scale_factor_field_doc_is_not_a_lie` (defect D), was
//! REMOVED in the remediation diff — its anchor was the false rustdoc string
//! "Pulled from the window during construction", which legitimately vanished
//! when the doc was rewritten to describe the per-frame pull. Per that
//! witness's own terminal clause ("Once the doc is CORRECTED, delete this
//! witness in the same diff"), it could not survive the fix and was removed.
//!
//! ## ARCHITECTURE — the PULL model (this is the contract these witnesses pin)
//!
//! ARCH's scale model is **logical-pixels-everywhere + scale-applied-ONCE-
//! at-paint** (§7.2 step 4 `canvas.scale` before the widget paint pass; §3.1:
//! 126) + **PULL**: the live device scale is READ ON DEMAND from the window
//! each frame, NOT pushed into the runtime via an event and NOT cached in a
//! stored field. `LayoutCtx.scale_factor` (ARCH:439) and `PaintCtx.scale_factor`
//! (ARCH:478) MUST carry the REAL scale so widgets can round-to-pixel.
//!
//! v0.1 deliberately has **no `UiEvent::ScaleFactorChanged` variant** (live-DPI
//! / monitor-swap = PLAN_V0_2 §10.1/§10.2, ARCH:2501) — so dropping winit's
//! `ScaleFactorChanged` is the *correct* v0.1 contract, pinned GREEN by
//! `openapp-platform/tests/seam_lifecycle_live_dpi_change_repaints.rs`. These
//! witnesses do NOT touch that; they guard the PULL plumbing on the read side.
//!
//! The contract these guard:
//!
//! * **Defect C (now GREEN) — the runtime PULLS the per-frame scale.** Under
//!   the PULL model the scale is sourced from a per-frame window read at the
//!   `PaintCtx` / `RootSolve` build sites — NOT
//!   from a stored `self.scale_factor` field and NOT from a construction-time
//!   seed (a cache contradicts pull). This guard fails if a future change
//!   reverts the build sites to a bare stored field.
//!
//! * **W1 (now GREEN) — the per-frame contexts carry the REAL window scale, not
//!   a `1.0` literal** (the behavioral face of defect C). Fails if the dead
//!   `1.0` initializer ever becomes the value's origin again.
//!
//! MECHANISM / why these mechanisms:
//!
//! * Defects C / W1 — SOURCE-STRUCTURE. A purely behavioral RED would assert
//!   `LayoutCtx.scale_factor == 2.0` after driving the runtime through a frame
//!   whose window reports `2.0`. But `Runtime` exposes no public scale
//!   getter/setter and the crate-private field carries no per-frame seam to
//!   drive headlessly without inventing production plumbing — so the honest,
//!   band-aid-immune witness reads `src/runtime.rs` (comments stripped) and
//!   asserts the structure the pull-model fix creates: the `LayoutEnv` /
//!   `PaintCtx` / `RootSolve` build sites SOURCE their
//!   `scale_factor` argument from a per-frame window pull (a
//!   `WindowHandle::scale_factor()`-shaped read), NOT from the stored
//!   `self.scale_factor` field and NOT from a `1.0` literal. They are GREEN
//!   while that read is present and would flip RED if it regressed.
//!
//! Per house convention the file is dependency-free (std-only) and ungated so
//! it always runs.

use std::fs;
use std::path::Path;

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune:
/// writing the required code in a COMMENT cannot green these tests.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the end
/// marker never appears. Panics with a re-anchoring hint if the start marker is
/// gone — pin TODAY's anchors; a rename must re-anchor, not delete.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this SPEC-RED runtime-scale witness pins was renamed or \
             moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Defect C — the runtime PULLS the per-frame scale from the window
// ─────────────────────────────────────────────────────────────────────────

/// Collect the runtime context-build sites where a `scale_factor` argument is
/// supplied to a `PaintCtx` / `LayoutCtx`, comments stripped. These are the
/// points the PULL model wires to a per-frame window read.
///
/// * `PaintCtx::new_with_damage(painter, theme, <scale>, ...)` — the per-frame
///   paint pass (runtime.rs:8685).
/// * `RootSolve { scale_factor: <scale>, .. }` — the persistent popup-root
///   request, carrying the same per-frame scale into the shared solve.
/// The assertion below targets the production RootSolve request and keeps
/// its negative controls.
///
/// RE-ANCHOR (P4.15 Taffy migration): the third site, the old per-frame
/// `let env = LayoutEnv { ... scale_factor: ... }` layout-pass driver, was
/// RETIRED when Taffy replaced the per-container layout driver (runtime.rs:12083
/// "P4.15.14-a — the old per-container layout driver (`LayoutEnv`, …)"). The
/// per-frame layout pass is now `self.layout(viewport)` (runtime.rs:11347),
/// which threads scale through Taffy's measure path, not a `LayoutEnv` struct —
/// so there is no `LayoutEnv` argument-site to read. The PULL contract is
/// unchanged: the surviving per-frame context builds must still source scale
/// from `self.scale_factor()` (the window pull), and the whole-file
/// `.scale_factor()` check below covers that the live read exists at all.
///
/// Each slice is taken from its anchor to a short end-marker so the witness
/// reads the actual argument expression, not the whole file.
fn runtime_scale_argument_sites(runtime_rs: &str) -> Vec<(&'static str, String)> {
    // Strip comment text before locating delimiters: paint documentation can
    // contain `);` before the live scale argument.
    let code = strip_comment_lines(runtime_rs);
    let runtime_rs = code.as_str();
    vec![
        (
            "PaintCtx::new_with_damage (paint pass)",
            strip_comment_lines(slice_between(
                runtime_rs,
                "runtime.rs",
                "PaintCtx::new_with_damage(",
                ");",
            )),
        ),
        (
            "RootSolve (popup measure)",
            strip_comment_lines(slice_between(
                runtime_rs,
                "runtime.rs",
                "let (resolved, rects, _) = self.solve_root(RootSolve {",
                ");",
            )),
        ),
    ]
}

// GUARD(defect C, PULL model): every per-frame context-build site must SOURCE
// the scale from a per-frame window read, NOT from the STORED `self.scale_factor`
// field (a frozen cache) and NOT from a construction-time seed (a cache
// contradicts pull) and NOT a setter pushed in from outside. GREEN since the fix
// wired `self.scale_factor()` (the provider→WindowHandle::scale_factor() pull)
// at every build site; flips RED if a regression reintroduces a bare
// `self.scale_factor` field-read.
#[test]
fn runtime_sources_per_frame_scale_from_the_window_not_a_stored_field() {
    let runtime_rs = src_file("runtime.rs");
    let sites = runtime_scale_argument_sites(&runtime_rs);

    // The whole-file (comments stripped) check that SOMEWHERE the runtime
    // performs a per-frame window scale read. The `WindowHandle` accessor is
    // `scale_factor()` (window.rs:798); a method-call form `.scale_factor()`
    // (note the parens — distinct from the bare `self.scale_factor` field
    // access) is the pull token. The stored field is read as `self.scale_factor`
    // WITHOUT a trailing `(` so the two are textually distinguishable.
    let runtime_stripped = strip_comment_lines(&runtime_rs);
    let has_window_pull = runtime_stripped.contains(".scale_factor()");

    // Per-site: the scale argument must NOT be the bare stored field. The fix
    // routes both surviving sites through `self.scale_factor()` (the pull).
    let still_feeds_stored_field: Vec<&'static str> = sites
        .iter()
        .filter(|(_, arg)| {
            // `self.scale_factor` present AND not as a method call
            // `self.scale_factor()` (which would BE a pull). The field access
            // is the substring `self.scale_factor` immediately followed by a
            // non-`(` char (`,`, whitespace, `)`), so detect the field form by
            // its absence of a following `(`.
            arg.contains("self.scale_factor") && !arg.contains("self.scale_factor()")
        })
        .map(|(label, _)| *label)
        .collect();

    // PULL satisfied iff: a per-frame window read exists in the runtime AND no
    // build site still sources the bare stored field.
    let pull_wired =
        has_window_pull && still_feeds_stored_field.is_empty() && every_site_pulls_scale(&sites);

    assert!(
        pull_wired,
        "CONTRACT (defect C, ARCH PULL model §3.1:126 / §7.2 step 4): \
         the per-window `Runtime` must SOURCE the device scale from the window \
         EACH FRAME (pull), feeding the REAL scale into `LayoutEnv.scale_factor` \
         / `PaintCtx` / `RootSolve` so widgets can \
         round-to-pixel. A stored/cached field or a construction-time seed does \
         NOT satisfy this — a cache contradicts pull; a setter pushed from \
         outside is the v0.2 event model ARCH explicitly defers. The platform \
         exposes the live scale on the handle (`WindowHandle::scale_factor()`, \
         window.rs:798) and PULLS it per-frame for paint+input \
         (app.rs:854/:1047/:1069); the runtime must read it the same way \
         (`scale_factor: self.scale_factor()`). CURRENT STATE: window pull \
         present = {has_pull}; build sites STILL feeding the bare stored field = \
         {bad_sites:?}. (Comment lines are stripped before every check; only \
         live code counts — a regression to a bare `self.scale_factor` field \
         read flips this RED.)",
        has_pull = has_window_pull,
        bad_sites = still_feeds_stored_field,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// W1 — the per-frame LayoutCtx/PaintCtx carry the REAL window scale,
//      not a hardcoded 1.0
// ─────────────────────────────────────────────────────────────────────────

// GUARD(W1, behavioral-intent / source-structural realization): the value the
// runtime feeds into `LayoutCtx.scale_factor` (ARCH:439) and
// `PaintCtx.scale_factor` (ARCH:478) every frame must be the REAL device scale
// the window reports — so on a 2.0 display the contexts carry 2.0 and widgets
// round-to-pixel correctly.
//
// WHY NOT a pure behavioral assert: there is no public seam on `Runtime` to (a)
// inject a window reporting a non-1.0 scale into a headless frame, nor (b) read
// back the `LayoutCtx`/`PaintCtx` scale the runtime built — the field is
// crate-private and no getter exists. Adding such a seam would be production
// plumbing this witness is not allowed to author. So W1 pins the SOURCE-side
// invariant that makes the behavior true: the chain `1.0 literal → stored field
// → context.scale_factor` must stay BROKEN. The scale that reaches the contexts
// must originate at a per-frame window read (`...scale_factor()`), NOT at a
// `scale_factor: 1.0` initializer.
//
// This complements (does not duplicate) the defect-C witness above: that one
// asserts the build sites don't read the bare stored field; THIS one asserts
// the dead `1.0` literal is no longer the value's ORIGIN — i.e. a 2.0 display
// would actually be observed, because the value is sourced live.
#[test]
fn per_frame_contexts_carry_the_real_window_scale_not_a_hardcoded_one() {
    let runtime_rs = src_file("runtime.rs");
    let stripped = strip_comment_lines(&runtime_rs);

    // (a) A per-frame window scale read must exist — the value's live ORIGIN.
    //     `WindowHandle::scale_factor()` (window.rs:798) is the accessor; a
    //     method-call `...scale_factor()` (with parens) is the pull token, as
    //     distinct from the bare field access `self.scale_factor` (no parens).
    let has_window_read = stripped.contains(".scale_factor()");

    // (b) The `scale_factor: 1.0` field initializer must no longer be the thing
    //     that feeds the contexts. Under the pull fix the stored field either
    //     disappears or is irrelevant to the per-frame value.
    let field_born_one = stripped.contains("scale_factor: 1.0");

    // (c) Confirm whether any per-frame context build still depends on the
    //     stored field. Reuse the same two surviving build sites as defect C.
    let sites = runtime_scale_argument_sites(&runtime_rs);
    let some_site_feeds_stored_field = sites
        .iter()
        .any(|(_, arg)| arg.contains("self.scale_factor") && !arg.contains("self.scale_factor()"));

    // The contexts carry the REAL scale IFF a live window read sources the value
    // AND no per-frame build site is still routing the `1.0`-seeded stored field
    // through.
    let carries_real_scale =
        has_window_read && !some_site_feeds_stored_field && every_site_pulls_scale(&sites);

    // Guard against a future vacuous pass: if NEITHER a window read NOR the 1.0
    // seed NOR any field-feeding site is present, the structural premise has
    // dissolved — re-anchor rather than silently green.
    assert!(
        field_born_one || some_site_feeds_stored_field || has_window_read,
        "SANITY (W1): none of the pinned anchors are present — the \
         `scale_factor: 1.0` initializer, the per-frame build sites feeding \
         `self.scale_factor`, AND any `.scale_factor()` window read are all \
         absent. The runtime-scale shape was refactored; re-anchor this witness \
         to the new shape, do NOT let it vacuous-green."
    );

    assert!(
        carries_real_scale,
        "CONTRACT (W1, ARCH:439/:478 + PULL §3.1:126 / §7.2 step 4): \
         the per-frame `LayoutCtx.scale_factor` and `PaintCtx.scale_factor` \
         must carry the REAL device scale the window reports — on a 2.0 \
         display the contexts must read 2.0, so widgets round-to-pixel. The \
         value's ORIGIN must be a per-frame window pull — `...scale_factor()` \
         (the `WindowHandle::scale_factor()` accessor, window.rs:798, which the \
         platform already pulls per-frame at app.rs:854/:1047/:1069) — NOT the \
         dead `scale_factor: 1.0` initializer flowing unchanged into \
         `PaintCtx::new_with_damage` / `RootSolve`. \
         CURRENT STATE: live window read present = {has_read}; a per-frame \
         build site still routes the `1.0`-seeded stored field = {still_bad}. \
         (Comments stripped; only live code counts.)",
        has_read = has_window_read,
        still_bad = some_site_feeds_stored_field,
    );
}

// RootSolve replaced the popup's local LayoutCtx construction. Keep its
// actual scale argument pinned, not just an unrelated whole-file pull token.
fn every_site_pulls_scale(sites: &[(&str, String)]) -> bool {
    !sites.is_empty()
        && sites
            .iter()
            .all(|(_, src)| strip_comment_lines(src).contains("self.scale_factor()"))
}
#[test]
fn scale_argument_pin_rejects_literal_stored_field_and_comment_only() {
    assert!(every_site_pulls_scale(&[(
        "control",
        "scale_factor: self.scale_factor()".to_owned()
    )]));
    for bad in [
        "scale_factor: 1.0",
        "scale_factor: self.scale_factor",
        "// scale_factor: self.scale_factor()",
    ] {
        assert!(!every_site_pulls_scale(&[("negative", bad.to_owned())]));
    }
    assert!(!every_site_pulls_scale(&[]));
}

#[test]
fn scale_argument_pin_ignores_comment_delimiters_but_not_live_literals() {
    let valid = "PaintCtx::new_with_damage(\n// documentation with );\nself.scale_factor());\nlet (resolved, rects, _) = self.solve_root(RootSolve { scale_factor: self.scale_factor() });";
    assert!(every_site_pulls_scale(&runtime_scale_argument_sites(valid)));
    let wrong = valid.replace("self.scale_factor()", "1.0");
    assert!(!every_site_pulls_scale(&runtime_scale_argument_sites(
        &wrong
    )));
}
