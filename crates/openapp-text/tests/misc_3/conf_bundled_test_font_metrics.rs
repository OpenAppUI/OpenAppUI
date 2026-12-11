//! Windows-port Wave 1 (dev-05): text metrics in tests are FONT-FILE-determined,
//! not host-determined. With the bundled Noto Sans installed, the shaped
//! geometry of a reference string is pinned to constants that every OS must
//! reproduce (shaping + advances come from the TTF via HarfBuzz inside Skia).
//! RED before the card: the same string laid out through the host manager
//! resolves to SF Pro / Segoe UI with different advances. The install is an
//! explicit opt-in for golden/pixel tests (see `openapp_text::test_font`).

use openapp_paint::Color;
use openapp_text::test_font::{install_test_font, TEST_FONT_FAMILY};
use openapp_text::LaidOutParagraph;

const SAMPLE: &str = "Hamburgefonstiv";
const PX: f32 = 13.0;
// The line height is R15's normalised line box — `NORMALISED_LINE_HEIGHT` ×
// px, snapped to the whole px the engine lays a line out on (13 → 15.6 → 16) —
// ONE value on every host and in every font.
// (A fn, not a const: `f32::round` is const only from Rust 1.90; the MSRV is 1.86.)
fn expected_height() -> f32 {
    (PX * openapp_text::NORMALISED_LINE_HEIGHT).round()
}
// Derived from the bundled NotoSans-Regular.ttf: 8235 hmtx units minus
// 10 GPOS pair-adjustment units, at 13px / 1000 units-per-em = 106.925px.
// The old 106.920 pin was the macOS result rounded to two decimals; Linux
// rounds the same advance to 106.930. Keep the original 0.01 tolerance around
// the font-file value, rather than around either host's rounded measurement.
const EXPECTED_ADVANCE: f32 = 106.925;

fn layout_sample() -> (f32, f32, usize) {
    let mut p = LaidOutParagraph::from_simple_string(
        SAMPLE,
        PX,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let boxes = p.glyph_boxes_for_test(0, SAMPLE.len());
    let advance = boxes.iter().map(|b| b.2).fold(0.0f32, f32::max)
        - boxes.iter().map(|b| b.0).fold(f32::MAX, f32::min);
    (p.height(), advance, p.notdef_glyph_count())
}

#[test]
fn bundled_font_pins_shaped_metrics_on_every_host() {
    assert!(install_test_font(), "bundled test font must install");
    let (height, advance, notdef) = layout_sample();
    eprintln!("PROBE bundled font: family={TEST_FONT_FAMILY} height={height:.3} advance={advance:.3} notdef={notdef}");
    assert_eq!(notdef, 0);
    assert!(
        (height - expected_height()).abs() < 0.01,
        "height {height} != pinned {}",
        expected_height()
    );
    assert!(
        (advance - EXPECTED_ADVANCE).abs() < 0.01,
        "advance {advance} != pinned {EXPECTED_ADVANCE}"
    );
}

/// `OPENAPP_TEST_FONT=system` is the per-process escape hatch: the install is a
/// no-op and the host manager stays in charge.
#[test]
fn opt_out_env_leaves_the_host_manager_installed() {
    // SAFETY: nextest is process-per-test — no concurrent env readers, and the
    // variable cannot leak into a sibling test.
    unsafe { std::env::set_var("OPENAPP_TEST_FONT", "system") };
    assert!(!install_test_font(), "opt-out must not install");
    assert_eq!(
        openapp_text::font_install_generation(),
        0,
        "opt-out must not bump the install generation"
    );
}
