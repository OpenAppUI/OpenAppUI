//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.6 Stream A
//! (Layout sizing — `Sizable` trait), card **A1** (`Dimension` From-impls +
//! re-exports). This witness pins the two ergonomic `From` conversions that let
//! a consumer write `.width(300.0)` / `.width(300)` (bare number = logical
//! pixels) instead of the verbose `Dimension::Px(300.0)`.
//!
//! **EXPECTED TO FAIL until phase6.6 A1 lands `impl From<f32> for Dimension`
//! and `impl From<i32> for Dimension` (each mapping to `Dimension::Px`) in
//! `crates/openapp-style/src/dimension.rs`.**
//!
//! # Gap (file:line — re-derived on the current tree @ c6f915ba)
//!
//! `crates/openapp-style/src/dimension.rs:11` declares
//! `pub enum Dimension { Px(f32), Percent(f32), Auto }` with ONLY a
//! `#[derive(... )]` + an `impl Default` (`Auto`). There is NO
//! `impl From<…> for Dimension` anywhere in the file
//! (`grep -n "impl From" crates/openapp-style/src/dimension.rs` returns
//! nothing — confirmed). The `Sizable` builders the phase introduces each take
//! `impl Into<Dimension>` (INDEX §"Stream A", lines 62-63), so without these two
//! `From` impls the entire `.width(300.0)` / `.width(300)` ergonomic — the
//! motivating Tier-2 surface — does not type-check. This is the Tier-2 lift the
//! umbrella crate's `lib.rs:512/732` doc currently records as
//! "Dimension stays withheld — Tier-2 / out of scope".
//!
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard; the
//! enum's own doc-comment names `Px(v)` and would otherwise leak the token).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield public
//! API surface (direct sibling precedent:
//! `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`;
//! in-crate precedent: the `spec_red_p57_*` / `spec_red_p58_*` witnesses). It
//! uses only `std::fs`, so it compiles today with NO new API named and NO new
//! dependency. The target file already exists, but it is read via
//! `unwrap_or_default()` (mapped to `""` if ever absent) so each failure lands
//! at its genuine source-presence claim ("the spec'd `From` impl is absent"),
//! never a file-not-found panic. RED today because the symbols genuinely do not
//! exist; the comment-stripping rules out a doc-comment false-green; the
//! `Self::Px` / `Dimension::Px` body-token assertion rules out a stub impl that
//! mapped to the wrong variant (e.g. `Auto`) from false-greening.
//!
//! The BEHAVIORAL observable (a real call site
//! `let d: Dimension = 300.0_f32.into(); assert_eq!(d, Dimension::Px(300.0));`
//! and the same for `300_i32`) is authored by the EXECUTION maker when the
//! symbols exist — it cannot compile today (no `From` impl to resolve `.into()`
//! against), which is exactly why the SHAPE is guarded here via source-presence
//! instead. This witness freezes the surface so it can't drift.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **A1** greens this by adding to `crates/openapp-style/src/dimension.rs`:
//!   - `impl From<f32> for Dimension { fn from(v: f32) -> Self { Self::Px(v) } }`
//!   - `impl From<i32> for Dimension { fn from(v: i32) -> Self { Self::Px(v as f32) } }`
//! (the `i32` arm casts to `f32` then wraps in `Px`). Reverting either `impl`
//! re-REDs the corresponding assertion below; reverting the `Px` body (e.g. to
//! `Self::Auto`) re-REDs the variant-mapping assertions. The follow-on re-export
//! of `Dimension` through `openapp-widget` / the widgets prelude / the umbrella
//! (also part of A1) is NOT guarded here — it is a separate consumer-side
//! surface guarded by its own re-export witness.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card A1 lands the real `From` impls (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; Stream A — Layout sizing,
//! card A1). Sibling shape:
//! `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (a missing file IS an absence the gap asserts, so we map it to `""`
/// rather than `.expect()`-ing — keeps every failure at its source-presence
/// claim, never a file-not-found panic).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom). The `Dimension` enum doc-comment names
/// `Px(v)`, so this is load-bearing here.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-line `impl` blocks.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized `src/dimension.rs`.
fn dimension_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/dimension.rs")))
}

/// True if `src` contains a `Px`-wrapping body token (`Self::Px` or
/// `Dimension::Px`) — i.e. the impl actually maps to the `Px` variant and not,
/// say, `Auto`. Used together with the `impl From<…>` presence check so a stub
/// that mapped to the wrong variant can not false-green.
fn body_maps_to_px(src: &str) -> bool {
    src.contains("Self::Px") || src.contains("Dimension::Px")
}

// SPEC-RED (a): `impl From<f32> for Dimension` exists.
#[test]
fn dimension_has_from_f32_impl() {
    let src = dimension_src_code();
    assert!(
        src.contains("impl From<f32> for Dimension"),
        "phase6.6 Stream A card A1 requires `impl From<f32> for Dimension` in \
         `crates/openapp-style/src/dimension.rs` (so a bare `300.0_f32` coerces \
         to `Dimension` via the `Sizable` builders' `impl Into<Dimension>` \
         args). Absent today (checked comment-stripped — the enum doc-comment's \
         `Px(v)` token is stripped first). Land card A1."
    );
}

// SPEC-RED (b): `impl From<i32> for Dimension` exists.
#[test]
fn dimension_has_from_i32_impl() {
    let src = dimension_src_code();
    assert!(
        src.contains("impl From<i32> for Dimension"),
        "phase6.6 Stream A card A1 requires `impl From<i32> for Dimension` in \
         `crates/openapp-style/src/dimension.rs` (so a bare `300_i32` coerces to \
         `Dimension` — the common integer literal call site). Absent today \
         (checked comment-stripped). Land card A1."
    );
}

// SPEC-RED (c): BOTH `From` impls are present AND the file maps to the `Px`
// variant — pins the variant, so a stub that wrapped `Auto`/`Percent` can not
// false-green the shape.
#[test]
fn dimension_from_impls_map_to_px_variant() {
    let src = dimension_src_code();
    let has_f32 = src.contains("impl From<f32> for Dimension");
    let has_i32 = src.contains("impl From<i32> for Dimension");
    let maps_px = body_maps_to_px(&src);
    assert!(
        has_f32 && has_i32 && maps_px,
        "phase6.6 Stream A card A1 requires BOTH `impl From<f32> for Dimension` \
         and `impl From<i32> for Dimension`, each mapping to `Dimension::Px` \
         (`Self::Px(v)` / `Self::Px(v as f32)`). Today src/dimension.rs: \
         from_f32={has_f32}, from_i32={has_i32}, maps-to-Px={maps_px} (checked \
         comment-stripped; the `Px` body token rules out a stub that wrapped the \
         wrong variant). Land card A1."
    );
}
