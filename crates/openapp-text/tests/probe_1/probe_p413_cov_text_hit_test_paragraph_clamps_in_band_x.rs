//! P4.13 COVERAGE PROBE [text/measure] — the FREE FUNCTION
//! `hit_test_paragraph` clamps an in-band-y / out-of-band-x point to the
//! covering line's START (x left of the line) or END (x right of the line).
//!
//! POSITIVE-PATH / CORRECTNESS focus: the always-clamping free function
//! `hit_test_paragraph` is documented to never return `None` — it clamps a
//! pointer dragged off the side of a paragraph to a meaningful caret offset
//! (CoWriter `hit_test_blocks` semantics). The interesting, load-bearing
//! arms are the HORIZONTAL clamps: a point that is vertically ON a line but
//! horizontally past its right edge clamps to that line's END; one to the
//! left of the line clamps to that line's START. For a single logical line
//! the line's start == doc start (0) and the line's end == doc end
//! (text.len()), giving exact, host-independent oracles.
//!
//! SEAM: `crates/openapp-text/src/hit_test.rs`
//!   - line-metric loop :57-69. After the y-out-of-band early returns
//!     (:46-51) fail, the loop finds the line whose `[baseline-ascent,
//!     baseline+descent]` band covers `y`, then:
//!       :63-64  `if local_point.x < line_left { return lm.start_index; }`
//!       :66-68  `// to the right of the line -> return lm.end_index;`
//!     These two horizontal-clamp arms are what this probe exercises.
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   Single-line "hello world" shaped at INFINITY (line_count == 1). Derive a
//!   mid-line `y` from `caret_rect(BytePos(0))` so the y is genuinely inside
//!   the only line's vertical band (NOT above/below — that distinguishes this
//!   from the existing y-out-of-band clamp test).
//!     CONTROL — the method-form `hit_test` at an INSIDE x + that same y
//!       returns `Some(_)`. This proves `mid_y` is in-band, so a clamp result
//!       below is reached via the horizontal arms (:64/:68), not via the
//!       y-only fallback at :89-93. Without this control the probe could pass
//!       vacuously on a degenerate host.
//!     CASE END  — `hit_test_paragraph(x = width + 50, mid_y) == text.len()`.
//!       Single line => end_index == doc end. Right-clamp arm (:68).
//!     CASE START — `hit_test_paragraph(x = -50, mid_y) == 0`.
//!       Single line => start_index == doc start. Left-clamp arm (:64).
//!
//! `intrinsic_size().width == max_intrinsic_width` is the single line's
//! natural width and equals `line.width` for a one-line paragraph laid out at
//! INFINITY, so `width + 50` is provably to the right of the line and `-50`
//! is provably left of `line_left` (== 0 for an LTR line).
//!
//! EXPECTED: GREEN if the horizontal clamp arms return the line's
//! end_index / start_index. If either returns something other than
//! text.len() / 0, that is a RED witness of an incorrect horizontal clamp
//! (kept honest — not fixed, not weakened, not ignored).
//!
//! DEDUP:
//!   - `text_layout_engine.rs::hit_test_paragraph_clamps_outside_bounds`
//!     tests THIS free function but ONLY with y-OUT-of-band points
//!     ((-100,-100) and (w+10000, h+10000)); both trip the y-early-returns at
//!     hit_test.rs:46/:49 and NEVER reach the :57-69 line-metric loop. No
//!     existing test feeds the free fn a y-in / x-out point.
//!   - `probe_p413_cov_text_hit_test_in_band_y_out_of_band_x_returns_none.rs`
//!     feeds an in-band-y / out-of-band-x point to the METHOD form
//!     `LaidOutParagraph::hit_test` (which returns `None`) — the opposite
//!     contract on a different seam (paragraph.rs), not the clamping free fn.
//!
//! CI-host guard: if "hello world" shapes to a zero-width line (no system
//! font) the CONTROL hit returns `None`; in that degenerate case the
//! horizontal arms are not meaningfully reachable, so we skip (mirrors the
//! `inside.is_none()` skip used elsewhere in this suite).

use openapp_paint::{Color, Paragraph};
use openapp_text::{hit_test_paragraph, BytePos, TextLayoutEngine, TextStyle};

#[test]
fn hit_test_paragraph_clamps_in_band_x_to_line_start_and_end() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));

    let text = "hello world";
    // Single logical line at INFINITY: no wrapping. line_count must be 1 so
    // the covering line's start/end coincide with the document's 0/len.
    let para = engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert_eq!(
        para.line_count(),
        1,
        "single-line '{}' at INFINITY must produce exactly 1 line; got {}",
        text,
        para.line_count()
    );

    // Derive a y genuinely INSIDE the only line. The caret rect at the first
    // byte spans the line's vertical extent; its vertical midpoint is
    // unambiguously in-band (NOT above/below the paragraph).
    let caret = para.caret_rect(BytePos(0));
    let mid_y = caret.origin.y + caret.size.height / 2.0;

    let line_width = para.intrinsic_size().width;

    // ---- CONTROL: same y, x INSIDE the line -> method-form must HIT. -------
    // Proves mid_y is in-band. Therefore the clamp results below are reached
    // through the :57-69 horizontal arms, not the y-only fallback at :89-93.
    let inside = para.hit_test(openapp_geo::space::Point::new(line_width / 2.0, mid_y));
    if inside.is_none() {
        // Degenerate CI host: no system font, glyphs shaped to zero width.
        // The horizontal-clamp arms are not meaningfully reachable; the API
        // contract was still invoked. Skip the in-band assertions.
        return;
    }

    // ---- CASE END: in-band y, x far PAST the right edge -> clamp to END. ---
    // hit_test.rs:68 `return lm.end_index;` ; single line => end == text.len().
    let clamp_right = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::new(line_width + 50.0, mid_y),
    );
    assert_eq!(
        clamp_right,
        text.len(),
        "hit_test_paragraph with in-band y={} and x={} (past line_right≈{}) \
         must clamp to the line END == doc end {}; got {}",
        mid_y,
        line_width + 50.0,
        line_width,
        text.len(),
        clamp_right
    );

    // ---- CASE START: in-band y, x far LEFT of the line -> clamp to START. --
    // hit_test.rs:64 `return lm.start_index;` ; single line => start == 0.
    let clamp_left = hit_test_paragraph(&para, openapp_geo::space::Point::new(-50.0, mid_y));
    assert_eq!(
        clamp_left, 0,
        "hit_test_paragraph with in-band y={} and x=-50.0 (left of \
         line_left=0.0) must clamp to the line START == doc start 0; got {}",
        mid_y, clamp_left
    );
}
