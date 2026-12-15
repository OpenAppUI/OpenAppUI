//! Plan-gate experiment only: fixed fixture raster, no production renderer change.
use openapp_geo::space::{Committed, Rect};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Stroke};
use skia_safe::{surfaces, ImageInfo};
fn render(target: Rect<Committed>, radius: f32, offset: (f32, f32), canonical: u8) -> Vec<u8> {
    let info = ImageInfo::new(
        (1000, 700),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 245, 245, 247));
    let mut painter = build_test_painter(surface);
    let ring: Rect<Committed> = openapp_paint::snap_stroke_rect(
        Rect::new(
            target.origin.x - 3.0,
            target.origin.y - 3.0,
            target.size.width + 6.0,
            target.size.height + 6.0,
        ),
        1.0,
        2.0,
    );
    let paint = Paint::Solid(Color::rgb(0, 105, 219));
    let stroke = Stroke::default().with_width(2.0);
    if canonical > 0 {
        // A deliberately bounded experiment, NOT the production cache: the
        // two prescribed fixture shapes each fit this <=320x220 raster.
        let left = (ring.origin.x - 2.0).floor();
        let top = (ring.origin.y - 2.0).floor();
        let w = (ring.origin.x + ring.size.width + 2.0).ceil() - left;
        let h = (ring.origin.y + ring.size.height + 2.0).ceil() - top;
        assert!(
            w <= 320.0 && h <= 220.0,
            "experiment refuses unbounded allocation"
        );
        let tile_info = ImageInfo::new(
            (w as i32, h as i32),
            if canonical == 2 {
                skia_safe::ColorType::Alpha8
            } else {
                skia_safe::ColorType::N32
            },
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut scratch = surfaces::raster(&tile_info, None, None).unwrap();
        scratch.canvas().clear(skia_safe::Color::TRANSPARENT);
        let mut stroke_painter = build_test_painter(scratch);
        stroke_painter.stroke_rrect(
            Rect::new(
                ring.origin.x - left,
                ring.origin.y - top,
                ring.size.width,
                ring.size.height,
            ),
            radius + 3.0,
            &paint,
            &stroke,
        );
        let mut scratch = drain_test_painter(stroke_painter).unwrap();
        let image = scratch.image_snapshot();
        if canonical == 2 {
            let mut tint = skia_safe::Paint::default();
            tint.set_anti_alias(true);
            tint.set_color4f(
                skia_safe::Color4f::new(0.0, 105.0 / 255.0, 219.0 / 255.0, 1.0),
                None,
            );
            openapp_paint::test_support::with_test_canvas(&mut painter, |canvas| {
                canvas.draw_image_rect(
                    &image,
                    None,
                    skia_safe::Rect::from_xywh(left + offset.0, top + offset.1, w, h),
                    &tint,
                );
            });
        } else {
            painter.draw_image(
                &openapp_paint::Image::from_skia_image(image),
                Rect::new(left + offset.0, top + offset.1, w, h),
            );
        }
    } else {
        painter.stroke_rrect(
            Rect::new(
                ring.origin.x + offset.0,
                ring.origin.y + offset.1,
                ring.size.width,
                ring.size.height,
            ),
            radius + 3.0,
            &paint,
            &stroke,
        );
    }
    let mut surface = drain_test_painter(painter).unwrap();
    let mut pixels = vec![0; 1000 * 700 * 4];
    assert!(surface.read_pixels(&info, &mut pixels, 4000, (0, 0)));
    let width = if target.size.width > 100.0 { 300 } else { 150 };
    let mut crop = Vec::new();
    for y in 0..200 {
        let start = ((y + offset.1 as usize) * 1000 + offset.0 as usize) * 4;
        crop.extend_from_slice(&pixels[start..start + width * 4]);
    }
    assert!(
        crop.chunks_exact(4).any(|p| p == [0, 105, 219, 255]),
        "missing stroke cannot pass"
    );
    crop
}
#[test]
fn bounded_canonical_strokes_are_clipped_translation_invariant() {
    for (target, radius) in [
        (Rect::new(0.0, 0.0, 300.0, 200.0), 100.0),
        (Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0),
    ] {
        let a = render(target, radius, (0.0, 0.0), 1);
        let b = render(target, radius, (150.0, 110.0), 1);
        let changed = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            a == b,
            "canonical stroke: {target:?}; changed_pixels={changed}"
        );
    }
}
#[test]
fn rgba_scratch_strokes_are_not_the_single_material_reference() {
    for (target, radius) in [
        (Rect::new(0.0, 0.0, 300.0, 200.0), 100.0),
        (Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0),
    ] {
        let a = render(target, radius, (150.0, 110.0), 0);
        let b = render(target, radius, (150.0, 110.0), 1);
        let changed = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        // The approved area recipe composes original material once; storing
        // tinted edge pixels and composing them again is not its reference.
        assert_ne!(
            a, b,
            "RGBA scratch must expose its second composition: {target:?}"
        );
        assert!(
            changed > 0,
            "the obsolete route cannot masquerade as canonical"
        );
    }
}

#[test]
fn bounded_alpha_masks_match_the_fully_contained_native_reference() {
    let mut failures = Vec::new();
    for (target, radius) in [
        (Rect::new(0.0, 0.0, 300.0, 200.0), 100.0),
        (Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0),
    ] {
        let native = render(target, radius, (150.0, 110.0), 0);
        let mask = render(target, radius, (150.0, 110.0), 2);
        let clipped = render(target, radius, (0.0, 0.0), 2);
        assert!(
            mask == clipped,
            "the alpha mask must preserve clipped integer translation"
        );
        let changed = native
            .chunks_exact(4)
            .zip(mask.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        let max_delta = native
            .iter()
            .zip(&mask)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        let samples: Vec<_> = native
            .chunks_exact(4)
            .zip(mask.chunks_exact(4))
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(8)
            .map(|(i, (a, b))| (i, a.to_vec(), b.to_vec()))
            .collect();
        if changed > 0 {
            failures.push(format!(
                "{target:?}: {changed} pixels, peak {max_delta}; {samples:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "canonical coverage mask vs native:\n{}",
        failures.join("\n")
    );
}

#[test]
fn canonical_masks_have_repeatable_review_frames() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702/stroke-review");
    std::fs::create_dir_all(&folder).unwrap();
    for (slug, target, radius, width) in [
        ("pill", Rect::new(0.0, 0.0, 300.0, 200.0), 100.0, 300),
        ("button", Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0, 150),
    ] {
        for (placement, offset) in [("clipped", (0.0, 0.0)), ("contained", (150.0, 110.0))] {
            for (renderer, mode) in [("native", 0), ("mask", 2)] {
                let pixels = render(target, radius, offset, mode);
                let repeat = render(target, radius, offset, mode);
                assert!(
                    pixels == repeat,
                    "review frame must repeat exactly: {slug}/{placement}/{renderer}"
                );
                let path = folder.join(format!("{slug}-{placement}-{renderer}.png"));
                let mut encoder =
                    png::Encoder::new(std::fs::File::create(path).unwrap(), width, 200);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
        }
    }
}
