//! INTENTIONAL RED — SOURCE-PRESENCE witness for phase6.6 stream **A-sizing**
//! (card **A2**: declarative `width` / `height` on `LayoutStyle` + the
//! Some-gated `style.size.{width,height}` overlay stamp in the reconciler).
//!
//! EXPECTED TO FAIL until phase6.6 A2 lands the two `width` / `height` fields on
//! `LayoutStyle` and the two Some-gated `style.size.{width,height} =
//! dim_to_taffy(...)` writes in the shadow-tree W1b overlay-STAMP arm.
//!
//! ## Gap (re-derived current as of HEAD c6f915ba9)
//! * `crates/openapp-widget/src/layout.rs:613` — `pub struct LayoutStyle`
//!   carries ONLY `margin` + `min_width` / `min_height` / `max_width` /
//!   `max_height`. There is **no `width` and no `height` field** today (a
//!   preferred/definite size declaration). Confirmed: `grep -nE 'pub
//!   (width|height):' layout.rs` → none.
//! * `crates/openapp-widget/src/shadow.rs:1046-1084` — the W1b overlay-STAMP
//!   arm (`if layout_overlay_applies { … }`) stamps `style.margin` /
//!   `style.min_size.{width,height}` (via `compose_min_floor`) /
//!   `style.max_size.{width,height}` (via `dim_to_taffy`). There is **no
//!   `style.size.width` / `style.size.height` write anywhere in shadow.rs**
//!   today. Confirmed: `grep -nE 'style\.size\.(width|height)' shadow.rs` →
//!   none.
//!
//! ## Why RED (and band-aid-immune)
//! This is a NEW/greenfield public field + a NEW reconciler stamp. A behavioral
//! test that reads `LayoutStyle { width: … }` or asserts a laid-out rect honored
//! a declared width would not COMPILE today (the field is absent) — an invalid
//! "RED". So per the AP#15 SOURCE-PRESENCE idiom (precedent:
//! `tests/spec_red_runtime_scale_factor.rs`, `tests/spec_red_window_size_api.rs`)
//! this witness reads the crate SOURCE TEXT with line-comments STRIPPED and
//! asserts the FULL spec'd shape is PRESENT:
//!   1. `LayoutStyle` has `pub width: Option<openapp_style::Dimension>` AND
//!      `pub height: Option<openapp_style::Dimension>`.
//!   2. the W1b overlay-STAMP region (sliced from the `W1b … OVERLAY STAMP`
//!      anchor to the `let ctx = WindowNodeCtx` boundary, so a write elsewhere
//!      in the file cannot false-green) contains a Some-gated
//!      `style.size.width = dim_to_taffy(...)` AND a Some-gated
//!      `style.size.height = dim_to_taffy(...)` write — `dim_to_taffy`
//!      (shadow.rs:2654) already finitizes NaN/±Inf/neg → 0, so the overlay
//!      cannot drive a non-finite extent into the taffy solve.
//! Comments are stripped before every check, so writing the field/stamp in a
//! COMMENT cannot green these tests. Per-axis `Some`-gating means an unset
//! width/height leaves taffy's `Auto` (no definite size) — byte-identical to
//! HEAD for any widget that does not declare a size.
//!
//! ## Greens on
//! phase6.6 A2: add `pub width` / `pub height` (`Option<openapp_style::
//! Dimension>`) to `LayoutStyle`, and add the two Some-gated `style.size.
//! {width,height} = dim_to_taffy(ls.{width,height})` writes inside the W1b
//! overlay-STAMP arm alongside the existing margin/min/max stamps.
//!
//! ## AP#18 revert-replay
//! After A2 greens this, reverting EITHER the two struct fields OR the two
//! W1b `style.size.*` stamps must flip the corresponding assertion RED again.
//! The two assertions are independent (struct-presence vs reconciler-stamp), so
//! a partial implementation (fields without the stamp, or vice-versa) is caught.
//!
//! ## DO NOT delete / DO NOT #[ignore]
//! This witness is committed to `main` UN-`#[ignore]`'d and STAYS RED until A2
//! wires the production code. Do NOT add `#[ignore]`, delete it, comment it out,
//! or weaken/invert its assertions to "fix CI" — its RED status IS the executable
//! acceptance gate for A2. Flip it GREEN only by landing the real wiring. If an
//! anchor moves, RE-ANCHOR the slice; do not delete.
//!
//! Registry → docs/build/phase6.6/INDEX.md (RED-test registry, stream A-sizing).
//!
//! House convention: dependency-free (std-only), ungated, always runs.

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
/// writing the required field/stamp in a COMMENT cannot green these tests.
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
             region this SPEC-RED p66 layout-style-sizing witness pins was \
             renamed or moved. Re-anchor the witness to the new shape; do NOT \
             delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// Collapse all ASCII whitespace runs to a single space so the field / stamp
