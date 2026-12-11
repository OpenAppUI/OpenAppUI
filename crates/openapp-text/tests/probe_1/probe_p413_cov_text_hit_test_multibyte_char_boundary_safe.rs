//! **Phase 4.13 coverage probe — TEXT / measure: `hit_test` snaps to a
//! UTF-8 char boundary on a multi-byte string (Unicode correctness).**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! For the single-line paragraph `"café"` — 5 UTF-8 bytes, where the final
//! grapheme `'é'` (U+00E9) occupies **two** bytes (indices 3 and 4) — every
//! offset that `hit_test` returns for an x sweeping across the line must be a
//! valid `char` boundary of the string. In particular, clicking *inside* the
//! bytes of `'é'` must resolve to a boundary (3 or 5), and **never** the
//! interior code unit `4`. This proves
//! `get_glyph_position_at_coordinate` (the Skia shaper position) is reported
//! in code-unit-**safe** byte offsets, so a caller can slice/index the
//! string at the returned offset without panicking on a non-boundary index.
//!
//! ## Seam under test
//! `LaidOutParagraph::hit_test` (`paragraph.rs:268`) ->
//! `paragraph.get_glyph_position_at_coordinate((x, y)).position`
//! (`paragraph.rs:301`).
//!
//! ## Why it is not a duplicate
//! Every existing `hit_test` test in the suite uses a **pure-ASCII** run
//! (`"abcdef"`, `"hello world"`, `"alpha beta ..."`), where 1 byte == 1
//! grapheme and char-boundary safety is trivially satisfied — none can
//! surface a non-boundary offset because none has a multi-byte grapheme.
//! `probe_p413_cov_text_hit_test_inverts_caret_rect` round-trips ASCII
//! cells; `text_layout_engine.rs::hit_test_finds_byte_offset_on_each_line`
//! asserts only `o within line_range`. NO existing test feeds `hit_test` a
//! multi-byte character. This is the first multibyte hit-test coverage.
//!
//! ## Expected (correct behavior)
//! Every `Some(offset)` lands on `text.is_char_boundary(offset)`; the
//! mid-`é` interior byte `4` is never returned.
//!
//! GREEN if the shaper reports code-unit-safe boundaries. If a sweep returns
//! the interior byte `4` (or any non-boundary offset), a NEW Unicode
//! hit-test defect is surfaced — the RED is a legitimate committed witness
//! (do not fix / weaken / ignore).

#[cfg(test)]
mod tests {

    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// 5 UTF-8 bytes: c(0) a(1) f(2) é(3,4). The only non-boundary index is
    /// `4` — the trailing continuation byte of `'é'` (U+00E9 == 0xC3 0xA9).
    const TEXT: &str = "café";

    fn style() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    #[test]
    fn hit_test_returns_char_boundaries_on_multibyte_string() {
        // Sanity-pin the fixture so a future edit to TEXT can't silently
        // erase the multi-byte property this probe exists to exercise.
        assert_eq!(TEXT.len(), 5, "café must be 5 UTF-8 bytes");
        assert!(
            !TEXT.is_char_boundary(4),
            "byte 4 must be the interior continuation byte of 'é' (the trap)"
        );
        assert!(TEXT.is_char_boundary(3), "byte 3 must start 'é'");

        let engine = TextLayoutEngine::new();
        let para = engine.layout(
            TEXT,
            &style(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        // CI / headless-without-fonts guard: a host with no font collection
        // produces zero-advance glyphs and an empty / zero-line paragraph.
        // With no real shaping there is no horizontal extent to sweep, so the
        // probe cannot make a meaningful claim — skip exactly as the sibling
        // engine tests do. This does NOT mask a real RED: a genuine
        // non-boundary return with real glyphs would still trip the assert.
        if para.line_count() == 0 {
            eprintln!("skip: host produced 0 lines (no font collection in CI)");
            return;
        }
        assert_eq!(
            para.line_count(),
            1,
            "{TEXT:?} at INFINITY must be a single line; got {}",
            para.line_count()
        );

        // The line's horizontal extent to sweep across.
        let line_width = engine.measure_intrinsic_max_width(TEXT, &style());
        if line_width <= 0.0 {
            eprintln!("skip: zero-width line (degenerate host shaping)");
            return;
        }

        // Mid-line y, derived from the line's vertical extent via byte-0's
        // caret rect.
        let r0 = para.caret_rect(openapp_text::BytePos(0));
        let mid_y = r0.origin.y + r0.size.height / 2.0;
        if r0.size.height <= 0.0 {
            eprintln!("skip: caret_rect(0) has zero height (degenerate host shaping)");
            return;
        }

        // Sweep x in fine steps slightly past the natural width so we cover
        // the trailing edge of the last glyph too. ~200 samples is dense
        // enough to land inside the (narrow) 'é' cell several times.
        const SAMPLES: usize = 200;
        let span = line_width + 4.0;

        let mut hits = 0usize;
        let mut saw_interior_e = false; // offset 3 (start of 'é') seen
        let mut min_off = usize::MAX;
        let mut max_off = 0usize;

        for i in 0..=SAMPLES {
            let x = span * (i as f32) / (SAMPLES as f32);
            let probe = openapp_geo::space::Point::new(x, mid_y);
            if let Some(off) = para.hit_test(probe) {
                hits += 1;
                min_off = min_off.min(off);
                max_off = max_off.max(off);

                // THE CORE CLAIM: every returned offset is a valid char
                // boundary — i.e. code-unit-safe. Byte 4 (mid-'é') would
                // fail `is_char_boundary` and is the specific trap.
                assert!(
                    TEXT.is_char_boundary(off),
                    "hit_test at x={x:.2} returned byte offset {off}, which is NOT a \
                     UTF-8 char boundary of {TEXT:?} (len {}). A click inside the bytes \
                     of a multi-byte grapheme must snap to a boundary, never a \
                     continuation byte — slicing the string at {off} would panic.",
                    TEXT.len()
                );

                // Belt-and-suspenders on the named trap: never the interior
                // byte of 'é'.
                assert_ne!(
                    off, 4,
                    "hit_test at x={x:.2} returned offset 4 — the interior \
                     continuation byte of 'é'; it must resolve to a boundary (3 or 5)"
                );

                if off == 3 {
                    saw_interior_e = true;
                }
            }
        }

        // Non-vacuity: the sweep must have actually produced hits across the
        // line (otherwise the boundary assertion never ran and proves
        // nothing). With a real shaped line we expect a healthy count.
        assert!(
            hits >= 5,
            "expected the x-sweep to land on the line many times (got {hits}); a \
             near-empty sweep would make the boundary assertion vacuous"
        );

        // Non-vacuity #2: the sweep must have reached into the multi-byte
        // tail of the line. The widest offset returned should be the 'é'
        // region (boundary 3 or end 5) — proving we actually probed the 'é'
        // cell, not just the leading ASCII. If shaping somehow never reaches
        // 'é', we'd still be GREEN above without having tested the trap.
        assert!(
            max_off >= 3,
            "the x-sweep never reached the 'é' grapheme (max offset {max_off} < 3); \
             the multi-byte trap was not exercised — fixture/shaping degenerate"
        );

        eprintln!(
            "OK: {hits} hits, offsets in [{min_off}, {max_off}], reached_e_start={saw_interior_e} \
             — all on char boundaries; interior byte 4 never returned"
        );
    }
}
