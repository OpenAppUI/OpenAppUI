//! P3.9 PLAN §8.4 boundary test #7 —
//! `damage_skia_multi_clip_path_visually_identical_to_single_rect_path`
//!
//! Byte-equality pin for the Skia multi-clip path: a scene rendered
//! under a single bounding-union clip rect produces a byte-equal pixel
//! buffer compared to the same scene rendered under N disjoint clip
//! rects (one SkPath with N `add_rect` calls).
//!
//! Scene: fill red background; draw a blue 200×200 rect at (100, 100);
//! draw a green 200×200 rect at (500, 500).
//!
//! Path A: a single SkPath with one rect at (100, 100, 700×700) — the
//!     bounding union of the two colored rects.
//! Path B: a single SkPath with two disjoint rects — (100, 100, 200×200)
//!     and (500, 500, 200×200) — covering just the colored rects.
//!
//! Both paths invoke `Painter::clip_to_damage_rects(...)` then paint
//! the same scene. Pixel buffer A must equal pixel buffer B byte-for-
//! byte for the load-bearing pixels (the two colored rects); the gap
//! pixels between the rects in path B fall outside the clip and are
//! NOT painted, so their value depends on the canvas pre-fill — we
//! pre-fill with red on both paths to match.
//!
//! Mutation-resistance witness — reverting any of:
//!   1. `ClipOp::Intersect` → `ClipOp::Replace` in
//!      `SkiaPainter::clip_to_damage_rects`: the baseline canvas-
//!      bounds clip is discarded; if the test draws outside the
//!      surface bounds in any prior step, leakage divergence appears.
//!   2. Drop the save/restore pairing around `clip_to_damage_rects`:
//!      the clip leaks into subsequent paint calls; not directly
//!      visible in this single-paint-pass test, but pairs with the
//!      cross-frame SA48 entry-state regression.
//!   3. Single-rect path with the bounding union is the reference —
//!      mutating the multi-rect path to also use the bounding union
//!      would silently make the test pass (fake coverage). The test
//!      asserts on PRODUCTION `clip_to_damage_rects` output.

use openapp_geo::{Rect, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

const W: i32 = 800;
const H: i32 = 800;

/// Render the scene with the given damage-rect set. Returns the
/// surface's pixel buffer as RGBA8 bytes (canonical layout matching
/// the golden-image harness).
fn render(damage_rects: &[Rect]) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);

    // Pre-fill RED everywhere so post-clip "gap pixels" between the
    // disjoint regions in path B inherit the same color as path A's
    // bounding union (which spans those gaps and would be filled red
    // too). Without this pre-fill, path A's bounding-union region
    // is painted red where path B's disjoint regions don't reach,
    // causing a visible divergence that's a known-good behavior,
    // NOT a multi-clip bug.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: W as f32,
                height: H as f32,
            },
        },
        &Paint::Solid(Color::rgb(0xFF, 0x00, 0x00)),
    );

    // Apply the multi-clip.
    painter.save();
    painter.clip_to_damage_rects(damage_rects);

    // Draw the two colored rects. The clip restricts emissions to
    // the damage region; in path A the bounding union covers both;
    // in path B the disjoint rects cover only the colored rects.
    painter.fill_rect(
        openapp_geo::space::Rect::new(100.0, 100.0, 200.0, 200.0),
        &Paint::Solid(Color::rgb(0x00, 0x00, 0xFF)),
    );
    painter.fill_rect(
        openapp_geo::space::Rect::new(500.0, 500.0, 200.0, 200.0),
        &Paint::Solid(Color::rgb(0x00, 0xFF, 0x00)),
    );

    painter.restore();

    // Read back the surface pixels as RGBA8 (canonical golden
    // layout matching `non_clear_pixel_count_for_test`).
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback must succeed");
    rgba
}

/// Render the scene with the given damage-rect set AND draw a large
/// black rect that spans the gap. This is the discriminating variant
/// — it exercises the case where the clip's shape (bounding-union vs
/// disjoint) determines whether the gap pixels get painted black.
fn render_with_gap_paint(damage_rects: &[Rect]) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);

    // Pre-fill RED everywhere.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: W as f32,
                height: H as f32,
            },
        },
        &Paint::Solid(Color::rgb(0xFF, 0x00, 0x00)),
    );

    painter.save();
    painter.clip_to_damage_rects(damage_rects);

    // Draw a BIG black rect that spans the entire bounding-union
    // area (covering both colored rect positions AND the gap
    // between them). The clip's shape decides what pixels actually
    // get painted black:
    //   - Bounding-union clip: black fills the entire bounding rect
    //     INCLUDING the gap between the colored rects.
    //   - Disjoint multi-rect clip: black fills only the two disjoint
    //     rect areas; the gap stays red.
    painter.fill_rect(
        openapp_geo::space::Rect::new(100.0, 100.0, 600.0, 600.0),
        &Paint::Solid(Color::rgb(0x00, 0x00, 0x00)),
    );

    painter.restore();

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback must succeed");
    rgba
}

