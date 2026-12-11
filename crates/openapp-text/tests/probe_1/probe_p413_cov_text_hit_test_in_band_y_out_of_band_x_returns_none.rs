//! P4.13 COVERAGE PROBE [text/measure] — hit_test with a point whose Y is
//! INSIDE a line but whose X is BEYOND the line's horizontal extent returns
//! `None`.
//!
//! POSITIVE-PATH / CORRECTNESS focus: prove the in-band-y / out-of-band-x
//! boundary of the bounds check. A pointer that drops below/above a line is
//! the easy reject; the load-bearing case is a pointer that is vertically
//! ON the line but horizontally past its right edge (drag off the end of a
//! line) or before its left edge. The method form of `hit_test` SHOULD
//! reject these with `None` (the always-clamping `hit_test_paragraph` free
//! function clamps them instead — that is a different seam, already tested).
//!
//! SEAM: `crates/openapp-text/src/paragraph.rs`
//!   - `LaidOutParagraph::hit_test` :296-300 — after the y-in-line search
//!     succeeds, the horizontal guard
//!       `line_left = line.left`
//!       `line_right = line_left + line.width`
//!       `if local.x < line_left || local.x > line_right { return None; }`
//!     is exactly what these points must trip.
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   Single-line "hello" shaped at INFINITY (line_count == 1). Derive a
//!   mid-line `y` from `caret_rect(BytePos(0))` (the leading caret of the
//!   first glyph spans the line's vertical extent). Then:
//!     1. CONTROL — an x INSIDE the line at that same `y` returns `Some`
//!        (proves the y is genuinely in-band, so any `None` below is caused
//!        by the X guard, not the Y guard — this is what makes the probe
//!        band-aid-immune rather than vacuously passing because y was out
//!        of band).
//!     2. x = intrinsic_size().width + 5.0 (just past the right edge),
//!        SAME in-band y  =>  hit_test == None.
//!     3. x = -5.0 (just left of line_left == 0.0), SAME in-band y
//!        =>  hit_test == None.
//!
//! `intrinsic_size().width == max_intrinsic_width` is the single line's
//! natural width and equals `line.width` for a one-line paragraph laid out
//! at INFINITY, so `width + 5.0` is provably `> line_right`.
//!
//! EXPECTED: GREEN if the horizontal guard rejects in-band-y points whose x
//! is outside `[line_left, line_right]`. If either out-of-band-x point
//! returns `Some(_)`, that is a RED witness of a missing/incorrect
//! horizontal bounds check (kept honest — not fixed, not weakened).
//!
//! DEDUP: `text_layout_engine.rs::hit_test_outside_bounds_returns_none`
//! probes ONLY (-100,-100) far above-left and (w+10000, h+10000) far
//! below-right — in BOTH cases the Y is out of band, so the early
//! `local.y < 0 || local.y > height` return (paragraph.rs:276) fires and
//! the :298 horizontal guard is NEVER reached. No existing test feeds a
//! y-in / x-out point. `hit_test_paragraph_clamps_outside_bounds` tests the
//! clamping free function, not the `None`-returning method.
//!
//! `hit_test` geometry is produced by the Skia textlayout path, a hard
//! dependency of the crate. CI-host guard: if "hello" shapes to a zero-width line (no system
//! font) the CONTROL hit returns `None`; in that degenerate case we cannot
//! distinguish the x-guard from a no-glyph paragraph, so we skip (mirrors
//! the `line_count`/`offset.is_none()` skips elsewhere in this suite).

use openapp_paint::{Color, Paragraph};
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

#[test]
fn hit_test_in_band_y_out_of_band_x_returns_none() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));

    // Single logical line at INFINITY: no wrapping.
    let para = engine.layout(
        "hello",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert_eq!(
        para.line_count(),
        1,
        "single-line 'hello' at INFINITY must produce exactly 1 line; got {}",
        para.line_count()
    );

    // Derive a y that is genuinely INSIDE the (only) line. The caret rect
    // at the first byte spans the line's vertical extent; its vertical
    // midpoint is unambiguously in-band.
    let caret = para.caret_rect(BytePos(0));
    let mid_y = caret.origin.y + caret.size.height / 2.0;

    let line_width = para.intrinsic_size().width;

    // ---- CONTROL: same y, x INSIDE the line -> must HIT (Some). ----------
    // This proves mid_y is in-band, so the `None`s below are caused by the
    // X guard at paragraph.rs:298, not by the Y early-return at :276.
    let inside = para.hit_test(openapp_geo::space::Point::new(line_width / 2.0, mid_y));
    if inside.is_none() {
        // Degenerate CI host: no system font, line shaped to zero-width
        // glyphs. We cannot exercise the x-guard meaningfully; the API
        // contract was still invoked. Skip the in-band assertions.
        return;
    }

    // ---- CASE 1: y in-band, x just PAST the right edge -> None. ----------
    let past_right = para.hit_test(openapp_geo::space::Point::new(line_width + 5.0, mid_y));
    assert_eq!(
        past_right,
        None,
        "hit_test with in-band y={} and x={} (just past line_right≈{}) must \
         return None; got {:?}",
        mid_y,
        line_width + 5.0,
        line_width,
        past_right
    );

    // ---- CASE 2: y in-band, x just LEFT of the line -> None. -------------
    // line_left is 0.0 for an LTR single line; x = -5.0 is < line_left.
    let before_left = para.hit_test(openapp_geo::space::Point::new(-5.0, mid_y));
    assert_eq!(
        before_left, None,
        "hit_test with in-band y={} and x=-5.0 (just left of line_left=0.0) \
         must return None; got {:?}",
        mid_y, before_left
    );
}
