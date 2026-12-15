//! Independent CPU Skia rasterization and analytic IEC sRGB/source-over oracles.
//! No compositor pictures, planner, shaders or reference executor in the oracle.
use super::*;
use crate::__private::compositor::{draw_viewport, SceneRecorder, ViewportFactory};
use crate::{Color, Image, LinearGradient, Paint, Painter, Paragraph, Path, Shadow};
use openapp_geo::space::{Point, Rect};
fn render(scene: &RecordedScene, background: Color) -> Vec<u8> {
    let mut s = Session::new().expect("native GPU required; rerun outside sandbox");
    let shader = s.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
    });
    let present = pipeline(
        &s.device,
        &shader,
        "fullscreen",
        "present",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        None,
    );
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, scene, &mut store, &present).unwrap();
    s.flush_skia();
    let mut e = s.device.create_command_encoder(&Default::default());
    gpu.encode(&s, &mut store, &mut e, background, &mut None)
        .unwrap();
    s.submit(e);
    gpu.pixels(&s).unwrap()
}
struct Text(skia_safe::textlayout::Paragraph);
impl crate::__private::ParagraphSeal for Text {}
impl Paragraph for Text {
    fn intrinsic_size(&self) -> openapp_geo::Size {
        openapp_geo::Size {
            width: 88.,
            height: 32.,
        }
    }
    fn record(&self, r: &mut crate::ParagraphRecorder) {
        r.native_text(&self.0, Point::new(0., 0.));
    }
}
fn text() -> Text {
    use skia_safe::textlayout::*;
    let mut fonts = FontCollection::new();
    fonts.set_default_font_manager(skia_safe::FontMgr::default(), None);
    let mut style = TextStyle::new();
    style
        .set_font_size(22.)
        .set_font_families(&["Helvetica"])
        .set_color(skia_safe::Color::from_argb(190, 215, 80, 35));
    let mut ps = ParagraphStyle::new();
    ps.set_text_style(&style);
    let mut b = ParagraphBuilder::new(&ps, fonts);
    b.add_text("Ag fj 29");
    let mut p = b.build();
    p.layout(88.);
    Text(p)
}
fn image() -> Image {
    let mut bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut bytes, 2, 2);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .unwrap()
            .write_image_data(&[
                240, 30, 80, 255, 30, 210, 90, 128, 70, 40, 230, 64, 255, 0, 255, 0,
            ])
            .unwrap();
    }
    Image::from_encoded_bytes(&bytes).unwrap()
}
fn content(p: &mut dyn Painter, kind: usize, image: &Image, text: &Text, cuts: bool) {
    p.save();
    p.translate(6.25, 5.75);
    p.clip_rrect(Rect::new(0., 0., 91., 65.), 10.);
    p.save();
    p.clip_rect(Rect::new(2., 1., 87., 61.));
    if cuts {
        cut(p, false);
        cut(p, true);
    }
    match kind {
        0 => p.draw_paragraph(text, Point::new(1.25, 13.5)),
        1 => p.draw_image(image, Rect::new(0.5, 0.5, 88., 60.)),
        2 => p.fill_rect(
            Rect::new(0., 0., 91., 65.),
            &Paint::LinearGradient(LinearGradient::new(
                Point::new(0., 0.),
                Point::new(91., 65.),
                vec![
                    (0., Color::rgba(235, 40, 90, 60)),
                    (1., Color::rgba(20, 170, 225, 220)),
                ],
            )),
        ),
        3 => p.draw_shadow(
            &Path::rounded_rect(Rect::new(18., 15., 48., 30.), 7.),
            &Shadow::new(
                openapp_geo::Point::new(3., 4.),
                5.,
                Color::rgba(130, 40, 220, 170),
            ),
        ),
        _ => p.fill_rrect(
            Rect::new(-1., -1., 94., 68.),
            12.,
            &Paint::Solid(Color::rgba(210, 70, 120, 130)),
        ),
    }
    if cuts {
        cut(p, true);
    }
    p.restore();
    p.restore();
    p.fill_rect(
        Rect::new(103., 74., 4., 4.),
        &Paint::Solid(Color::rgb(50, 210, 110)),
    );
}
struct Empty;
impl ViewportFactory for Empty {
    fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
        Ok(Box::new(Empty))
    }
}
impl ViewportRenderer for Empty {
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
        clear(frame.encoder, frame.target, wgpu::Color::TRANSPARENT);
        Ok(())
    }
}
fn cut(r: &mut dyn Painter, material: bool) {
    // Both intersect the content and force actual recording cuts, while the
    // transparent viewport / identity material leave the oracle unchanged.
    if material {
        crate::__private::begin_composition(
            r,
            Rect::new(0., 0., 110., 80.),
            0.,
            crate::BackdropMaterial::new(0., 1., Color::rgba(0, 0, 0, 0), Color::rgb(255, 0, 255)),
            None,
            false,
        );
    } else {
        draw_viewport(
            r,
            &Viewport::new(Empty, Color::rgba(0, 0, 0, 0)),
            Rect::new(0., 0., 110., 80.),
        );
    }
}
#[test]
fn content_pixels_raster_reference_at_fractional_scales_and_cuts() {
    let image = image();
    let text = text();
    for scale in [1., 1.25, 1.5, 2.] {
        let size = ((112. * scale) as u32, (84. * scale) as u32);
        for kind in 0..5 {
            let mut surface =
                skia_safe::surfaces::raster_n32_premul((size.0 as i32, size.1 as i32)).unwrap();
            surface.canvas().clear(skia_safe::Color::TRANSPARENT);
            let mut p = crate::test_support::build_test_painter(surface);
            p.save();
            p.scale(scale, scale);
            content(&mut p, kind, &image, &text, false);
            p.restore();
            let mut surface = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (size.0 as i32, size.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut reference = vec![0; (size.0 * size.1 * 4) as usize];
            assert!(surface.read_pixels(&info, &mut reference, size.0 as usize * 4, (0, 0)));
            assert!(
                reference.chunks_exact(4).filter(|p| p[3] > 10).count() > 100,
                "nonempty oracle {kind}"
            );
            for cuts in [false, true] {
                let mut r = SceneRecorder::new(size, scale).unwrap();
                r.save();
                r.clip_rrect(Rect::new(0., 0., 112., 84.), 2.);
                if cuts {
                    cut(&mut r, false);
                }
                content(&mut r, kind, &image, &text, cuts);
                if cuts {
                    cut(&mut r, true);
                }
                r.restore();
                let actual = render(&r.finish().unwrap(), Color::rgb(35, 65, 95));
                let mut sum = 0usize;
                let mut large = 0usize;
                let mut max = 0u8;
                let mut expected_pixels = Vec::new();
                for (a, p) in actual.chunks_exact(4).zip(reference.chunks_exact(4)) {
                    let alpha = f64::from(p[3]) / 255.;
                    for c in 0..3 {
                        // Skia's premultiplied encoded raster, composed over the
                        // background in the encoded space, like Skia would.
                        let expected = (f64::from(p[c]) + [35., 65., 95.][c] * (1. - alpha))
                            .round()
                            .clamp(0., 255.) as u8;
                        expected_pixels.push(expected);
                        let d = a[c].abs_diff(expected);
                        sum += d as usize;
                        large += usize::from(d > 16);
                        max = max.max(d);
                    }
                    assert_eq!(a[3], 255);
                }
                let channels = reference.len() / 4 * 3;
                {
                    // CPU/GPU glyph hinting and rounded clip AA can move coverage by one
                    // physical pixel. Symmetric nearest-neighbor bounds prevent
                    // missing strokes; ink mass prevents dilation from passing.
                    let rgb: Vec<u8> = actual
                        .chunks_exact(4)
                        .flat_map(|p| p[..3].iter().copied())
                        .collect();
                    for (a, b) in [(&rgb, &expected_pixels), (&expected_pixels, &rgb)] {
                        let mut bad = 0;
                        for y in 1..size.1 as usize - 1 {
                            for x in 1..size.0 as usize - 1 {
                                let i = (y * size.0 as usize + x) * 3;
                                let best = (-1isize..=1)
                                    .flat_map(|dy| (-1isize..=1).map(move |dx| (dy, dx)))
                                    .map(|(dy, dx)| {
                                        let j = (((y as isize + dy) as usize) * size.0 as usize
                                            + (x as isize + dx) as usize)
                                            * 3;
                                        (0..3).map(|c| a[i + c].abs_diff(b[j + c])).max().unwrap()
                                    })
                                    .min()
                                    .unwrap();
                                bad += usize::from(best > 35);
                            }
                        }
                        assert!(
                            bad * 100 < (size.0 * size.1) as usize,
                            "raster edge displacement kind={kind} scale={scale} cuts={cuts}: {bad}"
                        );
                    }
                    let mass = |v: &[u8]| -> usize {
                        v.chunks_exact(3)
                            .map(|p| {
                                (0..3)
                                    .map(|c| p[c].abs_diff([35, 65, 95][c]) as usize)
                                    .sum::<usize>()
                            })
                            .sum()
                    };
                    let (a, b) = (mass(&rgb), mass(&expected_pixels));
                    assert!(
                        a.abs_diff(b) * 100 < b * 12,
                        "raster ink mass kind={kind} {a} vs {b}"
                    );
                    assert!(
                        sum as f64 / (channels as f64) < 2.,
                        "raster mean error kind={kind}"
                    );
                }
                // Text included: the recorder snaps a paragraph's origin to the
                // device pixel grid as the raster painter does, so glyphs land
                // on the same subpixel phase.
                assert!(
                    large * 100 < channels,
                    "kind={kind} scale={scale} cuts={cuts}: outliers={large}/{channels}, max={max}"
                );
            }
        }
    }
}
#[test]
fn content_pixels_group_opacity_and_srgb_alpha_are_analytic() {
    for scale in [1., 1.25, 1.5, 2.] {
        let size = ((80. * scale) as u32, (64. * scale) as u32);
        let mut r = SceneRecorder::new(size, scale).unwrap();
        r.push_layer(0.5);
        r.fill_rect(
            Rect::new(4., 4., 48., 48.),
            &Paint::Solid(Color::rgb(200, 40, 80)),
        );
        cut(&mut r, false);
        r.fill_rect(
            Rect::new(24., 4., 48., 48.),
            &Paint::Solid(Color::rgb(20, 180, 100)),
        );
        r.pop_layer();
        let actual = render(&r.finish().unwrap(), Color::rgb(30, 60, 90));
        for (x, color) in [
            (12., [200., 40., 80.]),
            (32., [20., 180., 100.]),
            (64., [20., 180., 100.]),
        ] {
            let offset = ((((24. * scale) as u32) * size.0 + (x * scale) as u32) * 4) as usize;
            for c in 0..3 {
                // A compositor group composes in the encoded space, like Skia.
                let expected = (0.5_f64 * color[c] + 0.5 * [30., 60., 90.][c]).round() as u8;
                assert!(
                    actual[offset + c].abs_diff(expected) <= 2,
                    "group scale={scale} x={x} c={c}: {} != {expected}",
                    actual[offset + c]
                );
            }
        }
    }
    // Transfer knee, low alpha, channel order, transparent texels. Presentation
    // stores premultiplied sRGB-encoded values, Skia's convention.
    for alpha in [0, 1, 16, 64, 128, 255] {
        let mut r = SceneRecorder::new((8, 8), 1.).unwrap();
        r.fill_rect(
            Rect::new(0., 0., 8., 8.),
            &Paint::Solid(Color::rgba(200, 10, 80, alpha)),
        );
        let a = render(&r.finish().unwrap(), Color::rgba(0, 0, 0, 0));
        assert_eq!(a[3], alpha);
        for (c, value) in [200., 10., 80.].into_iter().enumerate() {
            // Account for unavoidable 8-bit UI premultiplication quantization.
            let expected = (value * f64::from(alpha) / 255.).round() as u8;
            assert!(
                a[c].abs_diff(expected) <= 3,
                "alpha={alpha} c={c}: {} != {expected}",
                a[c]
            );
        }
    }
}

#[test]
fn content_pixels_decoded_rgba_and_gradient_have_analytic_interiors() {
    let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
    r.draw_image(&image(), Rect::new(0., 0., 2., 2.));
    r.fill_rect(
        Rect::new(0., 8., 64., 32.),
        &Paint::LinearGradient(LinearGradient::new(
            Point::new(0., 8.),
            Point::new(64., 8.),
            vec![(0., Color::rgb(0, 0, 0)), (1., Color::rgb(255, 255, 255))],
        )),
    );
    let pixels = render(&r.finish().unwrap(), Color::rgb(0, 0, 0));
    for (x, y, rgba) in [
        (0, 0, [240., 30., 80., 255.]),
        (1, 0, [30., 210., 90., 128.]),
        (0, 1, [70., 40., 230., 64.]),
        (1, 1, [255., 0., 255., 0.]),
    ] {
        for c in 0..3 {
            let a: f64 = rgba[3];
            // Premultiplied sRGB-encoded, Skia's convention.
            let expected = (rgba[c] * a / 255.).round() as u8;
            assert!(
                pixels[(y * 64 + x) * 4 + c].abs_diff(expected) <= 3,
                "decoded PNG at {x},{y} c={c}"
            );
        }
    }
    for x in [4, 16, 32, 48, 60] {
        let expected = ((x as f64 + 0.5) / 64. * 255.).round() as u8;
        for c in 0..3 {
            assert!(
                pixels[(20 * 64 + x) * 4 + c].abs_diff(expected) <= 2,
                "gradient x={x} c={c}"
            );
        }
    }
}
