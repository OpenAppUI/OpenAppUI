//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6, stream E-path-builder,
//! card E1 (the public `PathBuilder` + `PathSegment` path-construction surface).
//!
//! **EXPECTED TO FAIL until phase6.6 E1 lands a public `pub struct PathBuilder`
//! with `move_to` / `line_to` / `quad_to` / `cubic_to` / `close` / `build()`
//! (returning `Path`), a feature-independent `pub enum PathSegment`, and the
//! `pub use path::PathBuilder;` / `pub use path::PathSegment;` crate-root
//! re-exports in `crates/openapp-paint/src/path.rs` + `src/lib.rs`.**
//!
//! # Gap (file:line — re-derived on the current tree)
//!
//! `crates/openapp-paint/src/path.rs` defines `pub struct Path` at line 11 but
//! ships ONLY `Path::new()` (an empty path, line 25) plus a test-only
//! `rect_for_test` seam (line 45). Its `skia: Option<skia_safe::Path>` field is
//! `pub(crate)` (line 18), so NO downstream crate can construct a non-empty
//! `Path` — there is no public path-CONSTRUCTION API at all. Concretely, today:
//!   - there is NO `pub struct PathBuilder` in `openapp-paint`
//!     (the only `PathBuilder` tokens in the crate are the INTERNAL
//!     `skia_safe::PathBuilder` used inside `src/icon.rs:518` and
//!     `src/skia/painter.rs:1866` — foreign-type, `pub(crate)`, not a public
//!     openapp-paint type);
//!   - there is NO `pub enum PathSegment` in `openapp-paint`
//!     (the only `PathSegment` tokens are the foreign
//!     `usvg::tiny_skia_path::PathSegment` match arms inside `src/icon.rs:521-533`);
//!   - `src/lib.rs:73` re-exports ONLY `pub use path::Path;` — there is no
//!     `pub use path::PathBuilder;` and no `pub use path::PathSegment;`.
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard; this matters
//! here because `src/icon.rs` mentions `PathBuilder`/`PathSegment` in BOTH code
//! (foreign-typed) and doc-comments, and `src/path.rs:8-9` mentions
//! "path-building methods" in prose).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield API
//! surface that has no symbol to link against yet (direct precedent in THIS
//! crate: `tests/spec_red_p66_color_from_hex_surface.rs`,
//! `tests/spec_red_p61_icon_resource_surface.rs`, and
//! `tests/spec_red_arch-s7-paint-core.rs`). It uses only `std::fs`, so it
//! compiles today with no new API named and no new dependency. A missing target
//! file is read as `""` (NOT `.expect()`-ed) so each failure lands at its genuine
//! source-presence claim ("the spec'd symbol is absent"), never a file-not-found
//! panic.
//!
//! A behavioral path-pixel witness is INFEASIBLE today: `MockPainter` records
//! `fill_path`/`stroke_path` as `PaintCall::Other` with NO geometry capture
//! (`crates/openapp-paint/src/test_support/mock.rs:286-289`), and a real Skia
//! pixel-readback witness cannot even CONSTRUCT a non-empty `Path` without the
//! `PathBuilder` this card adds (the `skia` field is `pub(crate)`; only the
//! test-only `rect_for_test` seam can build geometry, and it bypasses the
//! builder under test). So a behavioral test that named `PathBuilder` would not
//! COMPILE (an invalid "RED") — hence the source-presence shape. The BEHAVIORAL
//! observables (a `PathBuilder` accumulating move/line/quad/cubic/close segments,
//! `build()` lowering them onto `skia_safe::PathBuilder` exactly as
//! `src/icon.rs:518-538` does, then `Painter::fill_path` rastering a non-empty
//! footprint via the real SkiaPainter readback harness — precedent
//! `tests/behav_shadow_spread_inflates_footprint.rs`) are authored by the
//! EXECUTION maker once the symbols exist; this witness guards the SHAPE so the
//! frozen surface can't drift.
//!
//! Band-aid-immune: the FULL spec'd signatures are pinned comment-stripped — a
//! doc-comment mention of `PathBuilder`/`PathSegment` cannot satisfy them, the
//! foreign `skia_safe::PathBuilder` / `usvg::...::PathSegment` tokens cannot
//! satisfy them (the guards require the bare `pub struct PathBuilder` /
//! `pub enum PathSegment` definitions), `build()` must return `Path` (not a bare
//! method name), and the crate-root must re-export BOTH symbols (so the type is
//! reachable off the `openapp_paint::` path the `CustomPaint` widget [card E2]
//! consumes), not merely define them in-module.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **E1** greens this by landing, in `crates/openapp-paint/src/path.rs`:
//!   - `pub struct PathBuilder` accumulating a feature-independent
//!     `Vec<PathSegment>`;
//!   - the chainable mutators `pub fn move_to(&mut self, ...) -> &mut Self`,
//!     `line_to`, `quad_to(ctrl, to)`, `cubic_to(c1, c2, to)`, `close`, and
//!     `pub fn build(self) -> Path` which (under `#[cfg(feature = "skia")]`)
//!     lowers each `PathSegment` onto `skia_safe::PathBuilder` exactly as the
//!     internal precedent at `src/icon.rs:518-538` (MoveTo→move_to, LineTo→
//!     line_to, QuadTo→quad_to, CubicTo→cubic_to, Close→close, then `detach()`),
//!     populating `Path.skia`; under no-skia it yields a `Path` whose `skia`
//!     field stays `None` (identical degradation to every Skia-gated primitive);
//!   - `pub enum PathSegment` (the feature-independent geometry IR —
//!     `MoveTo`/`LineTo`/`QuadTo`/`CubicTo`/`Close`);
//! plus `src/lib.rs` `pub use path::PathBuilder;` and `pub use path::PathSegment;`
//! alongside the existing `pub use path::Path;` (lib.rs:73). NO new `Painter`
//! trait method is needed — `Painter::fill_path`/`stroke_path` already exist
//! (`src/painter.rs:184,187`) and are implemented on `SkiaPainter`
//! (`src/skia/painter.rs:1513,1530`). Reverting the `PathBuilder`/`PathSegment`
//! definitions OR either re-export line re-REDs the corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card E1 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream E-path-builder,
//! card E1). Sibling source-presence shape:
//! `crates/openapp-paint/tests/spec/spec_red_p66_color_from_hex_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet. A missing target file IS the absence the gap asserts, so we map it
/// to `""` rather than `.expect()`-ing — every failure then lands at its genuine
/// source-presence claim, never a file-not-found panic.
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom). This is load-bearing here: `src/icon.rs`
/// and `src/path.rs` BOTH mention "PathBuilder" / "path-building" in prose.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized `src/path.rs` (it exists today but
/// carries neither `PathBuilder` nor `PathSegment` — only the empty `Path`).
fn path_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/path.rs")))
}

