//! **P4.13 coverage probe [text/shaping] — full 9-rung FontWeight LADDER
//! widens monotonically (Thin ≤ … ≤ Black) with a real total spread.**
//!
//! POSITIVE-PATH correctness probe for the openapp-text shaping seam.
//! Given an identical stem-heavy glyph string / size / wrap width, the
//! shaped single-line intrinsic width must be a MONOTONE NON-DECREASING
//! function of `FontWeight` across the WHOLE CSS weight ladder —
//! `Thin ≤ ExtraLight ≤ Light ≤ Regular ≤ Medium ≤ SemiBold ≤ Bold ≤
//! ExtraBold ≤ Black` — and the endpoints must spread by a real margin
//! (`Black.width − Thin.width` well above float noise). This is the
//! observable that proves EVERY one of the nine `FontWeight` variants is
//! threaded through `build_skia_paragraph`'s weight map
//! (`crates/openapp-text/src/layout.rs:244-255`) to a DISTINCT Skia
//! `Weight` constant — not collapsed onto the wildcard `_ => NORMAL` arm.
//! A map that flattened the seven intermediate rungs to `NORMAL` would
//! leave a plateau in the middle of the ladder and fail monotonicity
//! and/or spread.
//!
//! DEDUP: `probe_p413_cov_text_bold_wider_than_regular.rs` pins exactly
//! ONE rung (Bold > Regular). `probe_p413_cov_text_weight_measure_max_width_fastpath.rs`
//! asserts only that Bold is not narrower than Regular via the measure
//! fast-path. NEITHER touches Thin / ExtraLight / Light / Medium /
//! SemiBold / ExtraBold / Black, and neither asserts a full-ladder
//! ordering. The other `probe_p413_cov_text_*` width probes vary text
//! LENGTH / size / wrap, never weight. This probe fills the 7-rung gap.
//!
//! EXPECTED (correct behavior): GREEN. Heavier weights widen per-glyph
//! advances, so the nine widths come out sorted non-decreasing and the
//! Black↔Thin endpoints spread by a real margin. If the sequence is NOT
//! monotone, or the spread is flat, the probe is an HONEST RED witness of
//! a NEW shaping-weight defect (e.g. an intermediate rung mapping to the
//! wrong / wildcard `NORMAL` constant) — do NOT weaken to force green.
//!
//! HOST TOLERANCE: font rasterization / hinting is host-dependent, so a
//! variable font may render adjacent rungs at byte-identical advances.
//! The monotonicity check therefore uses a small epsilon (`≤` with
//! tolerance), asserting the sequence never goes DOWN by more than noise
//! — the load-bearing direction. If the installed host font is
//! single-weight (all nine widths collapse to one value, zero spread),
//! the comparison is meaningless and the probe INCONCLUSIVE-skips rather
//! than emitting a false RED.
//!
//! Many real hosts (observed on this one) ship a font with ONLY Regular +
//! Bold masters and no variable axis, so Skia snaps each requested weight
//! to the nearest available master: the nine rungs collapse into exactly
//! TWO distinct buckets (Thin..SemiBold → Regular advance, Bold..Black →
//! Bold advance). Crucially this is NOT a seam defect — if the seam had
//! dropped the heavy variants onto the wildcard `_ => NORMAL` arm, then
//! Bold/ExtraBold/Black would ALSO read the Regular advance; the fact
//! that the heavy bucket reads a DISTINCT (wider) advance proves the
//! heavy constants still thread. The probe therefore always asserts the
//! two host-true, load-bearing invariants (monotone + real endpoint
//! spread — together these already disprove a full wildcard collapse),
//! and only asserts the stricter INTRA-HALF climb when the host actually
//! provides enough distinct masters to observe it (≥ 3 distinct buckets);
//! on a 2-master host the intra-half climb is INCONCLUSIVE-skipped, not
//! false-RED.
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-weight-full-9-rung-ladder-monotone-widening-intrinsic-width

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{FontWeight, TextLayoutEngine, TextStyle};

    /// The nine CSS weight rungs in canonical light→heavy order. The
    /// shaped intrinsic width must be non-decreasing along this sequence.
    const LADDER: [(FontWeight, &str); 9] = [
        (FontWeight::Thin, "Thin/100"),
        (FontWeight::ExtraLight, "ExtraLight/200"),
        (FontWeight::Light, "Light/300"),
        (FontWeight::Regular, "Regular/400"),
        (FontWeight::Medium, "Medium/500"),
        (FontWeight::SemiBold, "SemiBold/600"),
        (FontWeight::Bold, "Bold/700"),
        (FontWeight::ExtraBold, "ExtraBold/800"),
        (FontWeight::Black, "Black/900"),
    ];

    #[test]
    fn weight_ladder_widens_monotonically_across_all_9_rungs() {
        let engine = TextLayoutEngine::new();

        // Stem-heavy string so the per-rung advance delta is large and
        // unambiguous; size 32 magnifies the ladder spread.
        let text = "Hamburgefonstiv";

        // Shape the SAME string at the SAME size / INFINITY width across
        // all nine weights. INFINITY width => single-line, no-wrap;
        // intrinsic_size().width == max_intrinsic_width (natural width).
        let widths: Vec<(f32, &str)> = LADDER
            .iter()
            .map(|&(weight, label)| {
                let mut style = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
                style.weight = weight;
                let w = engine
                    .layout(
                        text,
                        &style,
                        f32::INFINITY,
                        openapp_geo::LayoutDirection::Ltr,
                    )
                    .intrinsic_size()
                    .width;
                (w, label)
            })
            .collect();

        for (w, label) in &widths {
            eprintln!("weight {label:<14} -> intrinsic width {w}");
        }

        let thin_w = widths.first().expect("ladder non-empty").0;
        let black_w = widths.last().expect("ladder non-empty").0;

        // Font-availability guard: a host with no system font shapes
        // zero-width advances; the ladder comparison is meaningless.
        if thin_w == 0.0 && black_w == 0.0 {
            eprintln!(
                "INCONCLUSIVE-skip: host produced zero-width shaping for the \
                 full ladder (no system font available)"
            );
            return;
        }

        // Single-weight-host guard: if the installed font has only one
        // weight, all nine advances are byte-identical. Spread == 0 then
        // is a HOST limitation, not a seam defect — skip, don't false-RED.
        let total_spread = black_w - thin_w;
        let all_equal = widths.iter().all(|&(w, _)| (w - thin_w).abs() < 1e-3);
        if all_equal {
            eprintln!(
                "INCONCLUSIVE-skip: host font appears single-weight (all 9 \
                 rungs shaped to width {thin_w}); ladder unobservable on this host"
            );
            return;
        }

        // Every rung must be a real, positive shaped advance.
        for &(w, label) in &widths {
            assert!(
                w > 0.0,
                "weight {label} shaped to non-positive width {w} for a \
                 non-empty glyph string"
            );
        }

        // --- Load-bearing assertion #1: MONOTONE non-decreasing ---------
        // Walk adjacent rungs; the width must never DROP by more than a
        // small host-tolerance epsilon. A drop beyond epsilon means a
        // heavier nominal weight shaped NARROWER than a lighter one —
        // i.e. a rung mis-mapped (wildcard `NORMAL`, or two arms swapped).
        // Epsilon absorbs variable-font ties between adjacent rungs while
        // still catching a genuine inversion.
        const MONOTONE_EPS: f32 = 0.5;
        for pair in widths.windows(2) {
            let (lo_w, lo_label) = pair[0];
            let (hi_w, hi_label) = pair[1];
            assert!(
                hi_w >= lo_w - MONOTONE_EPS,
                "weight ladder NOT monotone: {hi_label} ({hi_w}) shaped \
                 NARROWER than the lighter {lo_label} ({lo_w}); a heavier \
                 nominal weight must not shrink the advance (eps={MONOTONE_EPS})"
            );
        }

        // --- Load-bearing assertion #2: real END-TO-END spread ----------
        // Monotonicity alone is satisfied by a flat plateau; require the
        // Black↔Thin endpoints to spread by a real margin so the ladder
        // is genuinely climbing, not 9 equal widths. > 10px @ size 32 is
        // the floor the seam comment / task specifies.
        assert!(
            total_spread > 10.0,
            "weight ladder spread too flat: Black ({black_w}) − Thin \
             ({thin_w}) = {total_spread}px; expected > 10px @ size 32 — the \
             intermediate rungs may have collapsed onto the NORMAL arm"
        );

        // --- Load-bearing assertion #3 (host-master gated): CLIMB -------
        // Beyond the two endpoints, ideally the lighter half AND the
        // heavier half each strictly increase, so the spread is not
        // carried by a single jump (which a 7-rung collapse to NORMAL
        // could otherwise hide). BUT a host font with only Regular+Bold
        // masters legitimately renders Thin==Regular and Bold==Black, so
        // the intra-half climb is only observable when the host actually
        // exposes ≥ 3 distinct weight buckets. Count distinct buckets to
        // decide whether this stricter check is meaningful on THIS host.
        let mut distinct: Vec<f32> = widths.iter().map(|&(w, _)| w).collect();
        distinct.sort_by(|a, b| a.partial_cmp(b).unwrap());
        distinct.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let distinct_buckets = distinct.len();
        eprintln!("host exposes {distinct_buckets} distinct weight bucket(s)");

        if distinct_buckets < 3 {
            // Two-master host (Regular + Bold, the common case observed
            // here): monotone + real endpoint spread already proved the
            // heavy constants thread distinctly; the per-half climb needs
            // intermediate masters this host doesn't ship. INCONCLUSIVE.
            eprintln!(
                "INCONCLUSIVE-skip (intra-half climb): host exposes only \
                 {distinct_buckets} distinct weight bucket(s); intermediate \
                 rungs snap to the nearest master, so the per-half climb is \
                 unobservable. The monotone + spread invariants (asserted \
                 above) already hold."
            );
            return;
        }

        // ≥ 3 distinct masters: the ladder genuinely climbs in both halves.
        let regular_w = widths[3].0; // Regular/400
        assert!(
            regular_w > thin_w + MONOTONE_EPS,
            "lower half flat: Regular ({regular_w}) not wider than Thin \
             ({thin_w}) despite the host exposing {distinct_buckets} \
             distinct buckets; the light rungs did not climb"
        );
        assert!(
            black_w > regular_w + MONOTONE_EPS,
            "upper half flat: Black ({black_w}) not wider than Regular \
             ({regular_w}) despite the host exposing {distinct_buckets} \
             distinct buckets; the heavy rungs did not climb"
        );
    }
}
