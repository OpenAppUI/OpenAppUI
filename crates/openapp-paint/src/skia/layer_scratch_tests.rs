use super::*;

fn brute(bytes: &[u8], row_bytes: usize, within: IRect) -> Option<IRect> {
    let mut found: Option<(i32, i32, i32, i32)> = None;
    for y in within.top..within.bottom {
        for x in within.left..within.right {
            let at = y as usize * row_bytes + x as usize * 4;
            if bytes[at..at + 4] != [0, 0, 0, 0] {
                let f = found.get_or_insert((x, y, x + 1, y + 1));
                *f = (f.0.min(x), f.1.min(y), f.2.max(x + 1), f.3.max(y + 1));
            }
        }
    }
    found.map(|(l, t, r, b)| IRect::new(l, t, r, b))
}

/// The scan equals the per-pixel definition for scattered ink, single
/// channels, row padding, sub-windows and ink outside the window.
#[test]
fn ink_bounds_equals_the_per_pixel_definition() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut cases = 0;
    for (w, h, pad) in [
        (1usize, 1usize, 0usize),
        (7, 5, 0),
        (37, 23, 12),
        (150, 9, 4),
        (64, 64, 0),
    ] {
        let row_bytes = w * 4 + pad;
        for dots in [0usize, 1, 2, 5, 40] {
            for _ in 0..40 {
                let mut bytes = vec![0u8; row_bytes * h];
                for _ in 0..dots {
                    let (x, y) = (next(w as u64) as usize, next(h as u64) as usize);
                    // One nonzero channel is ink (premultiplied alpha may be
                    // the only one).
                    bytes[y * row_bytes + x * 4 + next(4) as usize] = 1 + next(255) as u8;
                }
                let l = next(w as u64) as i32;
                let t = next(h as u64) as i32;
                let r = l + 1 + next((w as i32 - l) as u64) as i32;
                let b = t + 1 + next((h as i32 - t) as u64) as i32;
                for within in [IRect::from_wh(w as i32, h as i32), IRect::new(l, t, r, b)] {
                    assert_eq!(
                        ink_bounds(&bytes, row_bytes, within),
                        brute(&bytes, row_bytes, within),
                        "{w}x{h} pad={pad} dots={dots} within={within:?}"
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 5 * 5 * 40 * 2);
}

#[test]
fn ink_bounds_rejects_windows_outside_the_store() {
    let bytes = vec![255u8; 4 * 4 * 4];
    assert_eq!(ink_bounds(&bytes, 16, IRect::new(0, 0, 0, 4)), None);
    assert_eq!(ink_bounds(&bytes, 16, IRect::new(-1, 0, 4, 4)), None);
    assert_eq!(ink_bounds(&bytes, 16, IRect::new(0, 0, 5, 4)), None);
    assert_eq!(ink_bounds(&bytes, 16, IRect::new(0, 0, 4, 5)), None);
    assert_eq!(
        ink_bounds(&bytes, 16, IRect::new(1, 1, 3, 4)),
        Some(IRect::new(1, 1, 3, 4))
    );
}

use crate::skia::painter::SkiaTarget;
use crate::{Color, Paint, Painter};
use openapp_geo::space::{Committed, Rect as SpaceRect};

const SIZE: (u32, u32) = (640, 480);

fn rect(x: f32, y: f32, w: f32, h: f32) -> SpaceRect<Committed> {
    SpaceRect::new(x, y, w, h)
}

/// A frame with nested and sibling opacity layers under a rounded clip and a
/// transform; `shift` moves the content between frames.
fn scene(p: &mut crate::SkiaPainter, shift: f32) {
    p.save();
    p.clip_rrect(rect(30.0, 20.0, 560.0, 420.0), 22.0);
    p.fill_rect(
        rect(0.0, 0.0, 640.0, 480.0),
        &Paint::Solid(Color::rgb(240, 236, 228)),
    );
    p.translate(3.5 + shift, 2.25);
    p.push_layer(0.42);
    p.fill_rrect(
        rect(60.0, 50.0, 220.0, 140.0),
        14.0,
        &Paint::Solid(Color::rgb(21, 100, 201)),
    );
    p.fill_rect(
        rect(180.0, 120.0, 260.0, 90.0),
        &Paint::Solid(Color::rgba(220, 40, 30, 150)),
    );
    p.save();
    p.clip_rect(rect(200.0, 100.0, 300.0, 300.0));
    p.push_layer(0.7);
    p.fill_rrect(
        rect(150.0 - shift, 150.0, 300.0, 200.0),
        30.0,
        &Paint::Solid(Color::rgba(10, 160, 90, 200)),
    );
    p.pop_layer();
    p.restore();
    p.pop_layer();
    // A sibling whose content is clipped away entirely, then one with ink.
    p.save();
    p.clip_rect(rect(-500.0, -500.0, 10.0, 10.0));
    p.push_layer(0.1);
    p.fill_rect(
        rect(0.0, 0.0, 640.0, 480.0),
        &Paint::Solid(Color::rgb(0, 0, 0)),
    );
    p.pop_layer();
    p.restore();
    p.push_layer(0.9);
    p.fill_rrect(
        rect(400.0, 300.0 + shift, 150.0, 100.0),
        9.0,
        &Paint::Solid(Color::rgb(90, 20, 140)),
    );
    p.fill_rrect(
        rect(380.0, 330.0, 60.0, 100.0),
        9.0,
        &Paint::Solid(Color::rgba(250, 200, 20, 128)),
    );
    p.pop_layer();
    p.restore();
}

fn frames(reference: bool, shifts: &[f32]) -> (Vec<u8>, usize) {
    frames_of(scene, 1.0, reference, shifts)
}

fn frames_of(
    scene: fn(&mut crate::SkiaPainter, f32),
    scale: f32,
    reference: bool,
    shifts: &[f32],
) -> (Vec<u8>, usize) {
    let mut state = crate::WindowPainterState::for_test_raster(SIZE);
    let mut pooled = 0;
    let mut out = Vec::new();
    for (i, &shift) in shifts.iter().enumerate() {
        let mut p =
            crate::SkiaPainter::begin_test_frame_into(state, SIZE, scale, Color::rgb(12, 23, 34));
        SkiaTarget::draw_parts(&mut p)
            .rounded_coverage
            .layer_scratch
            .reference = reference;
        scene(&mut p, shift);
        pooled = SkiaTarget::draw_parts(&mut p)
            .rounded_coverage
            .layer_scratch
            .pooled();
        if i + 1 == shifts.len() {
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (SIZE.0 as i32, SIZE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            out = vec![0; (SIZE.0 * SIZE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, SIZE.0 as usize * 4, (0, 0)));
            break;
        }
        state = p.end_test_frame_into();
    }
    (out, pooled)
}

/// Pooled surfaces and ink-bounded composition produce the bytes of the
/// whole-window route, on a first frame and after the content moved (a
/// reused surface carries nothing over).
#[test]
fn pooled_layers_equal_whole_window_layers_across_frames() {
    for shifts in [&[0.0f32][..], &[0.0, 37.0], &[37.0, 0.0, -12.5]] {
        let (expected, unpooled) = frames(true, shifts);
        let (actual, pooled) = frames(false, shifts);
        assert_eq!(unpooled, 0, "the oracle never pools");
        assert!(pooled > 0, "finished layers return to the pool");
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "shifts={shifts:?}");
        assert!(
            expected.chunks_exact(4).any(|px| px != [12, 23, 34, 255]),
            "the scene draws"
        );
    }
}

/// A frame without layers releases the pool.
#[test]
fn a_frame_without_layers_releases_the_pool() {
    let state = crate::WindowPainterState::for_test_raster(SIZE);
    let mut p = crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgb(1, 2, 3));
    scene(&mut p, 0.0);
    let state = p.end_test_frame_into();
    let mut p = crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgb(1, 2, 3));
    assert!(
        SkiaTarget::draw_parts(&mut p)
            .rounded_coverage
            .layer_scratch
            .pooled()
            > 0,
        "kept for the next frame"
    );
    let state = p.end_test_frame_into();
    let mut p = crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgb(1, 2, 3));
    assert_eq!(
        SkiaTarget::draw_parts(&mut p)
            .rounded_coverage
            .layer_scratch
            .pooled(),
        0
    );
    drop(p);
}

