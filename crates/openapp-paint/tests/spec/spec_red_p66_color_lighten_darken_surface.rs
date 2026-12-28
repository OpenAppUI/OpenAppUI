//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6 Sizing, Color &
//! Theme-Equality, stream **B-color** (the `Color::{lighten,darken}` HSL surface).
//!
//! **EXPECTED TO FAIL until phase6.6 card B2 lands `pub fn lighten(self, f: f32)
//! -> Color` + `pub fn darken(self, f: f32) -> Color` as inherent methods on the
//! existing `openapp_paint::Color` newtype, operating on a REAL `rgb<->hsl` path
//! (a private `to_hsl`/`from_hsl`/lightness helper distinct from the existing
//! HSV `from_hsv`), in `crates/openapp-paint/src/color_convert.rs` (or
//! `src/color.rs`).**
//!
//! # Gap (file:line — re-derived on the current tree @ c6f915ba9)
//!
//! The `Color` newtype is `pub struct Color(pub u32)` at
//! `crates/openapp-paint/src/color.rs:9`. Today it carries only
//! `rgb`/`rgba`/`from_rgba_u32`/`with_alpha` + `r`/`g`/`b`/`a` accessors
//! (`color.rs:13-53`) plus the HSV conversion surface
//! `from_hsv`/`hue`/`saturation`/`value` (`color_convert.rs:43-157`). There is:
//!   - NO `pub fn lighten` / `pub fn darken` anywhere
//!     (`grep -rnE 'fn (lighten|darken)' crates/openapp-paint/src` is empty);
//!   - NO HSL path at all — the crate has HSV (`from_hsv`, value `V = max`) but
//!     NOT HSL (`grep -rniwE 'hsl|lightness' crates/openapp-paint/src` is empty).
//!     HSL lightness `L = (max + min) / 2` differs from HSV value `V = max`, so a
//!     maker CANNOT satisfy "perceptual-ish via HSL" by aliasing `from_hsv`.
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield public
//! API surface that has no symbol to link against yet (direct precedent in THIS
//! crate: `tests/spec_red_p61_icon_resource_surface.rs` and
//! `tests/spec_red_arch-s7-paint-core.rs`). It uses only `std::fs`, so it
//! compiles today with no new API named and no new dependency. A missing target
//! file is read as `""` (NOT `.expect()`-ed) so each failure lands at its genuine
//! source-presence claim ("the spec'd symbol is absent"), never a file-not-found
//! panic.
//!
//! Band-aid-immunity: the guard requires BOTH the `f32 -> Color` (or `-> Self`)
//! signature on `lighten`/`darken` INSIDE an `impl Color` block AND a DISTINCT
//! HSL helper (a whole-word `hsl`/`from_hsl`/`lightness` symbol that is not the
//! existing `from_hsv`) — so a maker cannot green it by re-using the HSV path,
//! and cannot green it with a method that takes no fraction or returns the wrong
//! type. The BEHAVIORAL observables (lighten raises HSL `L` toward 1.0 / darken
//! lowers it toward 0.0, both clamped, hue/saturation/alpha preserved) are
//! authored by the EXECUTION maker when the symbols exist — see card B2. This
//! witness guards the SHAPE so the frozen surface can't drift.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **B2** greens this by landing, in `color_convert.rs` (or `color.rs`):
//!   - `pub fn lighten(self, f: f32) -> Color` and
//!     `pub fn darken(self, f: f32) -> Color` as inherent methods on `Color`
//!     (they ride the existing `pub use color::{Color, ...}` re-export — zero
//!     re-export edits needed for B2);
//!   - a small private `rgb<->hsl` path (`to_hsl`/`from_hsl` or a `lightness`
//!     helper): decompose packed sRGB to HSL, nudge `L` by the clamped fraction
//!     toward 1.0 (lighten) / 0.0 (darken), clamp `L` into `[0, 1]`, preserve
//!     hue/saturation/alpha, recompose.
//! Reverting EITHER method OR the HSL helper re-REDs the matching assertion
//! below (AP#18 revert-replay).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card B2 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream B — Color surface,
//! card B2). Sibling shape:
//! `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case this witness is RED for — a missing file IS the
/// absence the gap asserts, so we map it to `""` rather than `.expect()`-ing).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom).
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

/// The two source files that may carry the new surface, comment-stripped and
/// whitespace-normalized, concatenated. The plan permits the `lighten`/`darken`
/// methods + the HSL helper to live in EITHER `color_convert.rs` (the existing
/// conversion home — `from_hsv` lives here) OR `color.rs` (the newtype's home),
/// so the guard reads BOTH and asserts presence across the pair. Reading both
/// also means the guard does not pin the maker to one file while still demanding
/// the symbols exist somewhere in the `Color` color surface.
fn color_surface_code() -> String {
    let convert = normalize_ws(&strip_comments(&read_crate_src("src/color_convert.rs")));
    let color = normalize_ws(&strip_comments(&read_crate_src("src/color.rs")));
    format!("{convert}\n{color}")
}

