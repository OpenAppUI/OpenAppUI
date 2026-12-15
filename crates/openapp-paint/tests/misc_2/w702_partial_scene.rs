//! Exact full/partial/repeated-partial scene oracle; names are roster data.
use openapp_geo::space::{Committed, Rect};
use openapp_paint::test_support::scene::SceneProbe;
use openapp_paint::{Color, Paint, SkiaPainter, Stroke, WindowPainterState};
const SIZE: (u32, u32) = (600, 420);
#[derive(Clone, Copy)]
struct Scene {
    name: &'static str,
    radius: f32,
    scroll: f32,
    dark: bool,
}
fn colors(dark: bool) -> (Color, Color, Color, Color) {
    if dark {
        (
            Color::rgb(30, 30, 30),
            Color::rgb(45, 45, 45),
            Color::rgb(52, 52, 52),
            Color::rgba(255, 255, 255, 24),
        )
    } else {
        (
            Color::rgb(245, 245, 247),
            Color::rgb(255, 255, 255),
            Color::rgb(190, 190, 193),
            Color::rgba(0, 0, 0, 24),
        )
    }
}
fn frame(
    state: WindowPainterState,
    probe: &SceneProbe,
    scene: Scene,
    hover: bool,
    partial: bool,
) -> (WindowPainterState, Vec<u8>) {
    let (background, card, outline, wash) = colors(scene.dark);
    let mut painter = SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, background);
    probe.observe_frame(&mut painter, SIZE, 1.0, false, |p| {
        p.save();
        if partial {
            p.clip_to_damage_rects(&[openapp_geo::Rect::new(88.0, 383.0, 424.0, 6.0)]);
        }
        p.clear_active_clip(background);
        p.translate(0.0, -scene.scroll);
        let bounds: Rect<Committed> = Rect::new(88.0, 4.0 + scene.scroll, 424.0, 392.0);
        p.fill_rrect(bounds, scene.radius, &Paint::Solid(card));
        p.stroke_rrect(
            Rect::new(89.0, 5.0 + scene.scroll, 422.0, 390.0),
            (scene.radius - 1.0).max(0.0),
            &Paint::Solid(outline),
            &Stroke::default().with_width(2.0),
        );
        if hover {
            p.save();
            p.clip_rrect(bounds, scene.radius);
            p.fill_rect(
                Rect::new(88.0, 383.0 + scene.scroll, 424.0, 6.0),
                &Paint::Solid(wash),
            );
            p.restore();
        }
        p.restore();
    });
    let mut state = painter.end_test_frame_into();
    let info = skia_safe::ImageInfo::new(
        (SIZE.0 as i32, SIZE.1 as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut pixels = vec![0; SIZE.0 as usize * SIZE.1 as usize * 4];
    assert!(state.surface_mut_for_test().unwrap().read_pixels(
        &info,
        &mut pixels,
        SIZE.0 as usize * 4,
        (0, 0)
    ));
    (state, pixels)
}
fn compare(scene: Scene) -> Vec<String> {
    let reference_probe = SceneProbe::default();
    let (_, full) = frame(
        WindowPainterState::for_test_raster(SIZE),
        &reference_probe,
        scene,
        true,
        false,
    );
    let probe = SceneProbe::default();
    let (mut state, rest) = frame(
        WindowPainterState::for_test_raster(SIZE),
        &probe,
        scene,
        false,
        false,
    );
    assert!(
        rest != full,
        "{}: the row wash must visibly change the scene",
        scene.name
    );
    let mut failures = Vec::new();
    let mut first = None;
    for iteration in 0..3 {
        let (next, partial) = frame(state, &probe, scene, true, true);
        state = next;
        let changed = full
            .chunks_exact(4)
            .zip(partial.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        if changed > 0 {
            let samples: Vec<_> = full
                .chunks_exact(4)
                .zip(partial.chunks_exact(4))
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .take(8)
                .map(|(i, (a, b))| {
                    (
                        (i % SIZE.0 as usize, i / SIZE.0 as usize),
                        a.to_vec(),
                        b.to_vec(),
                    )
                })
                .collect();
            failures.push(format!(
                "{}: partial{iteration} != full, changed_pixels={changed}, samples={samples:?}",
                scene.name
            ));
        }
        if let Some(first) = &first {
            assert!(first == &partial, "{}: repeated partials drift", scene.name);
        } else {
            first = Some(partial);
        }
    }
    if !failures.is_empty() {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testkit-cluster-evidence/w702/partial-ops");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join(format!("{}-full.txt", scene.name)),
            format!("{:#?}", reference_probe.frame().operations),
        )
        .unwrap();
        std::fs::write(
            directory.join(format!("{}-partial.txt", scene.name)),
            format!("{:#?}", probe.frame().operations),
        )
        .unwrap();
    }
    failures
}
#[test]
fn rounded_card_full_and_repeated_partial_frames_have_identical_bytes() {
    let mut failures = Vec::new();
    for scene in [
        Scene {
            name: "light",
            radius: 8.0,
            scroll: 0.0,
            dark: false,
        },
        Scene {
            name: "dark",
            radius: 8.0,
            scroll: 0.0,
            dark: true,
        },
        Scene {
            name: "light-scrolled",
            radius: 8.0,
            scroll: 37.0,
            dark: false,
        },
        Scene {
            name: "dark-scrolled",
            radius: 8.0,
            scroll: 37.0,
            dark: true,
        },
    ] {
        failures.extend(compare(scene));
    }
    assert!(
        failures.is_empty(),
        "rounded scene opcode evidence is retained by case:\n{}",
        failures.join("\n")
    );
}
#[test]
fn square_card_is_a_positive_control_for_the_same_partial_protocol() {
    let failures = compare(Scene {
        name: "square",
        radius: 0.0,
        scroll: 0.0,
        dark: false,
    });
    assert!(
        failures.is_empty(),
        "square positive:\n{}",
        failures.join("\n")
    );
}

#[test]
fn each_rounded_scene_operation_is_independent_of_a_damage_clip() {
    use openapp_paint::Painter;
    let mut failures = Vec::new();
    // A test-only native clip_path bypasses the production clip recipe;
    // its RED is kept below as a backend defect control, and every actual
    // facade operation stays exact.
    for operation in [
        "card-fill",
        "rounded-stroke",
        "rounded-clip-wash",
        "path-fill",
    ] {
        let render = |partial: bool| {
            let surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
            let mut p = openapp_paint::test_support::build_test_painter(surface);
            p.clear_active_clip(Color::rgb(245, 245, 247));
            if partial {
                p.clip_to_damage_rects(&[openapp_geo::Rect::new(88.0, 383.0, 424.0, 6.0)]);
            }
            match operation {
                "card-fill" => p.fill_rrect(
                    Rect::new(88.0, 4.0, 424.0, 392.0),
                    8.0,
                    &Paint::Solid(Color::rgb(255, 255, 255)),
                ),
                "path-fill" => p.fill_path(
                    &openapp_paint::Path::rounded_rect(Rect::new(88.0, 4.0, 424.0, 392.0), 8.0),
                    &Paint::Solid(Color::rgb(255, 255, 255)),
                ),
                "rounded-stroke" => p.stroke_rrect(
                    Rect::new(89.0, 5.0, 422.0, 390.0),
                    7.0,
                    &Paint::Solid(Color::rgb(190, 190, 193)),
                    &Stroke::default().with_width(2.0),
                ),
                "rounded-clip-wash" => {
                    p.clip_rrect(Rect::new(88.0, 4.0, 424.0, 392.0), 8.0);
                    p.fill_rect(
                        Rect::new(88.0, 383.0, 424.0, 6.0),
                        &Paint::Solid(Color::rgba(0, 0, 0, 24)),
                    );
                }
                _ => unreachable!(),
            }
            let mut surface = openapp_paint::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (600, 420),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut pixels = vec![0; 600 * 420 * 4];
            assert!(surface.read_pixels(&info, &mut pixels, 2400, (0, 0)));
            pixels
        };
        let full = render(false);
        let partial = render(true);
        let mut samples = Vec::new();
        for y in 383..389 {
            for x in 88..512 {
                let index = (y * 600 + x) * 4;
                if full[index..index + 4] != partial[index..index + 4] {
                    samples.push((
                        (x, y),
                        full[index..index + 4].to_vec(),
                        partial[index..index + 4].to_vec(),
                    ));
                }
            }
        }
        if !samples.is_empty() {
            failures.push(format!(
                "{operation}: {} changed pixels, {:?}",
                samples.len(),
                &samples[..samples.len().min(8)]
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "damage-dependent operations:\n{}",
        failures.join("\n")
    );
}

#[test]
fn native_rounded_path_clipping_retains_the_measured_backend_seam_defect() {
    use openapp_paint::Painter;
    let render = |partial| {
        let surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        painter.clear_active_clip(Color::rgb(245, 245, 247));
        if partial {
            painter.clip_to_damage_rects(&[openapp_geo::Rect::new(88.0, 383.0, 424.0, 6.0)]);
        }
        let path = skia_safe::Path::rrect(
            skia_safe::RRect::new_rect_xy(
                skia_safe::Rect::from_xywh(88.0, 4.0, 424.0, 392.0),
                8.0,
                8.0,
            ),
            None,
        );
        openapp_paint::test_support::with_test_canvas(&mut painter, |canvas| {
            canvas.clip_path(&path, Some(skia_safe::ClipOp::Intersect), true);
        });
        painter.fill_rect(
            Rect::new(88.0, 383.0, 424.0, 6.0),
            &Paint::Solid(Color::rgba(0, 0, 0, 24)),
        );
        let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
        let info = skia_safe::ImageInfo::new(
            (600, 420),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0; 600 * 420 * 4];
        assert!(surface.read_pixels(&info, &mut pixels, 2400, (0, 0)));
        pixels
    };
    let full = render(false);
    let partial = render(true);
    let mut changed = Vec::new();
    for y in 383..389 {
        for x in 88..512 {
            let i = (y * 600 + x) * 4;
            if full[i..i + 4] != partial[i..i + 4] {
                changed.push((x, y));
            }
        }
    }
    assert_eq!(
        changed,
        vec![(88, 388), (511, 388)],
        "the archived native RED remains reproducible, with no comparator allowance"
    );
}