use crate::{LinearGradient, Shadow, Stroke};
use openapp_geo::space::Point;

/// Small layers at positions off every grid, holding the kinds of drawing
/// whose result depends on where a pixel is: a gradient, a shadow, strokes,
/// rounded corners, a nested layer and a layer wider than its clip.
fn placed_scene(p: &mut crate::SkiaPainter, shift: f32) {
    p.fill_rect(
        rect(0.0, 0.0, 640.0, 480.0),
        &Paint::Solid(Color::rgb(238, 240, 244)),
    );
    let gradient = |x: f32, y: f32, w: f32| {
        Paint::LinearGradient(LinearGradient {
            start: Point::new(x, y),
            end: Point::new(x + w, y + 40.0),
            stops: vec![
                (0.0, Color::rgb(250, 252, 255)),
                (1.0, Color::rgb(236, 239, 247)),
            ],
        })
    };
    for (i, (x, y)) in [
        (13.0f32, 9.0f32),
        (131.5, 77.25),
        (201.0, 143.0),
        (57.75, 181.5),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = (x + shift, y + shift * 0.5);
        p.save();
        p.clip_rect(rect(x - 6.0, y - 6.0, 96.0 + i as f32 * 31.0, 70.0));
        p.push_layer(0.38 + i as f32 * 0.15);
        p.draw_shadow(
            &crate::Path::rounded_rect(rect(x, y, 72.0, 44.0), 7.0),
            &Shadow::new(Point::new(0.0, 2.0), 5.0, Color::rgba(0, 0, 0, 90)),
        );
        p.fill_rrect(rect(x, y, 72.0, 44.0), 7.0, &gradient(x, y, 72.0));
        p.stroke_rrect(
            rect(x + 0.5, y + 0.5, 71.0, 43.0),
            6.5,
            &Paint::Solid(Color::rgba(20, 40, 90, 170)),
            &Stroke::default(),
        );
        p.save();
        p.clip_rrect(rect(x + 10.0, y + 8.0, 40.0, 30.0), 5.0);
        p.push_layer(0.6);
        p.fill_rect(rect(x, y, 200.0, 200.0), &gradient(x + 3.0, y - 2.0, 30.0));
        p.fill_rrect(
            rect(x + 14.0, y + 12.0, 21.0, 13.0),
            4.0,
            &Paint::Solid(Color::rgba(200, 30, 60, 140)),
        );
        p.pop_layer();
        p.restore();
        p.pop_layer();
        p.restore();
    }
}