/// assertions are insensitive to line-wrapping / indentation (e.g. a field
/// whose type is rustfmt-wrapped across two lines).
fn squash_ws(src: &str) -> String {
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// A2 part 1 — `LayoutStyle` carries declarative `width` + `height` fields
// ─────────────────────────────────────────────────────────────────────────

/// Slice the `LayoutStyle` struct body (comments stripped, whitespace squashed)
/// from its `pub struct LayoutStyle {` anchor to the closing `}` of the struct.
fn layout_style_struct_body() -> String {
    let layout_rs = src_file("layout.rs");
    // `pub struct LayoutStyle {` … up to the first standalone `}` that closes
    // it. The struct has no nested braces, so the next `}` after the anchor IS
    // the struct close.
    let body = slice_between(&layout_rs, "layout.rs", "pub struct LayoutStyle {", "}");
    squash_ws(&strip_comment_lines(body))
}

// GUARD(A2, struct-presence): `LayoutStyle` must declare a preferred/definite
// `width` AND `height`, each an `Option<openapp_style::Dimension>` (the same
// type the existing `min_*` / `max_*` clamps carry). RED today because neither
// field exists; greens when A2 adds them.
#[test]
fn layout_style_has_pub_width_and_height_dimension_fields() {
    let body = layout_style_struct_body();

    // SANITY: confirm we sliced the real struct (the existing fields are
    // present) so a refactor that dissolved the struct can't vacuous-pass.
    assert!(
        body.contains("pub margin :") || body.contains("pub margin:"),
        "SANITY: the sliced `LayoutStyle` body does not contain its existing \
         `pub margin` field — the struct was refactored or the anchor moved. \
         Re-anchor this witness to the new shape; do NOT let it vacuous-green. \
         Sliced body = {body:?}"
    );

    // The spec'd shape (whitespace-squashed): `pub width : Option < \
    // openapp_style :: Dimension >` and the `height` twin. We accept both the
    // raw `openapp_style::Dimension` path and a bare `Dimension` (a `use`'d
    // alias) to avoid pinning the exact import form — but DO require the field
    // name + `pub` + `Option<… Dimension>`.
    let has_width = (body.contains("pub width : Option < openapp_style :: Dimension >")
        || body.contains("pub width : Option < Dimension >"))
        // tolerate rustfmt's no-space-before-colon variant
        || body.replace(" :", ":").replace(": ", ":").contains("pub width:Option<openapp_style::Dimension>")
        || body.replace(" :", ":").replace(": ", ":").contains("pub width:Option<Dimension>");
    let has_height = (body.contains("pub height : Option < openapp_style :: Dimension >")
        || body.contains("pub height : Option < Dimension >"))
        || body
            .replace(" :", ":")
            .replace(": ", ":")
            .contains("pub height:Option<openapp_style::Dimension>")
        || body
            .replace(" :", ":")
            .replace(": ", ":")
            .contains("pub height:Option<Dimension>");

    assert!(
        has_width && has_height,
        "CONTRACT (phase6.6 A2, gap layout.rs:613): the first-class \
         `LayoutStyle` layout-box contribution must carry a DECLARATIVE \
         preferred size — `pub width: Option<openapp_style::Dimension>` AND \
         `pub height: Option<openapp_style::Dimension>` — alongside the existing \
         `margin` / `min_*` / `max_*` fields, so a participating widget can \
         declare a definite width/height that the reconciler stamps onto its \
         shadow node (taffy clamps it by min/max natively; unset = `None` = \
         byte-identical to HEAD). CURRENT STATE: width field present = {has_w}; \
         height field present = {has_h}. (Comments stripped, whitespace squashed; \
         only live code counts.)",
        has_w = has_width,
        has_h = has_height,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A2 part 2 — the W1b overlay-STAMP arm writes a Some-gated definite size
// ─────────────────────────────────────────────────────────────────────────

/// Slice the W1b overlay-STAMP region (comments stripped, whitespace squashed):
/// from the `W1b … LAYOUT-STYLE OVERLAY STAMP` anchor up to the
/// `let ctx = WindowNodeCtx` boundary that closes the stamp arm. Pinning the
/// region (not the whole file) makes the assertion band-aid-immune to a
/// `style.size.*` write smuggled into an UNRELATED arm (e.g. the scroll /
/// structural / grid-child paths the overlay gate deliberately excludes).
fn w1b_stamp_region() -> String {
    let shadow_rs = src_file("shadow.rs");
    let region = slice_between(
        &shadow_rs,
        "shadow.rs",
        "W1b — LAYOUT-STYLE OVERLAY STAMP",
        "let ctx = WindowNodeCtx",
    );
    squash_ws(&strip_comment_lines(region))
}

// GUARD(A2, reconciler-stamp): the W1b overlay-STAMP arm must, in addition to
// its margin/min/max stamps, write the declared definite size onto the node —
// a Some-gated `style.size.width = dim_to_taffy(...)` AND `style.size.height =
// dim_to_taffy(...)`, routed through the SAME finitizing `dim_to_taffy` helper
// (NaN/±Inf/neg → 0) the min/max stamps use. RED today because no
// `style.size.{width,height}` write exists; greens when A2 adds the two stamps.
#[test]
fn w1b_stamp_writes_some_gated_definite_size_via_dim_to_taffy() {
    let region = w1b_stamp_region();

    // SANITY: confirm we sliced the real STAMP arm (its existing min/max stamps
    // are present) so a refactor that moved/renamed the arm can't vacuous-pass.
    assert!(
        region.contains("style . max_size . width = clamp_to_taffy")
            || region.contains("style.max_size.width = clamp_to_taffy")
            || region.contains("style . min_size . width")
            || region.contains("style.min_size.width"),
        "SANITY: the sliced W1b overlay-STAMP region does not contain its \
         existing min/max size stamps — the arm was refactored or the anchor \
         moved. Re-anchor this witness; do NOT let it vacuous-green. \
         Sliced region = {region:?}"
    );

    // The spec'd writes (whitespace-squashed): `style . size . width = \
    // dim_to_taffy (` and the `height` twin. We require the `dim_to_taffy`
    // routing (the finitizer) — a raw `taffy::Dimension::length(v)` that
    // bypasses finitization would NOT satisfy the contract (it could drive a
    // NaN/±Inf extent into the solve).
    let has_width_stamp = region.contains("style . size . width = dim_to_taffy")
        || region.contains("style.size.width = dim_to_taffy");
    let has_height_stamp = region.contains("style . size . height = dim_to_taffy")
        || region.contains("style.size.height = dim_to_taffy");

    // The Some-gating: the stamps must sit under `if let Some(... ) = ls.width`
    // / `ls.height` (or an equivalent `Some` guard naming the field) so an
    // unset width/height leaves taffy's `Auto`. We assert the field is READ
    // from the layout-style binding in the region — a definite write that
    // unconditionally overrode would NOT be Some-gated and would regress the
    // "unset == HEAD" invariant.
    let reads_width_field = region.contains("ls . width") || region.contains("ls.width");
    let reads_height_field = region.contains("ls . height") || region.contains("ls.height");

    assert!(
        has_width_stamp && has_height_stamp && reads_width_field && reads_height_field,
        "CONTRACT (phase6.6 A2, gap shadow.rs:1046-1084): the W1b overlay-STAMP \
         arm must stamp the DECLARED definite size onto the shadow node — a \
         Some-gated `style.size.width = dim_to_taffy(ls.width)` AND \
         `style.size.height = dim_to_taffy(ls.height)` — alongside the existing \
         margin/min/max stamps, routed through the finitizing `dim_to_taffy` \
         (shadow.rs:2654; NaN/±Inf/neg → 0) so a bad overlay length cannot hang \
         the taffy solve. Per-axis `Some`-gating keeps an unset axis at taffy's \
         `Auto` (byte-identical to HEAD). CURRENT STATE: width stamp present = \
         {has_w}; height stamp present = {has_h}; reads ls.width = {rw}; reads \
         ls.height = {rh}. (Comments stripped, whitespace squashed, region \
         sliced to the W1b STAMP arm; only live code in that arm counts — a \
         `style.size.*` write in another arm cannot green this.)",
        has_w = has_width_stamp,
        has_h = has_height_stamp,
        rw = reads_width_field,
        rh = reads_height_field,
    );
}
