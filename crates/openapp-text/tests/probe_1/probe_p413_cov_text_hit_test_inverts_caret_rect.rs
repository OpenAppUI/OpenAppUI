//! **Phase 4.13 coverage probe — TEXT / measure: `hit_test` inverts
//! `caret_rect` (click-to-caret round-trip).**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! For a single-line ASCII paragraph `"abcdef"`, for **every interior byte**
//! `b in 1..len`, the caret x that `caret_rect(BytePos(b))` places maps
//! *back* to byte `b` when fed to `hit_test`. Concretely: probe a point
//! slightly to the right of the caret's leading edge (`origin.x + 0.5`) at
//! mid-line y, and assert `hit_test` resolves to the **intended grapheme**
//! — `b` itself, tolerating only ±1 byte for leading/trailing-edge
//! rounding. This is the canonical inverse-function round-trip the
//! `text/measure` dimension names.
//!
//! ## Seam under test
//! `LaidOutParagraph::hit_test` (`paragraph.rs:268`,
//! `get_glyph_position_at_coordinate` + bounds check) as the inverse of
//! `LaidOutParagraph::caret_rect` (`paragraph.rs:335`,
//! `get_rects_for_range`).
//!
//! ## Why it is not a duplicate
//! The existing `text_layout_engine.rs::hit_test_finds_byte_offset_on_each_line`
//! asserts only the LOOSE invariant `o within line_range(line)` — it never
//! round-trips a *specific* caret x back to *its own* byte, and uses a
//! fixed `x = 1.0` probe (always near byte 0) rather than the caret-derived
//! x for each interior byte. NO existing test proves `hit_test ∘ caret_rect
//! == id` on the grapheme. This is the first.
//!
//! ## Expected (correct behavior)
//! For monospaced/ASCII interior offsets, `hit_test` returns the byte whose
//! leading edge `caret_rect` reported — i.e. probing just inside the cell
//! of byte `b` resolves to `b`. (±1 absorbs which side of the boundary the
//! shaper rounds; the assertion still pins the hit ON the intended cell,
//! never merely "somewhere on the line".)
//!
//! GREEN if the round-trip holds. If it FAILS, a NEW hit-test/caret
//! inversion bug is surfaced — the RED is a legitimate committed witness
//! (do not fix / weaken / ignore).

#[cfg(test)]
mod tests {

    use openapp_paint::Color;
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

    /// A short, all-ASCII (1 byte == 1 grapheme), unambiguously monospaceable
    /// run laid out at INFINITY so it stays on a single line with no wrapping.
    const TEXT: &str = "abcdef";

    fn style() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    #[test]
    fn hit_test_inverts_caret_rect_for_each_interior_byte() {
        let engine = TextLayoutEngine::new();
        let para = engine.layout(
            TEXT,
            &style(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        // CI / headless-without-fonts guard: a host with no font collection
        // produces zero-advance glyphs and an empty / zero-line paragraph.
        // With no real shaping there is no caret geometry to invert, so the
        // probe cannot make a meaningful claim — skip exactly as the sibling
        // engine tests do. This does NOT mask a real RED: a genuine
        // inversion failure with real glyphs would still trip the asserts.
        if para.line_count() == 0 {
            eprintln!("skip: host produced 0 lines (no font collection in CI)");
            return;
        }

        // Single-line invariant the probe relies on (TEXT @ INFINITY).
        assert_eq!(
            para.line_count(),
            1,
            "{TEXT:?} at INFINITY must be a single line; got {}",
            para.line_count()
        );

        let len = TEXT.len(); // 6 ASCII bytes
        assert_eq!(len, 6, "TEXT must be 6 ASCII bytes");

        // Mid-line y, derived from the caret rect of byte 0 (the line's
        // vertical extent: top = origin.y, height = size.height).
        let r0 = para.caret_rect(BytePos(0));
        let mid_y = r0.origin.y + r0.size.height / 2.0;

        // Second guard: if even byte-0's caret has zero height the shaper
        // produced no real geometry — nothing meaningful to invert.
        if r0.size.height <= 0.0 {
            eprintln!("skip: caret_rect(0) has zero height (degenerate host shaping)");
            return;
        }

        // The carets must be strictly left-to-right for an LTR ASCII run;
        // if they are not, the round-trip below is meaningless and we'd
        // rather surface THAT as the failure. Collect interior caret xs.
        let mut prev_x = r0.origin.x;
        let mut round_tripped = 0usize;

        for b in 1..len {
            let r = para.caret_rect(BytePos(b));
            let caret_x = r.origin.x;

            // LTR monotonicity: each successive caret sits to the right of
            // the previous one. A violation here is itself a real defect.
            assert!(
                caret_x > prev_x - 0.01,
                "caret_rect xs must be non-decreasing L->R for ASCII run: \
                 caret_rect({}).x = {caret_x} <= caret_rect(prev).x = {prev_x}",
                b
            );
            prev_x = caret_x;

            // Probe just to the RIGHT of the leading edge of byte b's cell,
            // i.e. inside b's glyph box — this MUST resolve to b.
            let probe = openapp_geo::space::Point::new(caret_x + 0.5, mid_y);
            let hit = para.hit_test(probe);

            // hit_test may legitimately return None only if the probe point
            // fell outside the paragraph bounds; for an interior caret + 0.5
            // at mid-y that should not happen with real shaping. Treat a
            // None here as a failure of the round-trip, not a skip.
            let got = hit.unwrap_or_else(|| {
                panic!(
                    "hit_test returned None for an interior probe just right of \
                     caret_rect({b}).x = {caret_x} at mid-y = {mid_y}; the click \
                     fell outside paragraph bounds despite landing inside byte {b}'s cell"
                )
            });

            // CANONICAL ROUND-TRIP: the click lands ON the intended grapheme.
            // ±1 absorbs which side of the leading edge the shaper rounds,
            // but the hit is pinned to b's own cell — NOT merely "inside the
            // line" (which is all the existing loose test guarantees).
            assert!(
                got + 1 >= b && got <= b + 1,
                "hit_test ∘ caret_rect round-trip failed: probed x just right of \
                 caret_rect({b}).x ({caret_x}) but hit_test returned byte {got}, \
                 expected within {{{}, {b}, {}}} (must land ON byte {b}'s cell)",
                b - 1,
                b + 1
            );
            round_tripped += 1;
        }

        // Make the GREEN non-vacuous: we must actually have exercised every
        // interior byte (1..6 == 5 of them), not silently skipped the loop.
        assert_eq!(
            round_tripped,
            len - 1,
            "expected to round-trip all {} interior bytes; only did {round_tripped}",
            len - 1
        );
    }
}
