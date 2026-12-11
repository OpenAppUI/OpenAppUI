//! **Phase 4.13 invariant T-INV-WIDTH-MONO** — intrinsic (max-content)
//! width is a MONOTONE NON-DECREASING function of `font_size` AND of
//! `FontWeight` along the 9-rung CSS weight ladder, over RANDOM content.
//!
//! SEAM (the openapp-text shaping ORACLE):
//!   `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!   (`crates/openapp-text/src/layout.rs:254`) — the single-line natural
//!   advance Taffy's `MeasureFunc` consumes as the paragraph's UPPER
//!   width bound. Equivalent to
//!   `engine.layout(text, &style, INFINITY).intrinsic_size().width`.
//!
//! PROPERTY (band-aid-immune, non-vacuous, over RANDOM inputs):
//!   (A) SIZE MONOTONE — for a fixed random word/string and a SORTED
//!       ascending size sweep, the max-content width is non-decreasing
//!       (within a host-tolerance epsilon) AND the (min_size, max_size)
//!       endpoints spread STRICTLY (a larger em box makes the same
//!       glyphs genuinely wider) whenever the content shaped to a
//!       positive width. A flat-everywhere width (collapsed shaping)
//!       would FAIL the strict endpoint spread — that is the
//!       anti-vacuity guard.
//!   (B) WEIGHT MONOTONE — for a fixed random string at a fixed size,
//!       walking the 9-rung ladder Thin..Black the width is non-decreasing
//!       WITHIN THE FACES' OWN KERNING / NARROWING TOLERANCE, `MONO_REL`
//!       (2 % of the lighter rung's width). Anti-vacuity: the pinned
//!       stem-heavy reference `WEIGHT_REFERENCE` at the drawn size spreads
//!       Black ≥ Thin × `REFERENCE_SPREAD` WHEN the host exposes >= 2
//!       distinct weight masters for it (else INCONCLUSIVE-skip — a
//!       single-master host renders every rung byte-identical, a host
//!       limitation, not a seam bug).
//!
//! Card w5-176 — measured on both faces (2026-10-03; both expose 2 weight
//! buckets on this ladder): a heavier rung CAN shape narrower, by face
//! design, and the drop scales with length × size — the bundled Noto 'G'
//! narrows (Thin 46.59 → Black 46.34 at 64 px; "GGGGGG" drops 1.53 px in one
//! step), the host face's "RY" kerning tightens (87.78 → 86.56 at 64 px;
//! "RY RY RY RY" drops 4.87 px). Over every 52×52 letter pair at 16 px the
//! worst relative drop is 0.56 % (bundled, "GG") and 1.41 % (host, "RY") —
//! the same ratio at every size, so the tolerance is RELATIVE.
//! Random content can also spread 0 or negative from Thin to Black (bundled
//! "DSG": 0.00; 24 of 52 host letters: 0.00), so the anti-vacuity spread is
//! asserted on the pinned reference, never on the random text.
//! "Hamburgefonstiv" spreads +6.44 % (bundled) / +8.78 % (host) at
//! every size; an unthreaded or inverted weight moves stem-heavy text 6–12 %.
//!
//! This is the engine ALGEBRA; pure shaping, host-tolerant. Expected
//! GREEN on both origin/main and phase4.13 (the size/weight threading
//! predates the P4.13 fixes). A genuine RED here would be an honest
//! witness of a NEW shaping-weight/size-threading regression — in that
//! case LAND IT un-#[ignore]'d, do NOT weaken the assertion.

use openapp_paint::Color;
use openapp_text::{FontWeight, TextLayoutEngine, TextStyle};
use proptest::prelude::*;

/// House layout proptest budget (seam_layout_parity / relayout proptest).
const CASES: u32 = 32;