/// True iff `needle` appears in `hay` as a whole word — i.e. the char before and
/// after the match are not Rust identifier characters (`[A-Za-z0-9_]`). This is
/// what distinguishes a DISTINCT `hsl` symbol from the existing `from_hsv` (the
/// substring `hsv` is not `hsl`, but we also must not let `from_hsl_foo` etc.
/// matter — whole-word keeps the guard honest).
fn contains_word(hay: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    let hb = hay.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = hay[start..].find(needle) {
        let abs = start + pos;
        let before_ok = abs == 0 || !is_ident_byte(hb[abs - 1]);
        let after_idx = abs + nb.len();
        let after_ok = after_idx >= hb.len() || !is_ident_byte(hb[after_idx]);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

// SPEC-RED (a): `pub fn lighten(self, _: f32) -> Color` (or `-> Self`) exists in
// an `impl Color` block (color_convert.rs or color.rs).
//
// Band-aid-immune: requires the f32-fraction parameter AND a `Color`/`Self`
// return — a no-arg or wrong-return alias cannot satisfy it.
#[test]
fn color_lighten_fn_with_f32_returning_color_is_declared_per_phase66_b2() {
    let src = color_surface_code();
    // Must sit inside an `impl Color` block (the inherent-method home).
    assert!(
        src.contains("impl Color"),
        "phase6.6 stream B (card B2) requires the `Color` inherent-method surface \
         (`impl Color {{ … }}`) in `crates/openapp-paint/src/color_convert.rs` or \
         `src/color.rs`. Not found (checked comment-stripped). Land card B2."
    );
    let has_lighten = src.contains("pub fn lighten(self, f: f32) -> Color")
        || src.contains("pub fn lighten(self, f: f32) -> Self");
    assert!(
        has_lighten,
        "phase6.6 stream B (card B2) requires `pub fn lighten(self, f: f32) -> Color` \
         (or `-> Self`) as an inherent method on `Color` (raise HSL lightness toward \
         1.0 by the clamped fraction, preserving hue/saturation/alpha). No matching \
         signature found in `color_convert.rs`/`color.rs` (checked comment-stripped). \
         Land card B2."
    );
}

// SPEC-RED (b): `pub fn darken(self, _: f32) -> Color` (or `-> Self`) exists in
// an `impl Color` block.
#[test]
fn color_darken_fn_with_f32_returning_color_is_declared_per_phase66_b2() {
    let src = color_surface_code();
    let has_darken = src.contains("pub fn darken(self, f: f32) -> Color")
        || src.contains("pub fn darken(self, f: f32) -> Self");
    assert!(
        has_darken,
        "phase6.6 stream B (card B2) requires `pub fn darken(self, f: f32) -> Color` \
         (or `-> Self`) as an inherent method on `Color` (lower HSL lightness toward \
         0.0 by the clamped fraction, preserving hue/saturation/alpha). No matching \
         signature found in `color_convert.rs`/`color.rs` (checked comment-stripped). \
         Land card B2."
    );
}

// SPEC-RED (c): a DISTINCT HSL path exists — a whole-word `hsl`/`from_hsl`/
// `lightness` helper that is NOT the existing `from_hsv`.
//
// This is the keystone band-aid-immunity assertion: it forecloses a maker
// satisfying "perceptual-ish via HSL" by reusing the HSV machinery. HSL
// lightness `L = (max + min) / 2` is a genuinely different quantity from HSV
// value `V = max`, so the plan mandates a small private rgb<->hsl path. The
// whole-word check means the existing `hsv`/`from_hsv` substrings cannot
// false-green it.
#[test]
fn color_has_distinct_hsl_path_not_hsv_alias_per_phase66_b2() {
    let src = color_surface_code();
    // Sanity: the existing HSV surface IS present today (so this guard would be
    // meaningless if it merely tripped on `from_hsv`). We assert a DISTINCT HSL
    // symbol below — `from_hsv` must NOT satisfy it.
    let has_hsv_today = src.contains("from_hsv");
    assert!(
        has_hsv_today,
        "Sanity precondition failed: the existing HSV surface (`from_hsv`) is missing \
         from `color_convert.rs`/`color.rs`. This guard pins a DISTINCT HSL helper \
         relative to that existing HSV path; if HSV itself is gone the crate has \
         regressed — investigate before treating this as a phase6.6 gap."
    );

    let has_from_hsl = contains_word(&src, "from_hsl");
    let has_to_hsl = contains_word(&src, "to_hsl");
    let has_hsl_word = contains_word(&src, "hsl");
    let has_lightness = contains_word(&src, "lightness");
    let has_distinct_hsl_path = has_from_hsl || has_to_hsl || has_hsl_word || has_lightness;
    assert!(
        has_distinct_hsl_path,
        "phase6.6 stream B (card B2) requires a DISTINCT HSL path (a whole-word \
         `hsl`/`from_hsl`/`to_hsl`/`lightness` helper) so `lighten`/`darken` operate \
         on HSL lightness `L = (max + min) / 2` — NOT the existing HSV `from_hsv` \
         (value `V = max`). Found: from_hsl={has_from_hsl}, to_hsl={has_to_hsl}, \
         hsl-word={has_hsl_word}, lightness={has_lightness} (all checked comment- \
         stripped + whole-word so `from_hsv` cannot false-green this). A maker may \
         NOT alias `from_hsv` to satisfy this. Land card B2."
    );
}