/// Read pixel (x, y) from an RGBA8 buffer in canonical layout.
fn pixel(buf: &[u8], x: usize, y: usize) -> (u8, u8, u8, u8) {
    let off = (y * (W as usize) + x) * 4;
    (buf[off], buf[off + 1], buf[off + 2], buf[off + 3])
}

#[test]
fn damage_skia_multi_clip_path_visually_identical_to_single_rect_path() {
    // Path A — single bounding-union rect covering both colored rects.
    let path_a = vec![Rect::new(100.0, 100.0, 600.0, 600.0)];

    // Path B — two disjoint rects covering just the colored rects.
    let path_b = vec![
        Rect::new(100.0, 100.0, 200.0, 200.0),
        Rect::new(500.0, 500.0, 200.0, 200.0),
    ];

    let buf_a = render(&path_a);
    let buf_b = render(&path_b);

    // First load-bearing assertion: when the painter draws only at
    // the (100,100,200,200) and (500,500,200,200) positions — i.e.,
    // inside BOTH path A's bounding union AND path B's disjoint
    // rects — the painted pixels are byte-equal regardless of clip
    // shape. The gap pixels (inside bbox, outside disjoint rects)
    // are RED in both paths because neither path paints there.
    assert_eq!(
        buf_a.len(),
        buf_b.len(),
        "pixel buffers must have identical size"
    );
    assert!(
        buf_a == buf_b,
        "Path A (single bounding union clip) vs Path B (two disjoint \
         clips) pixel buffers differ — the multi-clip path is not \
         behaviorally equivalent to a single-clip path covering the \
         same union when paint reaches identical positions in both."
    );

    // Second load-bearing assertion (the DISCRIMINATING test): when
    // the painter draws over the GAP between the colored rects, the
    // clip's shape decides whether the gap pixels get painted.
    // - Bounding-union clip A: the gap is INSIDE the clip → painted
    //   black.
    // - Disjoint multi-rect clip B: the gap is OUTSIDE the clip →
    //   stays red.
    // This is the production seam: a multi-clip that secretly used
    // the bounding union would behave like clip A; a correct
    // disjoint multi-clip behaves like clip B.
    let buf_a_gap = render_with_gap_paint(&path_a);
    let buf_b_gap = render_with_gap_paint(&path_b);
    // Gap centroid: (400, 400) — inside path A's bbox, outside
    // path B's disjoint rects.
    let (a_r, _a_g, _a_b, _a_a) = pixel(&buf_a_gap, 400, 400);
    let (b_r, _b_g, _b_b, _b_a) = pixel(&buf_b_gap, 400, 400);
    assert_ne!(
        a_r, b_r,
        "Path A (bounding-union clip) and Path B (disjoint multi-rect \
         clip) MUST produce different gap pixels — the disjoint clip's \
         shape excludes the gap area from paint. If equal, the multi- \
         clip path collapsed to a bounding union, which is the \
         documented `coalesce-to-single-rect` mutation that would \
         silently defeat partial repaint."
    );
    // Stronger: gap centroid in path A should be BLACK (painted),
    // in path B should be RED (gap retained).
    assert!(
        a_r < 50,
        "Path A gap centroid should be BLACK (red channel ~ 0), got R={}",
        a_r
    );
    assert!(
        b_r > 200,
        "Path B gap centroid should be RED (red channel ~ 255), got R={}",
        b_r
    );
}