/// Host-tolerance epsilon for the monotone (non-decreasing) direction of
/// the SIZE sweep (A). Variable / hinted fonts can render adjacent sizes at
/// byte-identical or sub-pixel-jittered advances; eps absorbs that while
/// still catching a genuine inversion (a larger nominal size shaping
/// NARROWER). The weight ladder (B) uses the relative `MONO_REL` instead.
const MONO_EPS: f32 = 0.5;

/// The faces' own kerning / narrowing tolerance along the weight ladder (B):
/// a heavier rung shapes at least the lighter rung's width × (1 − MONO_REL).
/// Measured worst (w5-176): 0.56 % bundled, 1.41 % host.
const MONO_REL: f32 = 0.02;

/// The weight arm's anti-vacuity reference: stem-heavy, every rung's master
/// widens it (measured +6.44 % bundled, +8.78 % host, Thin → Black).
const WEIGHT_REFERENCE: &str = "Hamburgefonstiv";

/// The reference's required Thin → Black spread when the host exposes ≥ 2
/// weight buckets for it.
const REFERENCE_SPREAD: f32 = 1.03;

/// The 9 CSS weight rungs in canonical light->heavy order.
const LADDER: [FontWeight; 9] = [
    FontWeight::Thin,
    FontWeight::ExtraLight,
    FontWeight::Light,
    FontWeight::Regular,
    FontWeight::Medium,
    FontWeight::SemiBold,
    FontWeight::Bold,
    FontWeight::ExtraBold,
    FontWeight::Black,
];

/// A curated ASCII+Latin word alphabet so the shaped string always has
/// >= 1 visible glyph (no all-whitespace / control degenerate). Random
/// content is drawn from these letters; length varies 1..=40.
fn random_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select(
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"
                .chars()
                .collect::<Vec<_>>(),
        ),
        1..=40usize,
    )
    .prop_map(|cs| cs.into_iter().collect())
}

/// A multi-word phrase (also a single visible-ink run, but with spaces)
/// drawn from the same alphabet — exercises max-content over content
/// that VARIES from a short single word to a long multi-word string.
fn random_phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec(random_word(), 1..=6usize).prop_map(|ws| ws.join(" "))
}

/// The max-content width of `text` at every rung of the ladder.
fn ladder_widths(engine: &TextLayoutEngine, text: &str, font_size: f32) -> Vec<f32> {
    LADDER
        .iter()
        .map(|&weight| {
            let mut style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
            style.weight = weight;
            engine.measure_intrinsic_max_width(text, &style)
        })
        .collect()
}

/// Every adjacent rung pair where the heavier rung shaped narrower than the
/// faces' tolerance allows (`MONO_REL`), as `(lighter, heavier)`.
fn ladder_drops(widths: &[f32]) -> Vec<(f32, f32)> {
    widths
        .windows(2)
        .filter(|pair| pair[1] < pair[0] * (1.0 - MONO_REL))
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

/// Which face a weight-arm draw measures with.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Face {
    /// The bundled test face — OUR fixture, measured with 2 weight masters
    /// (w5-176): a single bucket there is an unthreaded weight, never a host
    /// limitation, so its anti-vacuity is NOT gated.
    Bundled,
    /// The host's own fonts: a single-master host is a host limitation, so
    /// the anti-vacuity is host-gated (INCONCLUSIVE-skip).
    Host,
}

