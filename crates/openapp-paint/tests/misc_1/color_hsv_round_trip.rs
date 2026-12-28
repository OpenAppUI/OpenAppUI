//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3 Pickers & Visual
//! Controls, entry **color-picker** (the pure-math HSV<->RGB conversion that the
//! `ColorPicker` widget consumes).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-06 (color-hsv-conversion) lands
//! `Color::from_hsv(h, s, v, a)` plus the hue/sat/val decomposition accessors in
//! `crates/openapp-paint/src/color_convert.rs` (or an extension of
//! `src/color.rs`), re-exported from `crates/openapp-paint/src/lib.rs`.**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! The public `Color` API (`crates/openapp-paint/src/color.rs:11-54`) today
//! exposes ONLY packed-sRGB construction/accessors: `rgb`, `rgba`,
//! `from_rgba_u32`, `with_alpha`, `r`, `g`, `b`, `a`. There is NO HSV color
//! model anywhere in `openapp-paint`:
//!   - `grep -rn "from_hsv" crates/openapp-paint/src` returns nothing;
//!   - `grep -rn "fn hue\|fn saturation\|fn value\|fn hsv" crates/openapp-paint/src`
//!     returns nothing (the only "saturation" hits are unrelated cache-comment
//!     prose at `src/cache.rs:357` and `src/skia/painter.rs:540`);
//!   - `src/lib.rs` (the crate-root `pub use` block, lines 25-68) re-exports
//!     `color::{Color, DIAGNOSTIC_RED}` at line 29 — no HSV symbol.
//! The `ColorPicker` widget (entry color-picker) decomposes `color.get()` into
//! HSV every paint to position its SV/hue/alpha thumbs and recomposes a `Color`
//! on drag, so this conversion is the load-bearing primitive beneath it.
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield API
//! surface that has no symbol to link against yet (direct in-crate precedent:
//! `tests/spec_red_p61_icon_resource_surface.rs`, `tests/spec_red_arch-s7-paint-core.rs`).
//! `Color::from_hsv` does not exist, so a behavioral test that *calls* it cannot
//! compile today; a compile error is a setup/proxy failure, NOT the genuine
//! downstream assertion. This witness instead reads the crate source and asserts
//! the spec'd symbols are PRESENT, so every failure lands at its real claim
//! ("the spec'd conversion API is absent") rather than a link error. It uses only
//! `std::fs`, compiles today with no new symbol named and no new dependency, and
//! a missing target file is read as `""` (not `.expect()`-ed) so the failure is
//! always the source-presence claim, never a file-not-found panic.
//!
//! The BEHAVIORAL math observables that make the conversion stub-immune — the
//! representative-set RGB->HSV->`Color::from_hsv` round-trip within tolerance,
//! and the pinned spot values (`from_hsv(0deg, 1, 1) -> pure red #FF0000`,
//! `from_hsv(120deg, 1, 1) -> pure green #00FF00`, `from_hsv(240deg, 1, 1) ->
//! pure blue #0000FF`, `sat = 0 -> the grey ramp v*255 on every channel`) — are
//! authored by the EXECUTION maker the moment the symbol exists, against the live
//! `Color::from_hsv`. They are mirrored as DOC-COMMENTED reference assertions in
//! the `behavioral_spec_pinned_when_from_hsv_exists` block below so the maker
//! lifts them verbatim and AP#18 revert-replay (stub/revert `from_hsv` ->
//! these re-RED) is a one-line uncomment. This witness guards the SHAPE so the
//! frozen surface can't drift before the maker arrives.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p63-06 (color-hsv-conversion)** greens this by landing the pure HSV<->RGB conversion in
//! `crates/openapp-paint/src/color_convert.rs` (or extending `src/color.rs`):
//!   - `pub const fn from_hsv(h: f32, s: f32, v: f32, a: f32) -> Color` (or the
//!     equivalent `fn from_hsv(...) -> Self` on `impl Color`) — hue in degrees
//!     `[0, 360)`, sat/val/alpha in `[0, 1]`, mapped via the standard sextant
//!     algorithm to packed sRGB;
//!   - the decomposition accessors `pub fn hue(self) -> f32`,
//!     `pub fn saturation(self) -> f32`, `pub fn value(self) -> f32` (the inverse
//!     RGB->HSV the widget reads each paint);
//! plus `src/lib.rs` re-exporting them at the crate root alongside `Color` (so
//! `openapp_paint::Color::from_hsv` is the public path the `ColorPicker` widget
//! and the umbrella crate consume). Reverting that module / the accessors / the
//! re-export re-REDs every assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-06 (color-hsv-conversion) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry color-picker). In-crate source-presence precedent:
//! `tests/spec_red_p61_icon_resource_surface.rs`.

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

/// Comment-stripped + whitespace-normalized conversion source. The conversion may
/// land either as a new `src/color_convert.rs` module OR as an extension of the
/// existing `src/color.rs` (the card permits both); concatenate both so neither
/// landing site false-REDs the guard.
fn conversion_src_code() -> String {
    let convert = read_crate_src("src/color_convert.rs");
    let color = read_crate_src("src/color.rs");
    normalize_ws(&strip_comments(&format!("{convert}\n{color}")))
}

