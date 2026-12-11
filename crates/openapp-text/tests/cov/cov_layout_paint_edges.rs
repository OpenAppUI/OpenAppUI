//! Coverage closers for the few reachable arms Wave 1 missed:
//!  - `TextLayoutEngine::default()` (src/layout.rs `Default` impl).
//!  - The `TextDecoration::Underline` / `Strikethrough` translation arms
//!    in `build_skia_paragraph` (src/layout.rs).
//!  - `Paragraph::paint`'s no-op runtime paths (empty paragraph, and a
//!    non-Skia painter whose `skia_scope()` is `None`), exercised via the
//!    `__test-support` `MockPainter` — the only way to reach these without a
//!    real Skia surface (the live render path is covered by the
//!    workspace-root pixel probes, which the `-p openapp-text` coverage
//!    run does not include).
//!
//! Shaping-dependent assertions host-guard: if the control "M" shapes to
//! zero advance (no system font on the CI host), the geometry assertions
//! skip rather than assert a vacuous truth.

use openapp_paint::test_support::MockPainter;
use openapp_paint::Painter as _;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{LaidOutParagraph, TextDecoration, TextLayoutEngine, TextStyle};

/// True when the host shapes a non-zero advance (a real font is present).
fn host_has_font(engine: &TextLayoutEngine) -> bool {
    let p = engine.layout(
        "M",
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    p.intrinsic_size().width > 0.0
}

#[test]
fn engine_default_constructs_and_shapes() {
    // Exercises the `impl Default for TextLayoutEngine` arm.
    let engine = TextLayoutEngine::default();
    if !host_has_font(&engine) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let p = engine.layout(
        "hi",
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        p.intrinsic_size().width > 0.0,
        "the Default-constructed engine must shape a non-empty paragraph"
    );
}

#[test]
fn decoration_underline_and_strikethrough_still_shape() {
    // Exercises the Underline + Strikethrough arms of the TextDecoration ->
    // Skia translation. v0.1 ships only the type surface (rendering lands
    // in Phase 6), so a decorated run shapes to the same advance as an
    // undecorated one — the honest oracle here is "still shapes, no panic,
    // width unchanged", which proves the translation arm ran.
    let engine = TextLayoutEngine::new();
    if !host_has_font(&engine) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let plain_w = engine
        .layout(
            "xyz",
            &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;

    for dec in [TextDecoration::Underline, TextDecoration::Strikethrough] {
        let mut style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        style.decoration = dec;
        let w = engine
            .layout(
                "xyz",
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        assert!(w > 0.0, "{dec:?} must still shape a non-empty paragraph");
        assert!(
            (w - plain_w).abs() < 0.01,
            "{dec:?} must not change advance in v0.1 (got {w}, plain {plain_w})"
        );
    }
}

// The test proves the absence of actual glyph/primitive ink on a real
// backend.
#[test]
fn an_empty_paragraph_emits_no_glyph_or_primitive_ink() {
    let surface = skia_safe::surfaces::raster_n32_premul((32, 32)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.clear_active_clip(Color::rgba(0, 0, 0, 0));
    painter.draw_paragraph(
        &LaidOutParagraph::new_empty(),
        openapp_geo::space::Point::ZERO,
    );
    assert_eq!(painter.glyph_count_since_frame_start(), 0);
    assert_eq!(painter.fill_pixel_count_since_frame_start(), 0);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (32, 32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut rgba = vec![0; 32 * 32 * 4];
    assert!(surface.read_pixels(&info, &mut rgba, 32 * 4, (0, 0)));
    assert!(
        rgba.iter().all(|byte| *byte == 0),
        "empty resource must change no pixel"
    );
}

#[test]
fn a_non_native_observer_records_the_submission_without_inventing_ink() {
    // The observer sees the logical submission, and cannot manufacture
    // native ink.
    let engine = TextLayoutEngine::new();
    if !host_has_font(&engine) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let p = engine.layout(
        "hello",
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let mut painter = MockPainter::new();
    painter.draw_paragraph(&p, openapp_geo::space::Point::ZERO);
    assert_eq!(
        painter.paragraph_calls().count(),
        1,
        "the observer records one logical submission, independently of native ink"
    );
    assert!(painter.native_geometry_for_test().is_none());
    assert!(
        painter.calls.iter().all(|call| matches!(
            call,
            openapp_paint::test_support::mock::PaintCall::DrawParagraph { .. }
        )),
        "no primitive ink is invented by metadata observation"
    );
}
