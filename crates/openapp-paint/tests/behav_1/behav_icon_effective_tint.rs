//! Behavioral witness for the [`openapp_paint::Icon`] colour ladder — the
//! render entry [`Icon::rasterized_image_or_tinted`] and its four rungs (the
//! consumer's OWN ink → a `Tinted` resource's tint → an `Original` renders
//! authored → a `Template` glyph follows the consumer's INHERITED ink). T1–T3 hand only an inherited ink (the control shape); T5–T7 pin the
//! own-ink rung (the standalone icon widget's `.color(..)`); T8 pins that a
//! stream of own inks cannot grow the raster cache without bound.
//!
//! # The observable (AP#15 — real pixels, not a mock-of-the-fix)
//!
//! Every assertion reads the REAL rasterized RGBA8 bytes through the REAL
//! effective-tint plumbing: [`Icon::rasterize_or_tinted_to_rgba_for_test`]
//! drives the SAME `effective_tint` resolution + `(size, scale, tint)` cache +
//! `usvg::Tree`→`skia_safe::Path` walker that
//! [`Icon::rasterized_image_or_tinted`] production callers hit, then reads the
//! cached image back canonical (`RGBA8888 / Unpremul`). No flag, no bypass, no
//! re-implementation of the resolution — the witness reads a center pixel of a
//! solid-fill glyph and checks the colour channel the fix determines.
//!
//! # RED→GREEN (AP#18)
//!
//! `rasterized_image_or_tinted` / `rasterize_or_tinted_to_rgba_for_test` /
//! the authored opt-out (`Icon::original` since icon-intent) were NEW
//! surface — before the Phase-1 fix this file does not
//! COMPILE (the acknowledged RED form for a new-method witness). After the fix
//! T1..T4 pass. The resolution itself is revert-replay checked: mutating any of
//! the three `effective_tint` arms flips exactly the arm's test to RED (the
//! author confirmed this out-of-band before commit).
//!
//! macOS + `skia` + `__test-support` gated (the readback the witness reads is a
//! `__test-support` affordance, and the raster surface is a Skia surface).

#![forbid(unsafe_code)]

use openapp_paint::{Color, Icon, IconInk};

/// A solid BLACK-filled rect covering most of a 100×100 viewBox. Authored black
/// (`#000000` → all channels 0) is the canonical "untinted monochrome glyph"
/// that renders invisibly/wrong on a dark control unless the control's
/// foreground drives it — exactly the bug the effective-tint model fixes. Its
/// authored colour is unambiguously distinct from a WHITE fallback mask.
const BLACK_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#000000"/>
</svg>"##;

/// A solid GREEN-filled rect (`#00C800` → green-dominant, red ~0) — a
/// KNOWN-coloured glyph. Loaded with `Icon::original` it stands in for
/// deliberately multicolour artwork that no host's ink may recolour.
const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

/// Sample the center pixel (deep inside the filled rect, away from AA edges) of
/// a `width`×`height` canonical RGBA8 buffer as `(r, g, b, a)`.
fn center_rgba(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8, u8) {
    let i = (((height / 2) * width + width / 2) as usize) * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

/// T1 — plain untinted glyph FOLLOWS the caller's `fallback`.
///
/// The black glyph, rasterized through the fallback-tint entry with a WHITE
/// fallback, must render its covered pixels in WHITE (the control's resolved
/// foreground), NOT the authored black. This is the whole point of the fix: a
/// dark-authored monochrome glyph takes the control's foreground so it is
/// visible on a dark theme.
#[test]
fn untinted_glyph_follows_fallback_foreground() {
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let icon = Icon::template(BLACK_RECT_SVG).expect("parse black-rect SVG");
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, IconInk::inherited(white))
        .expect("rasterize untinted-with-fallback");

    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(a > 0, "center must be opaque (a={a})");
    assert!(
        r > 200 && g > 200 && b > 200,
        "untinted glyph must render as a mask in the WHITE fallback (follow the \
         control's foreground), NOT the authored black — center rgba=({r},{g},{b},{a})"
    );
}

/// T2 — an explicit `.tint(c)` WINS over the caller's `fallback`.
///
/// A pre-tinted glyph carries a deliberate colour intent; the control's
/// foreground must not override it. Tinted RED with a WHITE fallback → center
/// renders RED, not white.
#[test]
fn explicit_tint_wins_over_fallback() {
    let red = Color::rgb(0xFF, 0x00, 0x00);
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let icon = Icon::template(BLACK_RECT_SVG)
        .expect("parse black-rect SVG")
        .tint(red);
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, IconInk::inherited(white))
        .expect("rasterize tinted-with-fallback");

    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(a > 0, "center must be opaque (a={a})");
    assert!(
        r > 200 && g < 60 && b < 60,
        "an explicit .tint(RED) must win over the WHITE fallback — center \
         rgba=({r},{g},{b},{a}); expected red-dominant"
    );
}

