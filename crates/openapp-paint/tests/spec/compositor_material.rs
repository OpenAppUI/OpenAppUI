//! P4 contracts replacing the retired immediate-glass/overlay public API tests.
#![cfg(all(feature = "skia", feature = "__test-support"))]
use openapp_geo::space::Rect;
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter, PaintCall};
use openapp_paint::{BackdropMaterial, Color, Paint, Painter};
fn material() -> BackdropMaterial {
    BackdropMaterial::new(
        5.,
        0.5,
        Color::rgba(40, 80, 120, 20),
        Color::rgba(30, 60, 90, 10),
    )
}
#[test]
fn software_and_reduced_transparency_use_the_declared_opaque_fallback() {
    for opaque in [false, true] {
        let surface = skia_safe::surfaces::raster_n32_premul((20, 20)).unwrap();
        let mut painter = build_test_painter(surface);
        painter.clear_active_clip(Color::rgba(0, 0, 0, 0));
        openapp_paint::__private::begin_composition(
            &mut painter,
            Rect::new(2., 2., 16., 16.),
            3.,
            material(),
            None,
            opaque,
        );
        let mut surface = drain_test_painter(painter).unwrap();
        let info = skia_safe::ImageInfo::new(
            (20, 20),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let mut bytes = vec![0; 20 * 20 * 4];
        assert!(surface.read_pixels(&info, &mut bytes, 80, (0, 0)));
        assert_eq!(
            &bytes[(10 * 20 + 10) * 4..(10 * 20 + 10) * 4 + 4],
            &[30, 60, 90, 255]
        );
        assert_eq!(&bytes[0..4], &[0, 0, 0, 0]);
    }
}
#[test]
fn material_precedes_foreground_inside_one_opacity_group() {
    let mut painter = MockPainter::new();
    openapp_paint::__private::begin_composition(
        &mut painter,
        Rect::new(0., 0., 20., 20.),
        4.,
        material(),
        Some(0.5),
        false,
    );
    painter.fill_rect(
        Rect::new(4., 4., 5., 5.),
        &Paint::Solid(Color::rgb(255, 255, 255)),
    );
    painter.pop_layer();
    assert!(matches!(
        painter.calls[0],
        PaintCall::PushLayer { opacity: 0.5 }
    ));
    assert!(matches!(painter.calls[1], PaintCall::Material { params, .. } if params == material()));
    assert!(matches!(painter.calls.last(), Some(PaintCall::PopLayer)));
}
#[test]
fn reduced_transparency_bypasses_material_recording() {
    let mut painter = MockPainter::new();
    openapp_paint::__private::begin_composition(
        &mut painter,
        Rect::new(0., 0., 20., 20.),
        4.,
        material(),
        None,
        true,
    );
    assert!(!painter
        .calls
        .iter()
        .any(|call| matches!(call, PaintCall::Material { .. })));
    assert!(matches!(
        painter.calls.last(),
        Some(PaintCall::FillRrect { .. })
    ));
}
#[test]
fn retired_primitives_are_absent_from_the_app_api() {
    let api = include_str!("../../../../api/openapp.txt");
    for name in [
        "openapp::GlassParams",
        "::glass_rrect:",
        "::begin_overlay_phase:",
        "::overlay_phase_engaged:",
    ] {
        assert!(!api.contains(name), "retired app primitive: {name}");
    }
    assert!(api.contains("openapp::BackdropMaterial"));
}
