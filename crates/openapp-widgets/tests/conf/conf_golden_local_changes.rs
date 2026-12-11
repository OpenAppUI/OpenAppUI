//! Local defects must not disappear when unchanged canvas is added. These
//! witnesses exercise the public comparator on a real widget render, not a
//! reimplementation of its decision rule. No committed PNG is overwritten.
use crate::common::on_main;
use openapp_paint::test_support::golden::{compare_surfaces, GoldenError, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::Theme;
use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};
fn mode() -> GoldenMode {
    // Repoint to the approved local comparator mode when implemented; keep
    // every local-defect and noise assertion below unchanged.
    GoldenMode::LocalChange
}
fn rendered(w: i32, h: i32) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::WHITE);
    let mut painter = build_test_painter(surface);
    let button = openapp_widgets::button("Compare this control");
    paint_prepared_fixture(
        (
            &button,
            openapp_geo::space::Rect::new(40.0, 40.0, 160.0, 44.0),
            &PaintFixture::new(&Theme::light()),
        ),
        &mut painter,
    );
    drain_test_painter(painter).unwrap()
}
fn rect(surface: &mut skia_safe::Surface, x: f32, y: f32, w: f32, h: f32, color: skia_safe::Color) {
    let mut paint = skia_safe::Paint::default();
    paint.set_color(color);
    paint.set_anti_alias(false);
    surface
        .canvas()
        .draw_rect(skia_safe::Rect::from_xywh(x, y, w, h), &paint);
}
fn assert_rejected(
    actual: &mut skia_safe::Surface,
    expected: &mut skia_safe::Surface,
    subject: &str,
) {
    let verdict = compare_surfaces(actual, expected, mode());
    assert!(
        matches!(verdict, Err(GoldenError::Mismatch { .. })),
        "{subject} escaped the comparator: {verdict:?}"
    );
}
#[test]
fn a_two_pixel_ring_on_a_real_control_is_rejected() {
    on_main(|| {
        let mut expected = rendered(640, 360);
        let mut actual = rendered(640, 360);
        for (x, y, w, h) in [
            (38.0, 38.0, 164.0, 2.0),
            (38.0, 84.0, 164.0, 2.0),
            (38.0, 40.0, 2.0, 44.0),
            (200.0, 40.0, 2.0, 44.0),
        ] {
            rect(&mut actual, x, y, w, h, skia_safe::Color::BLUE);
        }
        assert_rejected(&mut actual, &mut expected, "added 2px focus ring");
    });
}
#[test]
fn a_one_pixel_rule_is_rejected_without_global_error_dilution() {
    on_main(|| {
        let mut expected = rendered(640, 360);
        let mut actual = rendered(640, 360);
        rect(&mut actual, 40.0, 95.0, 160.0, 1.0, skia_safe::Color::BLACK);
        assert_rejected(&mut actual, &mut expected, "added 1px rule");
    });
}
#[test]
fn the_same_local_defect_cannot_be_hidden_by_more_canvas() {
    on_main(|| {
        let mut escaped = Vec::new();
        for size in [256, 512, 1024] {
            let mut expected = rendered(size, size);
            let mut actual = rendered(size, size);
            rect(&mut actual, 210.0, 70.0, 4.0, 16.0, skia_safe::Color::BLACK);
            if compare_surfaces(&mut actual, &mut expected, mode()).is_ok() {
                escaped.push(size);
            }
        }
        assert!(
            escaped.is_empty(),
            "identical 64px high-contrast local defect escaped at canvas sizes {escaped:?}"
        );
    });
}
#[test]
fn local_defects_at_tile_boundaries_are_not_split_below_the_gate() {
    on_main(|| {
        let mut escaped = Vec::new();
        for origin in [15.0, 31.0, 63.0, 127.0] {
            let mut expected = rendered(640, 360);
            let mut actual = rendered(640, 360);
            rect(&mut actual, origin, 120.0, 2.0, 16.0, skia_safe::Color::RED);
            if compare_surfaces(&mut actual, &mut expected, mode()).is_ok() {
                escaped.push(origin);
            }
        }
        assert!(
            escaped.is_empty(),
            "boundary-straddling defects escaped at {escaped:?}"
        );
    });
}
#[test]
fn identical_widget_renders_pass_strict_and_tolerant_comparison() {
    on_main(|| {
        let mut a = rendered(640, 360);
        let mut b = rendered(640, 360);
        assert!(compare_surfaces(&mut a, &mut b, GoldenMode::Strict).is_ok());
        assert!(compare_surfaces(&mut a, &mut b, mode()).is_ok());
    });
}
#[test]
fn a_single_channel_rounding_step_remains_tolerated() {
    on_main(|| {
        let mut a = rendered(640, 360);
        let mut b = rendered(640, 360);
        rect(
            &mut a,
            0.0,
            0.0,
            640.0,
            20.0,
            skia_safe::Color::from_rgb(254, 255, 255),
        );
        assert!(
            compare_surfaces(&mut a, &mut b, mode()).is_ok(),
            "1/255 channel rounding noise is not a local feature"
        );
        assert!(
            compare_surfaces(&mut a, &mut b, GoldenMode::Strict).is_err(),
            "negative control must actually differ"
        );
    });
}
#[test]
fn dimensions_and_strict_mode_keep_their_existing_contract() {
    on_main(|| {
        let mut a = rendered(256, 256);
        let mut b = rendered(257, 256);
        assert!(matches!(
            compare_surfaces(&mut a, &mut b, mode()),
            Err(GoldenError::DimensionMismatch { .. })
        ));
        let mut b = rendered(256, 256);
        rect(&mut b, 1.0, 1.0, 1.0, 1.0, skia_safe::Color::BLACK);
        assert!(matches!(
            compare_surfaces(&mut a, &mut b, GoldenMode::Strict),
            Err(GoldenError::Mismatch { .. })
        ));
    });
}