/// Comment-stripped + whitespace-normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// SPEC-RED (a): `Color::from_hsv` constructor exists in the conversion source.
#[test]
fn color_from_hsv_constructor_is_declared() {
    let src = conversion_src_code();
    assert!(
        src.contains("fn from_hsv"),
        "phase6.3 p63-06 (color-hsv-conversion) requires a `Color::from_hsv(h, s, v, a) -> Color` \
         constructor (hue degrees [0,360), sat/val/alpha [0,1] -> packed sRGB via the \
         standard sextant algorithm) in `crates/openapp-paint/src/color_convert.rs` \
         (or extending `src/color.rs`). No `fn from_hsv` found today (checked \
         comment-stripped, both candidate files). Land card p63-06 (color-hsv-conversion)."
    );
}

// SPEC-RED (b): the `hue` decomposition accessor exists.
#[test]
fn color_hue_accessor_is_declared() {
    let src = conversion_src_code();
    assert!(
        src.contains("fn hue"),
        "phase6.3 p63-06 (color-hsv-conversion) requires a `Color::hue(self) -> f32` decomposition \
         accessor (the inverse RGB->HSV the ColorPicker reads each paint to position \
         the hue thumb). No `fn hue` found today (checked comment-stripped). \
         Land card p63-06 (color-hsv-conversion)."
    );
}

// SPEC-RED (c): the `saturation` decomposition accessor exists.
#[test]
fn color_saturation_accessor_is_declared() {
    let src = conversion_src_code();
    assert!(
        src.contains("fn saturation"),
        "phase6.3 p63-06 (color-hsv-conversion) requires a `Color::saturation(self) -> f32` \
         decomposition accessor (positions the SV-field thumb horizontally). \
         No `fn saturation` found today (checked comment-stripped). \
         Land card p63-06 (color-hsv-conversion)."
    );
}

// SPEC-RED (d): the `value` decomposition accessor exists.
#[test]
fn color_value_accessor_is_declared() {
    let src = conversion_src_code();
    assert!(
        src.contains("fn value"),
        "phase6.3 p63-06 (color-hsv-conversion) requires a `Color::value(self) -> f32` decomposition \
         accessor (positions the SV-field thumb vertically). No `fn value` found \
         today (checked comment-stripped). Land card p63-06 (color-hsv-conversion)."
    );
}

// SPEC-RED (e): lib.rs re-exports the HSV conversion at the crate root.
// If the conversion lands as a new `color_convert` module it must be declared +
// re-exported; if it extends `color.rs`, `from_hsv`/accessors ride the existing
// `pub use color::{Color, ...}` (an inherent method on the already-exported type),
// so this guard accepts EITHER a `color_convert` re-export OR `from_hsv` being an
// inherent method on `color.rs`'s `Color` (proven by its presence in color.rs
// source, which the conversion guard above already pins).
#[test]
fn lib_publishes_hsv_conversion_at_crate_root() {
    let lib = lib_src_code();
    let color_rs = normalize_ws(&strip_comments(&read_crate_src("src/color.rs")));
    let via_new_module =
        lib.contains("mod color_convert") && lib.contains("pub use color_convert::");
    // Inherent method on the already-exported `Color` (extends color.rs):
    let via_color_inherent = color_rs.contains("fn from_hsv");
    assert!(
        via_new_module || via_color_inherent,
        "phase6.3 p63-06 (color-hsv-conversion) requires the HSV conversion to be reachable at the \
         `openapp_paint` crate root — either a new `pub mod color_convert;` + \
         `pub use color_convert::...;` in `src/lib.rs`, OR `from_hsv`/accessors as \
         inherent methods on the already-re-exported `Color` in `src/color.rs`. \
         Today: via-new-module={via_new_module}, via-color-inherent={via_color_inherent} \
         (checked comment-stripped). Land card p63-06 (color-hsv-conversion)."
    );
}