/// The weight arm (B) for one draw: the monotone claim on `text`, the
/// anti-vacuity spread on the pinned reference at the same size.
fn check_weight_ladder(text: &str, font_size: f32, face: Face) -> Result<(), TestCaseError> {
    let engine = TextLayoutEngine::new();
    let widths = ladder_widths(&engine, text, font_size);

    // Font-availability guard.
    if widths.iter().all(|w| *w == 0.0) {
        return Ok(());
    }

    // Load-bearing #1: monotone non-decreasing along the ladder, within the
    // faces' own kerning / narrowing tolerance.
    let drops = ladder_drops(&widths);
    prop_assert!(
        drops.is_empty(),
        "weight ladder NOT monotone: a heavier rung shaped NARROWER than the \
         faces' {}% tolerance {:?}; text={:?} size={} widths={:?}",
        MONO_REL * 100.0,
        drops,
        text,
        font_size,
        widths
    );

    // Load-bearing #2 (anti-vacuity, on the pinned reference): Black must
    // spread wider than Thin by a real margin (monotone alone is satisfied by
    // a flat plateau). On the bundled face this is unconditional — it has 2
    // weight masters, so one bucket means the weight never reached shaping.
    // On host fonts a single-master host renders every rung identical — a
    // host limitation (the seam still threads the constants), so we
    // INCONCLUSIVE-skip rather than emit a false RED.
    let reference = ladder_widths(&engine, WEIGHT_REFERENCE, font_size);
    let mut distinct: Vec<f32> = reference.clone();
    distinct.sort_by(|a, b| a.partial_cmp(b).unwrap());
    distinct.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let (thin, black) = (reference[0], reference[LADDER.len() - 1]);
    prop_assert!(
        face == Face::Host || distinct.len() >= 2,
        "the bundled face has 2 weight masters, yet every rung shaped the \
         reference {:?} at size {} to one width {:?} — the weight never reached \
         shaping",
        WEIGHT_REFERENCE,
        font_size,
        reference
    );
    if distinct.len() >= 2 {
        prop_assert!(
            black >= thin * REFERENCE_SPREAD,
            "host exposes {} distinct weight buckets yet Black ({}) did not \
             spread {}% above Thin ({}) on the reference {:?} at size {}",
            distinct.len(),
            black,
            (REFERENCE_SPREAD - 1.0) * 100.0,
            thin,
            WEIGHT_REFERENCE,
            font_size
        );
    }
    // distinct.len() == 1 => single-master host, INCONCLUSIVE-skip.
    Ok(())
}

/// The host-font hatch: this test process measures with the platform's own
/// fonts instead of the bundled test face (process-per-test under nextest).
#[allow(unsafe_code)]
fn on_the_host_fonts() {
    // SAFETY: nextest is process-per-test — no concurrent env readers, and the
    // variable cannot leak into a sibling test (main's documented escape hatch,
    // conf_bundled_test_font_metrics).
    unsafe { std::env::set_var("OPENAPP_TEST_FONT", "system") };
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// (A) max-content width non-decreasing in font_size, with a strict
    /// endpoint spread (non-vacuity).
    #[test]
    fn width_non_decreasing_in_font_size(
        text in random_phrase(),
        // A sorted ascending size sweep drawn from [6, 200]. Generate an
        // unsorted set then sort so the sequence is strictly increasing.
        raw_sizes in proptest::collection::vec(6.0_f32..200.0, 2..=6usize),
    ) {
        let engine = TextLayoutEngine::new();

        // De-dup + sort so adjacent sizes are strictly increasing.
        let mut sizes = raw_sizes;
        sizes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        sizes.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        prop_assume!(sizes.len() >= 2);

        let widths: Vec<f32> = sizes
            .iter()
            .map(|&fs| {
                let style = TextStyle::plain(fs, Color::rgb(0, 0, 0));
                engine.measure_intrinsic_max_width(&text, &style)
            })
            .collect();

        let first = *widths.first().unwrap();
        let last = *widths.last().unwrap();

        // Font-availability guard: a host with no system font shapes
        // every size to zero advance — the monotone claim is meaningless.
        if first == 0.0 && last == 0.0 {
            return Ok(());
        }

        // Load-bearing #1: non-decreasing across the ascending size sweep.
        for pair in widths.windows(2) {
            prop_assert!(
                pair[1] >= pair[0] - MONO_EPS,
                "max-content width DROPPED with larger font_size: {} -> {} \
                 (text={:?}, sizes={:?}, widths={:?})",
                pair[0], pair[1], text, sizes, widths
            );
        }

        // Load-bearing #2 (anti-vacuity): the smallest->largest size must
        // genuinely WIDEN. The rationale only holds for a REAL em-box
        // spread — "the same glyphs at a >2x larger em box cannot shape
        // to the same width unless shaping collapsed" — so the strict
        // assert is gated on the size ratio actually reaching 2x. A
        // near-equal endpoint pair (e.g. 143.73834 vs 143.7429, Δ≈0.005 —
        // survives the 1e-3 dedup yet quantizes to the SAME shaped
        // width) is a legitimate plateau, not a shaping collapse; the
        // ungated assert was a seed-dependent flake (pinned by the
        // .proptest-regressions seed alongside this file).
        let size_ratio = sizes.last().unwrap() / sizes.first().unwrap();
        if size_ratio >= 2.0 {
            prop_assert!(
                last > first + MONO_EPS,
                "max-content width did NOT widen across the size sweep \
                 (size {}->{}, ratio {:.2}): width stayed {} -> {} \
                 (text={:?})",
                sizes.first().unwrap(), sizes.last().unwrap(), size_ratio,
                first, last, text
            );
        }
    }

    /// (B) max-content width non-decreasing along the 9-rung weight
    /// ladder for fixed random content (within the faces' tolerance), with
    /// a host-gated anti-vacuity spread on the pinned reference — on the
    /// bundled test face.
    #[test]
    fn width_non_decreasing_along_weight_ladder(
        text in random_phrase(),
        font_size in 16.0_f32..64.0,
    ) {
        check_weight_ladder(&text, font_size, Face::Bundled)?;
    }

    /// (B) on the host's own fonts (w5-176: the rule holds on both faces).
    #[test]
    fn width_non_decreasing_along_weight_ladder_on_the_host_fonts(
        text in random_phrase(),
        font_size in 16.0_f32..64.0,
    ) {
        on_the_host_fonts();
        check_weight_ladder(&text, font_size, Face::Host)?;
    }
}

