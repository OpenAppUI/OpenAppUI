//! P4.14 V-22 painted-pixel ship-gates — NumberField, SegmentedControl,
//! ChipGroup.
//!
//! Per `docs/build/phase4/p4-14-numberfield-segmented-chip.md`
//! § Sub-deliverable G + Phase 4 INDEX § D8: each of the three widgets
//! ships with at least one painted-pixel golden — proof that
//! `register_children` + paint surface reach.
//!
//! The assertions sample pixels at expected widget regions and assert
//! they are non-white (i.e., the widget painted SOMETHING into the
//! region) after the framework's white-background fill.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_signals::Signal;
use openapp_widgets::{chip, number_field, segmented_control, ChipGroup, ChipVariant};

use common::{new_skia_surface, on_main, render_one_frame};

// Surface dimensions. The widget paints into the FULL surface bounds
// (per `render_one_frame`'s harness shape — see
// `crates/openapp-widgets/tests/common/mod.rs:105`), so the
// sample-point arithmetic below assumes a 400×120 surface and
// computes stepper / indicator x-positions accordingly.
const SURFACE_W: u32 = 400;
const SURFACE_H: u32 = 120;

/// Read a single RGBA pixel from a Skia surface at (x, y).
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    // n32 premul: BGRA on little-endian; return as RGBA.
    (buf[2], buf[1], buf[0], buf[3])
}

/// True when the pixel is approximately white (background fill —
/// nothing painted on top).
fn is_white(p: (u8, u8, u8, u8)) -> bool {
    p.0 > 240 && p.1 > 240 && p.2 > 240
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-p4-14-number-field-painted-pixel
#[test]
fn v22_number_field_paints_into_bounds() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(42));
        let mut field = number_field(value).min(0).max(100).step(1);
        // b46801d00 moved the NumberField's stepper/chrome geometry out of
        // paint into prepare_geometry; render_one_frame only paints, so bind +
        // prepare geometry the sanctioned way first (bounds = the full surface,
        // which is what render_one_frame paints into).
        let _src = crate::common::prepare_widget_geometry(
            &mut field,
            openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
        );
        let mut slot = Some(new_skia_surface(SURFACE_W, SURFACE_H));
        render_one_frame(&field, &mut slot);
        let mut surface = slot.unwrap();
        // NumberField paints into the FULL surface bounds (400×120).
        // The right-side stepper button region is at:
        //   x = bounds.width - 18 - 4 = 400 - 22 = 378
        //   y = bounds.height / 2 = 60 (vertical center of half)
        // The stepper-bg is `0xE0E0E0` (light grey) — non-white.
        let stepper = read_pixel(&mut surface, 385, 14);
        // Outside the chrome's outline-stroke region — at the bottom
        // of the surface (y > 100), nothing was painted (stepper
        // glyph area ends well above).
        let stepper_painted = stepper.0 < 245 || stepper.1 < 245 || stepper.2 < 245;
        assert!(
            stepper_painted,
            "v22: NumberField stepper region must paint non-white pixels; \
             got rgb=({},{},{}) at (385, 14)",
            stepper.0, stepper.1, stepper.2
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-p4-14-segmented-control-painted-pixel
#[test]
fn v22_segmented_control_paints_into_bounds() {
    on_main(|| {
        use openapp_platform::WindowId;
        use openapp_widget::Runtime;
        use std::num::NonZeroU64;

        // SegmentedControl's first paint constructs an
        // `Animated<Rect>` (D2 BINDING); the construction registers
        // with the current animation scope's runtime. The standard
        // `render_one_frame` harness does NOT establish that
        // scope, so we route paint through a dedicated runtime
        // here.
        let selected: Signal<i32> = Signal::new(0);
        let ctrl = segmented_control(selected)
            .segment(0, "All")
            .segment(1, "Active")
            .segment(2, "Done");
        let mut slot = Some(new_skia_surface(SURFACE_W, SURFACE_H));

        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        runtime.scope_run(|| {
            render_one_frame(&ctrl, &mut slot);
        });
        let mut surface = slot.unwrap();
        // SegmentedControl paints into the FULL 400×120 surface
        // bounds. With 3 segments, seg_width = 400/3 ≈ 133. The
        // initial selected segment (idx 0) spans x ∈ [0, 133]; its
        // indicator overlay paints WHITE (against the container's
        // 0xE9E9EB grey bg). To witness "the widget painted", we
        // sample at x=240 (mid of segment 1, where the indicator is
        // NOT — selected = 0). That pixel must be the container bg
        // 0xE9E9EB (NOT pure white from the framework's bg-fill).
        let inside = read_pixel(&mut surface, 240, 14);
        assert!(
            !is_white(inside),
            "v22: SegmentedControl must paint non-white pixels at non-indicator \
             region (240, 14); got rgb=({},{},{})",
            inside.0,
            inside.1,
            inside.2
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-p4-14-chip-group-painted-pixel
#[test]
fn v22_chip_group_paints_three_chips() {
    on_main(|| {
        let items: Signal<Vec<String>> =
            Signal::new(vec!["Alpha".into(), "Beta".into(), "Gamma".into()]);
        let group: ChipGroup<String> = ChipGroup::new(items)
            .chip_builder(|t| chip(t.clone()).removable(true).variant(ChipVariant::Soft));
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let mut painter =
            openapp_paint::test_support::build_test_painter(new_skia_surface(SURFACE_W, SURFACE_H));
        openapp_paint::Painter::fill_rect(
            &mut painter,
            openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(255, 255, 255)),
        );
        group.paint_with(
            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                0.0,
                0.0,
                SURFACE_W as f32,
                SURFACE_H as f32,
            ),
            &mut painter,
        );
        let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
        // Sample three distinct horizontal regions — each should have
        // non-white chip pixels. A 9×9 window per region (not one pixel): the
        // Soft fill is near-white, so a single sample only reads the label's
        // glyph ink, and the label's exact placement (badge-chip-styled: cap
        // band centred) must not decide whether a chip "painted".
        let regions = [(20, 14), (110, 14), (200, 14)];
        for (x, y) in regions {
            let painted = (x - 4..=x + 4)
                .flat_map(|px| (y - 4..=y + 4).map(move |py| (px, py)))
                .any(|(px, py)| !is_white(read_pixel(&mut surface, px, py)));
            assert!(
                painted,
                "v22: ChipGroup must paint non-white pixels around ({x}, {y})"
            );
        }
    });
}