/// Alpha rounded-rect coverage must not vary with the damage clip's region
/// topology. The existing rectangles-only control cannot detect this path.
#[test]
fn translucent_scroll_capsules_are_byte_identical_under_full_and_l_shaped_clips() {
    fn capsules(partial: bool, thumb_height: f32, foreground: u8) -> Vec<u8> {
        let info = ImageInfo::new_n32_premul((900, 600), None);
        let surface = surfaces::raster(&info, None, None).unwrap();
        let mut painter = build_test_painter(surface);
        let canvas = openapp_geo::space::Rect::new(0.0, 0.0, 900.0, 600.0);
        painter.fill_rect(canvas, &Paint::Solid(Color::rgb(255, 255, 255)));
        painter.save();
        if partial {
            painter.clip_to_damage_rects(&[
                Rect::new(0.0, 369.5, 900.0, 230.5),
                Rect::new(887.0, 0.0, 13.0, 369.5),
            ]);
        } else {
            painter.clip_to_damage_rects(&[Rect::new(0.0, 0.0, 900.0, 600.0)]);
        }
        painter.fill_rect(canvas, &Paint::Solid(Color::rgb(255, 255, 255)));
        painter.fill_rrect(
            openapp_geo::space::Rect::new(888.0, 0.0, 12.0, 600.0),
            6.0,
            &Paint::Solid(Color::rgba(foreground, foreground, foreground, 0x0f)),
        );
        painter.fill_rrect(
            openapp_geo::space::Rect::new(888.0, 0.0, 12.0, thumb_height),
            6.0,
            &Paint::Solid(Color::rgba(foreground, foreground, foreground, 0x78)),
        );
        painter.restore();
        let mut surface = drain_test_painter(painter).unwrap();
        let info = ImageInfo::new((900, 600), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut rgba = vec![0; 900 * 600 * 4];
        assert!(surface.read_pixels(&info, &mut rgba, 900 * 4, (0, 0)));
        rgba
    }
    let mut failures = Vec::new();
    for foreground in [0, 20, 32] {
        for (case, height) in [376.76608, 355.02957, 361.99094].into_iter().enumerate() {
            let full = capsules(false, height, foreground);
            let partial = capsules(true, height, foreground);
            if let Some(directory) = std::env::var_os("OPENAPP_RECONCILE_CAPSULE_CAPTURE_DIR") {
                let directory = std::path::PathBuf::from(directory);
                std::fs::create_dir_all(&directory).unwrap();
                std::io::Write::write_all(
                    &mut std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(directory.join(format!("fg{foreground}-h{case}-full-900x600.rgba")))
                        .unwrap(),
                    &full,
                )
                .unwrap();
                std::io::Write::write_all(
                    &mut std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(
                            directory.join(format!("fg{foreground}-h{case}-partial-900x600.rgba")),
                        )
                        .unwrap(),
                    &partial,
                )
                .unwrap();
            }
            let deltas: Vec<_> = full
                .chunks_exact(4)
                .zip(partial.chunks_exact(4))
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(pixel, (a, b))| (pixel % 900, pixel / 900, a.to_vec(), b.to_vec()))
                .collect();
            if !deltas.is_empty() {
                failures.push(format!(
                    "fg={foreground}, height={height}, differences={deltas:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "same capsules under different exact clips: {failures:?}"
    );
}

#[test]
fn rounded_clip_normalization_preserves_transforms_partial_clipping_and_caller_state() {
    fn scene(transform: openapp_geo::Affine, partial: bool, cut_shape: bool) -> Vec<u8> {
        let info = ImageInfo::new_n32_premul((200, 200), None);
        let mut painter = build_test_painter(surfaces::raster(&info, None, None).unwrap());
        painter.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        painter.save();
        if partial {
            let left = if cut_shape { 105.0 } else { 70.0 };
            painter.clip_to_damage_rects(&[
                Rect::new(left, 0.0, 200.0 - left, 200.0),
                Rect::new(0.0, 160.0, left, 40.0),
            ]);
        }
        painter.concat(transform);
        painter.fill_rrect(
            openapp_geo::space::Rect::new(0.0, 0.0, 40.0, 70.0),
            6.0,
            &Paint::Solid(Color::rgba(0, 0, 0, 120)),
        );
        // This marker lies outside the capsule footprint. It proves the
        // temporary clip and CTM are restored before the next draw.
        painter.fill_rect(
            openapp_geo::space::Rect::new(0.0, 100.0, 8.0, 8.0),
            &Paint::Solid(Color::rgb(255, 0, 0)),
        );
        painter.restore();
        painter.fill_rect(
            openapp_geo::space::Rect::new(2.0, 2.0, 5.0, 5.0),
            &Paint::Solid(Color::rgb(0, 0, 255)),
        );
        let mut surface = drain_test_painter(painter).unwrap();
        let mut rgba = vec![0; 200 * 200 * 4];
        assert!(surface.read_pixels(
            &ImageInfo::new((200, 200), ColorType::RGBA8888, AlphaType::Premul, None),
            &mut rgba,
            800,
            (0, 0)
        ));
        rgba
    }
    for transform in [
        openapp_geo::Affine::translate(90.25, 20.5).compose(openapp_geo::Affine::scale(1.25, 0.75)),
        openapp_geo::Affine::translate(110.25, 20.5).compose(openapp_geo::Affine::rotate(0.2)),
    ] {
        let full = scene(transform, false, false);
        let clipped = scene(transform, true, false);
        assert_eq!(
            full, clipped,
            "wholly covered transformed capsule and following draws stay exact"
        );
        let cut = scene(transform, true, true);
        assert!(
            cut.chunks_exact(4)
                .any(|p| p != [255, 255, 255, 255] && p != [0, 0, 255, 255]),
            "partly visible shape still draws"
        );
        for y in 0..160 {
            for x in 0..105 {
                if (2..7).contains(&x) && (2..7).contains(&y) {
                    continue;
                }
                let i = (y * 200 + x) * 4;
                assert_eq!(
                    &cut[i..i + 4],
                    &[255, 255, 255, 255],
                    "existing complex clip cannot widen at {x},{y}"
                );
            }
        }
        assert_eq!(
            &cut[(3 * 200 + 3) * 4..(3 * 200 + 3) * 4 + 4],
            &[0, 0, 255, 255],
            "outer caller clip and transform restore"
        );
    }
}