/// w5-176 tolerance witness (bundled face): the bundled 'G' narrows with
/// weight, so "GGGGGG" at 64 px drops beyond the old absolute 0.5 px in one
/// step — face design, inside the 2 % tolerance.
#[test]
fn the_bundled_faces_narrowing_g_is_inside_the_tolerance() {
    let widths = ladder_widths(&TextLayoutEngine::new(), "GGGGGG", 64.0);
    let worst = widths
        .windows(2)
        .map(|p| p[1] - p[0])
        .fold(f32::MAX, f32::min);
    assert!(
        worst < -MONO_EPS,
        "the witness narrows past the old 0.5 px (worst step {worst}); widths {widths:?}"
    );
    assert!(
        ladder_drops(&widths).is_empty(),
        "…and stays inside the faces' 2 % tolerance; widths {widths:?}"
    );
}

/// w5-176 tolerance witness (host face): the host face's "RY" kerning
/// tightens with weight, so "RY RY RY RY" at 64 px drops beyond the old
/// absolute 0.5 px — face design, inside the 2 % tolerance.
/// This counterexample was measured on the macOS system face. Other hosts
/// need not have that face or its kerning: Linux's DejaVu widths increase
/// along this ladder. The random host-font property above remains portable;
/// the bundled G counterexample pins narrowing on every platform.
#[cfg(target_os = "macos")]
#[test]
fn the_host_faces_tightening_ry_is_inside_the_tolerance() {
    on_the_host_fonts();
    let widths = ladder_widths(&TextLayoutEngine::new(), "RY RY RY RY", 64.0);
    let worst = widths
        .windows(2)
        .map(|p| p[1] - p[0])
        .fold(f32::MAX, f32::min);
    assert!(
        worst < -MONO_EPS,
        "the witness narrows past the old 0.5 px (worst step {worst}); widths {widths:?}"
    );
    assert!(
        ladder_drops(&widths).is_empty(),
        "…and stays inside the faces' 2 % tolerance; widths {widths:?}"
    );
}