/// A layer whose backing covers only its clip produces the bytes of the
/// whole-window route, at whole and fractional scales and wherever the clip
/// lands.
#[test]
fn clip_sized_layers_equal_whole_window_layers() {
    for scale in [1.0f32, 2.0, 1.5] {
        for shifts in [&[0.0f32][..], &[3.0], &[0.0, 16.5], &[7.25, 0.0, 41.0]] {
            let (expected, _) = frames_of(placed_scene, scale, true, shifts);
            let (actual, _) = frames_of(placed_scene, scale, false, shifts);
            let differing = expected
                .chunks_exact(4)
                .zip(actual.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differing, 0, "scale={scale} shifts={shifts:?}");
            assert!(
                expected
                    .chunks_exact(4)
                    .any(|px| px != [238, 240, 244, 255]),
                "the scene draws"
            );
        }
    }
}

/// A small layer takes a small backing: what the pool holds afterwards is a
/// fraction of one window-sized buffer.
#[test]
fn a_small_layer_does_not_take_a_window_sized_backing() {
    let (_, pooled) = frames_of(placed_scene, 1.0, false, &[0.0]);
    assert!(pooled > 0);
    let state = crate::WindowPainterState::for_test_raster(SIZE);
    let mut p = crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgb(1, 2, 3));
    placed_scene(&mut p, 0.0);
    let bytes = SkiaTarget::draw_parts(&mut p)
        .rounded_coverage
        .layer_scratch
        .pooled_bytes();
    drop(p);
    let window = (SIZE.0 * SIZE.1 * 4) as usize;
    assert!(
        bytes > 0 && bytes * 2 < window,
        "pooled {bytes} bytes for layers of about 100 by 70 pixels; a window is {window}"
    );
}

#[test]
fn backing_covers_the_clip_on_its_grids() {
    let parent = (2560, 1600);
    for confined in [
        IRect::new(0, 0, 1, 1),
        IRect::new(15, 17, 16, 18),
        IRect::new(301, 77, 517, 203),
        IRect::new(2500, 1500, 2560, 1600),
        IRect::new(16, 32, 80, 96),
    ] {
        let ((x, y), (w, h)) = backing(confined, parent);
        assert_eq!(
            (x % 16, y % 16, w % 64, h % 64),
            (0, 0, 0, 0),
            "{confined:?}"
        );
        assert!(x <= confined.left && y <= confined.top, "{confined:?}");
        assert!(
            x + w >= confined.right && y + h >= confined.bottom,
            "{confined:?}"
        );
        assert!(
            confined.left - x < 16 && confined.top - y < 16,
            "{confined:?}"
        );
        assert!(x + w - confined.right < 64 + 16, "{confined:?}");
    }
    // Most of the parent: the parent itself, as before.
    assert_eq!(
        backing(IRect::new(10, 10, 2500, 1500), parent),
        ((0, 0), parent)
    );
    assert_eq!(
        backing(IRect::new(0, 0, 2560, 1600), parent),
        ((0, 0), parent)
    );
}
