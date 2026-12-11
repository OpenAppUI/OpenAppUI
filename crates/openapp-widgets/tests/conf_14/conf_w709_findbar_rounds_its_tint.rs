//! w7-09: the actual FindBar capsule paints the canonical rounded tint.
//!
//! Heat 1 / U5-7: the well is the filled text-field pack's quiet fill now
//! (`defaults::filled_text_field_slots`), not a private 7 % ink-over-surface
//! mix, so the tint it must paint is the pack's resolved fill — read from the
//! pack, never pinned. The probe-coverage half is unchanged.
use crate::{common, findbar_fixture::FindBarFixture};
use openapp_geo::{
    space::{Committed, Rect},
    LayoutDirection,
};
use openapp_paint::{
    test_support::{build_test_painter, drain_test_painter},
    Color,
};
use openapp_style::Theme;
use openapp_widget::FindBarRegion;
use std::path::Path;

// Deliberately unpaintable by any fixture theme role/tint/glyph: an unfilled
// capsule reveals this probe and cannot pass by matching an opaque page.
const PROBE: Color = Color::rgb(255, 0, 254);
fn count(px: &[u8], color: Color) -> usize {
    px.chunks_exact(4)
        .filter(|p| *p == [color.r(), color.g(), color.b(), color.a()])
        .count()
}
fn save(path: &Path, px: &[u8], w: u32, h: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(px)
        .unwrap();
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=pixel-witness; mechanism=the real prepared FindBar search capsule rounds its role tint, the unpaintable backing probe disappears, and the retired truncation tint is absent in both modes and directions
#[test]
fn the_findbar_capsule_rounds_channels_and_covers_the_probe() {
    common::on_main(|| {
        let mut mismatches = Vec::new();
        for dark in [false, true] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let mut theme = if dark { Theme::dark() } else { Theme::light() };
                if dark {
                    theme.surface = Color::rgb(44, 44, 46);
                    theme.on_background = Color::rgb(255, 255, 255);
                } else {
                    theme.surface = Color::rgb(31, 61, 91);
                    theme.on_background = Color::rgb(222, 202, 182);
                }
                let expected = match openapp_style::defaults::filled_text_field_slots(&theme)
                    .base
                    .and_then(|base| base.background)
                    .map(|bg| bg.resolve(&theme))
                {
                    Some(openapp_paint::Paint::Solid(c)) => c,
                    other => {
                        panic!("the filled text-field pack's well is a solid fill, got {other:?}")
                    }
                };
                assert_eq!(
                    expected.a(),
                    255,
                    "the well is opaque: it must cover whatever the pane shows"
                );
                let viewport = Rect::<Committed>::new(0.0, 0.0, 800.0, 160.0);
                let bar = FindBarFixture::new(openapp_widgets::find_bar().build(), viewport);
                let info = skia_safe::ImageInfo::new(
                    (800, 160),
                    skia_safe::ColorType::RGBA8888,
                    skia_safe::AlphaType::Unpremul,
                    None,
                );
                let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                surface.canvas().clear(skia_safe::Color::from_argb(
                    255,
                    PROBE.r(),
                    PROBE.g(),
                    PROBE.b(),
                ));
                let mut before = vec![0; 800 * 160 * 4];
                assert!(surface.read_pixels(&info, &mut before, 800 * 4, (0, 0)));
                assert_eq!(count(&before, expected), 0);
                assert_eq!(count(&before, PROBE), 800 * 160);
                let mut painter = build_test_painter(surface);
                bar.paint_in_direction(&mut painter, &theme, direction);
                let field = bar
                    .region_rect_for_test(direction, viewport, FindBarRegion::SearchField, false)
                    .unwrap();
                let mut surface = drain_test_painter(painter).unwrap();
                let mut after = vec![0; 800 * 160 * 4];
                assert!(surface.read_pixels(&info, &mut after, 800 * 4, (0, 0)));
                let mut interior = Vec::new();
                for y in (field.origin.y + 5.0).ceil() as usize
                    ..(field.origin.y + field.size.height - 5.0).floor() as usize
                {
                    for x in (field.origin.x + field.size.width * 0.25).ceil() as usize
                        ..(field.origin.x + field.size.width * 0.75).floor() as usize
                    {
                        let i = (y * 800 + x) * 4;
                        interior.extend_from_slice(&after[i..i + 4]);
                    }
                }
                let observed = (count(&interior, expected), count(&interior, PROBE));
                if observed.0 <= 50 || observed.1 != 0 {
                    mismatches.push(format!(
                        "{dark} {direction:?}: pack-fill/probe pixel counts {observed:?}"
                    ));
                }
                if let Some(folder) = std::env::var_os("OPENAPP_W709_FRAMES") {
                    save(
                        &Path::new(&folder).join(format!(
                            "{}-{direction:?}.png",
                            if dark { "dark" } else { "light" }
                        )),
                        &after,
                        800,
                        160,
                    );
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "canonical tint / opaque coverage failed: {mismatches:?}"
        );
    });
}