/// T3 — an `Original` icon renders AUTHORED colours, ignoring the inherited ink.
///
/// Artwork on a follow-foreground control. The GREEN glyph built with
/// `Icon::original`, rasterized with a WHITE inherited ink, must render its
/// authored GREEN — the inherited ink is ignored.
#[test]
fn original_ignores_fallback() {
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let icon = Icon::original(GREEN_RECT_SVG).expect("parse green-rect SVG");
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, IconInk::inherited(white))
        .expect("rasterize original-with-fallback");

    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(a > 0, "center must be opaque (a={a})");
    assert!(
        g > 120 && r < 80,
        "an Original icon must render the AUTHORED green (fallback ignored) — center \
         rgba=({r},{g},{b},{a}); expected green-dominant, NOT the white fallback"
    );
}

/// T4 — regression: the AS-AUTHORED entry is UNCHANGED by the effective-tint
/// refactor.
///
/// `rasterize_to_rgba_for_test` mirrors [`Icon::rasterized_image`] (both resolve
/// the effective tint to exactly `self.tint`). The same untinted black glyph,
/// rasterized through it, must still render its authored BLACK — proving the
/// existing consumption path (the standalone Icon widget, find_bar's pre-tint,
/// every behav_p6* witness) is byte-identical and no caller foreground leaks in.
#[test]
fn authored_path_unchanged_renders_black() {
    let icon = Icon::template(BLACK_RECT_SVG).expect("parse black-rect SVG");
    let (w, h, rgba) = icon
        .rasterize_to_rgba_for_test(50.0, 50.0, 1.0)
        .expect("rasterize as-authored");

    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(
        a > 0 && r < 60 && g < 60 && b < 60,
        "the as-authored path must still render authored BLACK (no fallback \
         leaks into rasterized_image) — center rgba=({r},{g},{b},{a})"
    );
}

/// T5 — the consumer's OWN ink beats an explicit resource `.tint`.
#[test]
fn own_ink_beats_the_resource_tint() {
    let red = Color::rgb(0xFF, 0x00, 0x00);
    let blue = Color::rgb(0x00, 0x00, 0xFF);
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let icon = Icon::template(BLACK_RECT_SVG)
        .expect("parse black-rect SVG")
        .tint(red);
    let ink = IconInk::inherited(white).with_own(Some(blue));
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, ink)
        .expect("rasterize own-ink over tint");
    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(
        a > 0 && b > 200 && r < 60 && g < 60,
        "the consumer's own ink (BLUE) must beat the resource .tint(RED) — center \
         rgba=({r},{g},{b},{a})"
    );
}

/// T6 — the consumer's OWN ink masks even an `Original` resource.
#[test]
fn own_ink_masks_an_original_resource() {
    let blue = Color::rgb(0x00, 0x00, 0xFF);
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let icon = Icon::original(GREEN_RECT_SVG).expect("parse green-rect SVG");
    let ink = IconInk::inherited(white).with_own(Some(blue));
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, ink)
        .expect("rasterize own-ink over original");
    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(
        a > 0 && b > 200 && g < 60 && r < 60,
        "the consumer's own ink (BLUE) must mask an Original glyph — center \
         rgba=({r},{g},{b},{a}); authored green would mean the explicit ink was ignored"
    );
}

/// T7 — an INHERITED ink never flattens an `Original` (rung 3 beats rung
/// 4 even when the inherited ink differs from anything authored).
#[test]
fn inherited_ink_never_flattens_an_original() {
    let blue = Color::rgb(0x00, 0x00, 0xFF);
    let icon = Icon::original(GREEN_RECT_SVG).expect("parse green-rect SVG");
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, IconInk::inherited(blue))
        .expect("rasterize original with inherited ink");
    let (r, g, b, a) = center_rgba(w, h, &rgba);
    assert!(
        a > 0 && g > 120 && b < 80 && r < 80,
        "an inherited ink must not flatten an Original glyph — center \
         rgba=({r},{g},{b},{a}); expected the authored green"
    );
}

/// T8 — a reactive own ink (a `Signal<Color>` flipping through many values)
/// mints one raster per distinct colour, and the per-icon LRU caps them.
#[test]
fn own_ink_stream_keeps_the_raster_cache_bounded() {
    /// Far above the production capacity (32): an unbounded cache would hold
    /// one entry per colour.
    const DISTINCT_INKS: u8 = 128;
    /// Head-room above the capacity, far below `DISTINCT_INKS`.
    const BOUND_CEILING: usize = 64;
    let icon = Icon::template(BLACK_RECT_SVG).expect("parse black-rect SVG");
    for i in 0..DISTINCT_INKS {
        let ink = IconInk::inherited(Color::rgb(0xFF, 0xFF, 0xFF)).with_own(Some(Color::rgb(
            i,
            0xFF - i,
            0x40,
        )));
        assert!(
            icon.rasterize_or_tinted_to_rgba_for_test(24.0, 24.0, 1.0, ink)
                .is_some(),
            "rasterize must succeed (else the cache never fills and the bound is vacuous)"
        );
    }
    let len = icon.raster_cache_len_for_test();
    // ≥ 2: each own ink is its own cache key (an ink left out of the key would
    // collapse every raster onto one entry and serve stale colours).
    // ≤ ceiling: the LRU caps the stream.
    assert!(
        (2..=BOUND_CEILING).contains(&len),
        "{DISTINCT_INKS} distinct own inks left {len} rasters cached — expected \
         2..={BOUND_CEILING}: one key per ink, capped by the per-icon LRU"
    );
}