#[test]
fn eight_diagonally_connected_pixels_are_one_local_change() {
    on_main(|| {
        let mut expected = rendered(512, 512);
        let mut actual = rendered(512, 512);
        for i in 0..8 {
            rect(
                &mut actual,
                480.0 + i as f32,
                480.0 + i as f32,
                1.0,
                1.0,
                skia_safe::Color::BLACK,
            );
        }
        let error = compare_surfaces(&mut actual, &mut expected, mode()).unwrap_err();
        match error {
            GoldenError::Mismatch {
                max_channel_delta,
                largest_component_pixels,
                largest_component_bounds,
                ..
            } => {
                assert_eq!(max_channel_delta, 255);
                assert_eq!(largest_component_pixels, 8);
                assert_eq!(largest_component_bounds, Some((480, 480, 487, 487)));
            }
            other => panic!("expected local-change diagnostics, got {other:?}"),
        }
    });
}

#[test]
fn small_separate_components_do_not_join_across_row_edges() {
    on_main(|| {
        let mut expected = rendered(512, 512);
        let mut actual = rendered(512, 512);
        rect(&mut actual, 480.0, 480.0, 1.0, 7.0, skia_safe::Color::BLACK);
        rect(&mut actual, 508.0, 400.0, 4.0, 1.0, skia_safe::Color::BLACK);
        rect(&mut actual, 0.0, 401.0, 4.0, 1.0, skia_safe::Color::BLACK);
        assert!(
            compare_surfaces(&mut actual, &mut expected, mode()).is_ok(),
            "a seven-pixel cluster and two distant four-pixel clusters stay below the local gate"
        );
    });
}

#[test]
fn isolated_changes_still_obey_the_global_error_ceiling() {
    on_main(|| {
        let mut expected = rendered(128, 128);
        let mut actual = rendered(128, 128);
        // The lower strip is blank in the subject. Every changed pixel is
        // separated by two untouched pixels, but total error exceeds 1%.
        for y in (96..128).step_by(3) {
            for x in (0..128).step_by(3) {
                rect(
                    &mut actual,
                    x as f32,
                    y as f32,
                    1.0,
                    1.0,
                    skia_safe::Color::BLACK,
                );
            }
        }
        match compare_surfaces(&mut actual, &mut expected, mode()).unwrap_err() {
            GoldenError::Mismatch {
                mean_abs_error,
                largest_component_pixels,
                ..
            } => {
                assert!(mean_abs_error / 255.0 > 0.01);
                assert_eq!(largest_component_pixels, 1);
            }
            other => panic!("expected global-error rejection, got {other:?}"),
        }
    });
}