/// Comment-stripped + whitespace-normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// SPEC-RED (a): a public `pub struct PathBuilder` is defined in `src/path.rs`.
// The bare `pub struct PathBuilder` form is required, so the INTERNAL foreign
// `skia_safe::PathBuilder` references (src/icon.rs:518, src/skia/painter.rs:1866)
// — which are method-qualified `skia_safe::PathBuilder::new()`, never a struct
// DEFINITION — cannot false-green it, and a doc-comment mention cannot either.
#[test]
fn path_builder_struct_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub struct PathBuilder"),
        "phase6.6 E-path-builder (card E1) requires a public `pub struct PathBuilder` \
         in `crates/openapp-paint/src/path.rs` (the path-construction API — today the \
         only way to build a non-empty `Path` is the test-only `rect_for_test` seam at \
         `src/path.rs:45`; the `skia` field is `pub(crate)`, line 18). The only \
         `PathBuilder` tokens in the crate are the INTERNAL foreign \
         `skia_safe::PathBuilder` at `src/icon.rs:518` / `src/skia/painter.rs:1866`. \
         Absent today (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (b): `pub fn move_to(` is present in `src/path.rs`.
#[test]
fn path_builder_move_to_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub fn move_to("),
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::move_to(...)` (start a \
         new subpath) in `crates/openapp-paint/src/path.rs`. Absent today — no public \
         `pub fn move_to(` (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (c): `pub fn line_to(` is present in `src/path.rs`.
#[test]
fn path_builder_line_to_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub fn line_to("),
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::line_to(...)` (straight \
         segment) in `crates/openapp-paint/src/path.rs`. Absent today — no public \
         `pub fn line_to(` (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (d): `pub fn quad_to(` is present in `src/path.rs`.
#[test]
fn path_builder_quad_to_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub fn quad_to("),
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::quad_to(ctrl, to)` \
         (quadratic bezier — lowers 1:1 onto `skia_safe::PathBuilder::quad_to`, the \
         precedent at `src/icon.rs:527`) in `crates/openapp-paint/src/path.rs`. Absent \
         today — no public `pub fn quad_to(` (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (e): `pub fn cubic_to(` is present in `src/path.rs`.
#[test]
fn path_builder_cubic_to_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub fn cubic_to("),
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::cubic_to(c1, c2, to)` \
         (cubic bezier — lowers 1:1 onto `skia_safe::PathBuilder::cubic_to`, the \
         precedent at `src/icon.rs:530`) in `crates/openapp-paint/src/path.rs`. Absent \
         today — no public `pub fn cubic_to(` (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (f): `pub fn close(` is present in `src/path.rs`.
#[test]
fn path_builder_close_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub fn close("),
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::close(...)` (close the \
         current subpath — `skia_safe::PathBuilder::close`, the precedent at \
         `src/icon.rs:533`) in `crates/openapp-paint/src/path.rs`. Absent today — no \
         public `pub fn close(` (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (g): `pub fn build(` returning `Path` is present in `src/path.rs`.
// The return type is pinned (comment-stripped + ws-normalized) so a bare
// `build` method name cannot satisfy it — `build()` MUST finalize into a `Path`
// (the type `Painter::fill_path`/`stroke_path` consume), the one method that
// lowers the accumulated `Vec<PathSegment>` onto `skia_safe::Path` via `detach()`.
#[test]
fn path_builder_build_returns_path_per_phase6_6_e1() {
    let src = path_src_code();
    let self_form = src.contains("pub fn build(self) -> Path");
    let mut_self_form = src.contains("pub fn build(mut self) -> Path");
    let ref_self_form = src.contains("pub fn build(&self) -> Path");
    assert!(
        self_form || mut_self_form || ref_self_form,
        "phase6.6 E-path-builder (card E1) requires `PathBuilder::build` to RETURN a \
         `Path` (e.g. `pub fn build(self) -> Path`) in \
         `crates/openapp-paint/src/path.rs` — the finalizer that lowers the accumulated \
         `Vec<PathSegment>` onto `skia_safe::Path` (mirroring the `detach()` precedent \
         at `src/icon.rs:538`) so `Painter::fill_path`/`stroke_path` (already declared at \
         `src/painter.rs:184,187`) get real geometry. Today: found-self-form={self_form}, \
         found-mut-self-form={mut_self_form}, found-ref-self-form={ref_self_form} \
         (checked comment-stripped + ws-normalized). Land card E1."
    );
}

// SPEC-RED (h): a free `pub enum PathSegment` is defined in `src/path.rs`.
// The bare `pub enum PathSegment` form is required so the foreign
// `usvg::tiny_skia_path::PathSegment` match arms in `src/icon.rs:521-533` (a
// DIFFERENT, foreign type, never a `pub enum` definition) cannot false-green it.
#[test]
fn path_segment_enum_is_declared_per_phase6_6_e1() {
    let src = path_src_code();
    assert!(
        src.contains("pub enum PathSegment"),
        "phase6.6 E-path-builder (card E1) requires a free `pub enum PathSegment` (the \
         feature-INDEPENDENT geometry IR the builder accumulates — \
         `MoveTo`/`LineTo`/`QuadTo`/`CubicTo`/`Close`) in \
         `crates/openapp-paint/src/path.rs`, so `PathBuilder`/`Path` exist + round-trip \
         in BOTH the default (no-skia) and `skia` feature sets. The only `PathSegment` \
         tokens in the crate are the foreign `usvg::tiny_skia_path::PathSegment` arms at \
         `src/icon.rs:521-533`. Absent today (checked comment-stripped). Land card E1."
    );
}

// SPEC-RED (i): `src/lib.rs` re-exports `PathBuilder` from the `path` module at
// the crate root (alongside the existing `pub use path::Path;` at lib.rs:73), so
// the builder is reachable on the `openapp_paint::PathBuilder` path that the
// `CustomPaint` widget (card E2) and the umbrella crate consume — not merely
// defined in-module. Reverting this line re-REDs (AP#18) independently of (a).
#[test]
fn lib_reexports_path_builder_per_phase6_6_e1() {
    let src = lib_src_code();
    let reexports_builder = src.contains("pub use path::PathBuilder")
        || src.contains("pub use path::{") && {
            // tolerate a grouped `pub use path::{Path, PathBuilder, PathSegment};`
            // form (rustfmt may collapse the three re-exports into one group).
            let after = src.split("pub use path::{").nth(1).unwrap_or("");
            let group = after.split('}').next().unwrap_or("");
            group.contains("PathBuilder")
        };
    assert!(
        reexports_builder,
        "phase6.6 E-path-builder (card E1) requires `src/lib.rs` to re-export \
         `PathBuilder` from the `path` module at the crate root — either \
         `pub use path::PathBuilder;` or a grouped `pub use path::{{Path, PathBuilder, \
         PathSegment}};` — alongside the existing `pub use path::Path;` (lib.rs:73), so \
         the type is reachable as `openapp_paint::PathBuilder` for the `CustomPaint` \
         widget (card E2). Today lib.rs re-exports ONLY `pub use path::Path;` (checked \
         comment-stripped). Land card E1."
    );
}

// SPEC-RED (j): `src/lib.rs` re-exports `PathSegment` from the `path` module at
// the crate root. Pinned independently from (i) so deleting EITHER re-export
// re-REDs its own assertion (AP#18).
#[test]
fn lib_reexports_path_segment_per_phase6_6_e1() {
    let src = lib_src_code();
    let reexports_segment = src.contains("pub use path::PathSegment")
        || src.contains("pub use path::{") && {
            let after = src.split("pub use path::{").nth(1).unwrap_or("");
            let group = after.split('}').next().unwrap_or("");
            group.contains("PathSegment")
        };
    assert!(
        reexports_segment,
        "phase6.6 E-path-builder (card E1) requires `src/lib.rs` to re-export \
         `PathSegment` from the `path` module at the crate root — either \
         `pub use path::PathSegment;` or a grouped `pub use path::{{Path, PathBuilder, \
         PathSegment}};` — alongside `pub use path::Path;` (lib.rs:73). Today lib.rs \
         re-exports ONLY `pub use path::Path;` (checked comment-stripped). Land card E1."
    );
}