/// BEHAVIORAL SPEC (lifted verbatim by the execution maker once `Color::from_hsv`
/// exists). These are the band-aid-immune, stub-RE-RED observables: pure-math
/// round-trip + pinned spot values asserting the REAL conversion output. They are
/// commented out ONLY because `Color::from_hsv` cannot be named/linked today;
/// uncommenting them on `main` would be a compile error, which is why the surface
/// is guarded above by source-presence instead. The maker uncomments this block
/// in the same change that lands the symbol; AP#18 = stubbing/reverting `from_hsv`
/// re-REDs these.
///
/// ```ignore
/// use openapp_paint::Color;
///
/// /// Channels match within a small absolute tolerance (u8 quantization +
/// /// f32 sextant rounding).
/// fn close(a: u8, b: u8) -> bool {
///     (a as i16 - b as i16).abs() <= 2
/// }
///
/// #[test]
/// fn from_hsv_pins_pure_primaries() {
///     // hue 0deg, full sat/val -> pure red.
///     let red = Color::from_hsv(0.0, 1.0, 1.0, 1.0);
///     assert!(close(red.r(), 0xFF) && close(red.g(), 0x00) && close(red.b(), 0x00));
///     // hue 120deg -> pure green.
///     let green = Color::from_hsv(120.0, 1.0, 1.0, 1.0);
///     assert!(close(green.r(), 0x00) && close(green.g(), 0xFF) && close(green.b(), 0x00));
///     // hue 240deg -> pure blue.
///     let blue = Color::from_hsv(240.0, 1.0, 1.0, 1.0);
///     assert!(close(blue.r(), 0x00) && close(blue.g(), 0x00) && close(blue.b(), 0xFF));
/// }
///
/// #[test]
/// fn from_hsv_sat_zero_is_grey_ramp() {
///     for v in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
///         let grey = Color::from_hsv(210.0, 0.0, v, 1.0); // hue irrelevant at sat=0
///         let expect = (v * 255.0).round() as u8;
///         assert!(close(grey.r(), expect) && close(grey.g(), expect) && close(grey.b(), expect));
///     }
/// }
///
/// #[test]
/// fn rgb_to_hsv_to_color_round_trips() {
///     // Representative set spanning hue sextants, low/high sat, low/high val.
///     for &(r, g, b) in &[
///         (0xFFu8, 0x00u8, 0x00u8), (0x00, 0xFF, 0x00), (0x00, 0x00, 0xFF),
///         (0xFF, 0xFF, 0x00), (0x00, 0xFF, 0xFF), (0xFF, 0x00, 0xFF),
///         (0x80, 0x40, 0x20), (0x33, 0x66, 0x99), (0xC0, 0xC0, 0xC0),
///         (0x12, 0x34, 0x56), (0xAB, 0xCD, 0xEF),
///     ] {
///         let src = Color::rgb(r, g, b);
///         let back = Color::from_hsv(src.hue(), src.saturation(), src.value(), 1.0);
///         assert!(
///             close(back.r(), r) && close(back.g(), g) && close(back.b(), b),
///             "round-trip {src:?} -> hsv -> {back:?}"
///         );
///     }
/// }
/// ```
#[allow(dead_code)]
fn behavioral_spec_pinned_when_from_hsv_exists() {}

// =============================================================================
// BEHAVIORAL OBSERVABLES — lifted verbatim from the doc-block above by the p63-06
// EXECUTION maker the moment `Color::from_hsv` linked. These are the band-aid-
// immune, stub-RE-RED gates: they assert the REAL conversion output (pinned
// primaries, the grey ramp, and a representative RGB->HSV->Color round-trip), so
// a constant-returning stub cannot satisfy them. AP#18: stubbing/reverting
// `from_hsv` re-REDs every assertion below.
// =============================================================================

use openapp_paint::Color;

/// Channels match within a small absolute tolerance (u8 quantization +
/// f32 sextant rounding).
fn close(a: u8, b: u8) -> bool {
    (a as i16 - b as i16).abs() <= 2
}

#[test]
fn from_hsv_pins_pure_primaries() {
    // hue 0deg, full sat/val -> pure red.
    let red = Color::from_hsv(0.0, 1.0, 1.0, 1.0);
    assert!(close(red.r(), 0xFF) && close(red.g(), 0x00) && close(red.b(), 0x00));
    // hue 120deg -> pure green.
    let green = Color::from_hsv(120.0, 1.0, 1.0, 1.0);
    assert!(close(green.r(), 0x00) && close(green.g(), 0xFF) && close(green.b(), 0x00));
    // hue 240deg -> pure blue.
    let blue = Color::from_hsv(240.0, 1.0, 1.0, 1.0);
    assert!(close(blue.r(), 0x00) && close(blue.g(), 0x00) && close(blue.b(), 0xFF));
}

#[test]
fn from_hsv_sat_zero_is_grey_ramp() {
    for v in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
        let grey = Color::from_hsv(210.0, 0.0, v, 1.0); // hue irrelevant at sat=0
        let expect = (v * 255.0).round() as u8;
        assert!(close(grey.r(), expect) && close(grey.g(), expect) && close(grey.b(), expect));
    }
}

#[test]
fn rgb_to_hsv_to_color_round_trips() {
    // Representative set spanning hue sextants, low/high sat, low/high val.
    for &(r, g, b) in &[
        (0xFFu8, 0x00u8, 0x00u8),
        (0x00, 0xFF, 0x00),
        (0x00, 0x00, 0xFF),
        (0xFF, 0xFF, 0x00),
        (0x00, 0xFF, 0xFF),
        (0xFF, 0x00, 0xFF),
        (0x80, 0x40, 0x20),
        (0x33, 0x66, 0x99),
        (0xC0, 0xC0, 0xC0),
        (0x12, 0x34, 0x56),
        (0xAB, 0xCD, 0xEF),
    ] {
        let src = Color::rgb(r, g, b);
        let back = Color::from_hsv(src.hue(), src.saturation(), src.value(), 1.0);
        assert!(
            close(back.r(), r) && close(back.g(), g) && close(back.b(), b),
            "round-trip {src:?} -> hsv -> {back:?}"
        );
    }
}
