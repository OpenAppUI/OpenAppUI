#![cfg(test)]
use super::*;
use crate::Color;
use openapp_geo::space::{Committed, Rect as GeometryRect};
use skia_safe::Surface;
fn surface() -> Surface {
    skia_safe::surfaces::raster_n32_premul((800, 600)).unwrap()
}
fn bytes(surface: &mut Surface) -> Vec<u8> {
    let info = ImageInfo::new(
        (800, 600),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut out = vec![0; 800 * 600 * 4];
    assert!(surface.read_pixels(&info, &mut out, 800 * 4, (0, 0)));
    out
}
fn draw(
    cache: &mut RoundedCoverage,
    geometry: GeometryRect<Committed>,
    matrix: Matrix,
    paint: &Paint,
    stroke: &Stroke,
) -> Vec<u8> {
    let mut target = surface();
    target.canvas().clear(skia_safe::Color::TRANSPARENT);
    target.canvas().set_matrix(&matrix.into());
    cache.draw(
        target.canvas(),
        geometry,
        29.0,
        paint,
        stroke,
        (
            &mut crate::GradientCache::new(4),
            &mut crate::EffectCache::new(4),
        ),
    );
    bytes(&mut target)
}
fn geometry() -> GeometryRect<Committed> {
    GeometryRect::new(70.25, 45.5, 340.0, 270.0)
}
fn material() -> Paint {
    Paint::Solid(Color::rgba(0, 105, 219, 173))
}
#[test]
fn cold_warm_evicted_and_other_window_outputs_are_exact() {
    let mut cache = RoundedCoverage::with_budget(POOL_BYTES + 8192 + 4 * ENTRY_BYTES);
    let g = geometry();
    let a = draw(
        &mut cache,
        g,
        Matrix::new_identity(),
        &material(),
        &Stroke::default(),
    );
    let misses = cache.misses;
    assert!(misses > 0);
    let warm = draw(
        &mut cache,
        g,
        Matrix::new_identity(),
        &material(),
        &Stroke::default(),
    );
    assert!(a == warm);
    assert_eq!(cache.misses, misses, "warm coverage must hit");
    // Small shapes are charged far less than a dense tile: enough of them
    // to push the first shape out.
    for i in 0..600 {
        draw(
            &mut cache,
            GeometryRect::new(g.origin.x, g.origin.y, 10.0 + i as f32 * 0.5, 12.0),
            Matrix::new_identity(),
            &material(),
            &Stroke::default(),
        );
    }
    let before = cache.misses;
    let evicted = draw(
        &mut cache,
        g,
        Matrix::new_identity(),
        &material(),
        &Stroke::default(),
    );
    assert!(cache.misses > before, "eviction must actually occur");
    assert!(a == evicted, "history cannot change coverage");
    let mut other = RoundedCoverage::new();
    let other_pixels = draw(
        &mut other,
        g,
        Matrix::new_identity(),
        &material(),
        &Stroke::default(),
    );
    assert!(a == other_pixels);
    assert!(
        other.misses > 0,
        "windows do not borrow one another's tiles"
    );
}
#[test]
fn only_recipe_linear_transform_and_fractional_phase_invalidate_coverage() {
    let mut cache = RoundedCoverage::new();
    let g = GeometryRect::new(10.25, 10.5, 20.0, 20.0);
    draw(
        &mut cache,
        g,
        Matrix::new_identity(),
        &material(),
        &Stroke::default(),
    );
    let cold = cache.misses;
    let cold_tiles = cache.tile_bytes_for_test();
    draw(
        &mut cache,
        g,
        Matrix::translate((150.0, 110.0)),
        &Paint::Solid(Color::rgb(255, 0, 0)),
        &Stroke::default(),
    );
    assert_eq!(
        cold, cache.misses,
        "integer placement and material are composition only"
    );
    let mut target = surface();
    target
        .canvas()
        .clip_rect(Rect::from_xywh(11.0, 12.0, 9.0, 8.0), None, Some(false));
    cache.draw(
        target.canvas(),
        g,
        29.0,
        &material(),
        &Stroke::default(),
        (
            &mut crate::GradientCache::new(4),
            &mut crate::EffectCache::new(4),
        ),
    );
    assert_eq!(
        cold, cache.misses,
        "receiving clip never enters coverage identity"
    );
    assert!(
        cold_tiles == cache.tile_bytes_for_test(),
        "placement, material and receiving clip cannot mutate cached coverage bytes"
    );
    for (matrix, stroke) in [
        (Matrix::translate((0.125, 0.0)), Stroke::default()),
        (Matrix::scale((1.25, 1.0)), Stroke::default()),
        (
            Matrix::new_identity(),
            Stroke {
                width: 2.0,
                ..Default::default()
            },
        ),
        (
            Matrix::new_identity(),
            Stroke {
                cap: StrokeCap::Round,
                ..Default::default()
            },
        ),
        (
            Matrix::new_identity(),
            Stroke {
                join: StrokeJoin::Round,
                ..Default::default()
            },
        ),
    ] {
        let before = cache.misses;
        draw(&mut cache, g, matrix, &material(), &stroke);
        assert!(cache.misses > before, "changed recipe must rasterize");
    }
}
#[test]
fn oversized_shapes_and_eviction_stay_inside_the_single_byte_budget() {
    let budget = POOL_BYTES + 8192 + 2 * ENTRY_BYTES;
    let mut cache = RoundedCoverage::with_budget(budget);
    for i in 0..64 {
        let g = GeometryRect::new(-i as f32, 0.0, 1_000_000.0, 1_000_000.0);
        draw(
            &mut cache,
            g,
            Matrix::new_identity(),
            &material(),
            &Stroke::default(),
        );
        assert!(cache.owned_bytes() <= budget);
        assert_eq!(
            cache.tile_bytes,
            cache.tiles.values().map(|tile| tile.bytes).sum::<usize>(),
            "the running total is the sum of the cached entries"
        );
        assert!(cache.tiles.len() * ENTRY_FIXED <= budget);
    }
    assert_eq!(cache.pixels.len(), TILE_BYTES);
    assert!(
        cache.misses > 0,
        "large visible sections must use the same bounded tile pool"
    );
}
// One bounded, fully-contained coverage canvas. The fixture explicitly
// declares the approved canonical linear/phase recipe and whole placement;
// no cache key, tile raster or implementation normalization is reused here.
struct CanonicalReference {
    matrix: Matrix,
    integer: (f32, f32),
    left: (f32, f32),
}
fn reference(
    g: GeometryRect<Committed>,
    original: Matrix,
    recipe: &CanonicalReference,
    paint: &Paint,
    stroke: &Stroke,
) -> Vec<u8> {
    let info = ImageInfo::new(
        (1024, 1024),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut coverage_pixels = vec![0; 1024 * 1024];
    let mut values = [0.0; 9];
    recipe.matrix.get_9(&mut values);
    let (a, b, c, d) = (
        f64::from(values[0]),
        f64::from(values[1]),
        f64::from(values[3]),
        f64::from(values[4]),
    );
    let determinant = a * d - b * c;
    let sign = if determinant < 0.0 { -1.0 } else { 1.0 };
    let magnitude = determinant.abs();
    let adj = [d * sign, -b * sign, -c * sign, a * sign];
    let reach = 0.5 * (adj[0].hypot(adj[2]) + adj[1].hypot(adj[3]));
    // Independent signed-distance reference in homogeneous coordinates;
    // exact edge ties never divide through a rounded inverse coefficient.
    let independent = AreaRecipe {
        inverse: [
            adj[0],
            adj[1],
            f64::from(values[2]),
            adj[2],
            adj[3],
            f64::from(values[5]),
        ],
        width: f64::from(g.size.width) * magnitude,
        height: f64::from(g.size.height) * magnitude,
        radius: 29.0 * magnitude,
        half_width: f64::from(stroke.width) * 0.5 * magnitude,
        reach,
    };
    for y in 0..1024 {
        for x in 0..1024 {
            coverage_pixels[y * 1024 + x] = independent.pixel(
                x as i32 + recipe.left.0 as i32 - 1,
                y as i32 + recipe.left.1 as i32 - 1,
            );
        }
    }
    let mask = skia_safe::images::raster_from_data(
        &info,
        skia_safe::Data::new_copy(&coverage_pixels),
        1024,
    )
    .unwrap();
    let mut target = surface();
    target.canvas().clear(skia_safe::Color::TRANSPARENT);
    let placement = (
        recipe.integer.0 + recipe.left.0 - 1.0,
        recipe.integer.1 + recipe.left.1 - 1.0,
    );
    // Coverage stays independent; both routes use the one declared
    // normalized material recipe. Its placement/ramp controls are separate
    // from this tile-versus-single-mask assertion.
    let mut tint = paint_convert::normalized_stroke_paint(
        paint,
        stroke,
        &mut crate::GradientCache::new(4),
        &original,
        &mut crate::EffectCache::new(4),
    );
    tint.set_style(skia_safe::paint::Style::Fill);
    tint.set_path_effect(None);
    if let Some(shader) = tint.shader() {
        let mut mapping = original;
        mapping.post_translate((-placement.0, -placement.1));
        tint.set_shader(shader.with_local_matrix(&mapping));
    }
    target.canvas().draw_image(mask, placement, Some(&tint));
    bytes(&mut target)
}
#[test]
fn tile_seams_and_material_mapping_match_independent_single_canvas_coverage() {
    let g = geometry();
    let gradient = Paint::LinearGradient(crate::LinearGradient {
        start: openapp_geo::space::Point::new(g.origin.x, g.origin.y),
        end: openapp_geo::space::Point::new(g.origin.x + g.size.width, g.origin.y + g.size.height),
        stops: vec![
            (0.0, Color::rgba(255, 0, 0, 190)),
            (1.0, Color::rgba(0, 0, 255, 120)),
        ],
    });
    let mut failures = Vec::new();
    for (name, matrix, recipe) in [
        (
            "identity",
            Matrix::new_identity(),
            CanonicalReference {
                matrix: Matrix::translate((0.25, 0.5)),
                integer: (70.0, 45.0),
                left: (-3.0, -3.0),
            },
        ),
        (
            "scale",
            Matrix::scale((1.25, 1.25)),
            CanonicalReference {
                matrix: Matrix::new_all(1.25, 0.0, 0.8125, 0.0, 1.25, 0.875, 0.0, 0.0, 1.0),
                integer: (87.0, 56.0),
                left: (-3.0, -3.0),
            },
        ),
        (
            "shear",
            Matrix::new_all(1.0, 0.125, 0.0, 0.125, 1.0, 0.0, 0.0, 0.0, 1.0),
            CanonicalReference {
                matrix: Matrix::new_all(1.0, 0.125, 0.9375, 0.125, 1.0, 0.28125, 0.0, 0.0, 1.0),
                integer: (75.0, 54.0),
                left: (-3.0, -3.0),
            },
        ),
        (
            "reflection",
            Matrix::new_all(-1.0, 0.0, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
            CanonicalReference {
                matrix: Matrix::new_all(-1.0, 0.0, 0.75, 0.0, 1.0, 0.5, 0.0, 0.0, 1.0),
                integer: (629.0, 45.0),
                left: (-343.0, -3.0),
            },
        ),
    ] {
        for paint in [&material(), &gradient] {
            let mut cache = RoundedCoverage::new();
            let expected = reference(g, matrix, &recipe, paint, &Stroke::default());
            let actual = draw(&mut cache, g, matrix, paint, &Stroke::default());
            assert!(
                actual.chunks_exact(4).any(|p| p[3] > 0),
                "missing coverage fails"
            );
            let changed = actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            let samples: Vec<_> = actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .take(8)
                .map(|(i, (a, b))| ((i % 800, i / 800), a.to_vec(), b.to_vec()))
                .collect();
            if actual != expected {
                failures.push(format!(
                    "{name}, {paint:?}: {changed} pixels differ; samples={samples:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "independent full-canvas reference:\n{}",
        failures.join("\n")
    );
}

#[test]
fn neighboring_coverage_tiles_agree_exactly_in_their_shared_halo() {
    for (name, linear, phase) in [
        ("identity", [1.0, 0.0, 0.0, 1.0], [0.25, 0.5]),
        ("scale", [1.25, 0.0, 0.0, 1.25], [0.8125, 0.875]),
        ("shear", [1.0, 0.125, 0.125, 1.0], [0.9375, 0.28125]),
        ("reflection", [-1.0, 0.0, 0.0, 1.0], [0.75, 0.5]),
    ] {
        let kernel = kernel::Kernel::new([340.0, 270.0, 29.0], &Stroke::default(), linear, phase);
        let left = if linear[0] < 0.0 { -343 } else { -3 };
        let top = -3;
        let tiles: [Vec<u8>; 4] = std::array::from_fn(|i| {
            let mut bytes = vec![0; 258 * 258];
            kernel.fill(
                &mut bytes,
                (
                    left - 1 + (i % 2) as i32 * 256,
                    top - 1 + (i / 2) as i32 * 256,
                ),
                (258, 258),
            );
            bytes
        });
        let mut ink = 0;
        for row in 0..2 {
            for y in 0..258 {
                for overlap in 0..2 {
                    let a = tiles[row * 2][y * 258 + 256 + overlap];
                    let b = tiles[row * 2 + 1][y * 258 + overlap];
                    ink += usize::from(a > 0 || b > 0);
                    assert_eq!(a, b, "{name}: horizontal seam");
                }
            }
        }
        for column in 0..2 {
            for x in 0..258 {
                for overlap in 0..2 {
                    let a = tiles[column][(256 + overlap) * 258 + x];
                    let b = tiles[column + 2][overlap * 258 + x];
                    ink += usize::from(a > 0 || b > 0);
                    assert_eq!(a, b, "{name}: vertical seam");
                }
            }
        }
        assert!(ink > 0, "{name}: this fixture must cross a seam with ink");
    }
}

// Second experiment, never a production fallback: explicit 16x16 area
// samples of the solid rounded stroke. Its arithmetic has no canvas/clip input.
struct AreaRecipe {
    inverse: [f64; 6],
    width: f64,
    height: f64,
    radius: f64,
    half_width: f64,
    reach: f64,
}
impl AreaRecipe {
    fn new(matrix: Matrix, width: f64, height: f64, radius: f64, stroke_width: f64) -> Self {
        let mut v = [0.0; 9];
        matrix.get_9(&mut v);
        let [a, b, tx, c, d, ty, _, _, _] = v.map(f64::from);
        let det = a * d - b * c;
        assert!(det != 0.0 && det.is_finite());
        let inverse = [d / det, -b / det, tx, -c / det, a / det, ty];
        let reach = 0.5 * (inverse[0].hypot(inverse[3]) + inverse[1].hypot(inverse[4]));
        Self {
            inverse,
            width,
            height,
            radius,
            half_width: stroke_width * 0.5,
            reach,
        }
    }
    fn distance(&self, x: f64, y: f64) -> f64 {
        let [a, b, tx, c, d, ty] = self.inverse;
        let local_x = a * (x - tx) + b * (y - ty);
        let local_y = c * (x - tx) + d * (y - ty);
        let qx = (local_x - self.width * 0.5).abs() - (self.width * 0.5 - self.radius);
        let qy = (local_y - self.height * 0.5).abs() - (self.height * 0.5 - self.radius);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - self.radius
    }
    fn pixel(&self, x: i32, y: i32) -> u8 {
        let center = self.distance(f64::from(x) + 0.5, f64::from(y) + 0.5).abs();
        if center > self.half_width + self.reach {
            return 0;
        }
        if center < self.half_width - self.reach {
            return 255;
        }
        let mut covered = 0;
        for sy in 0..16 {
            for sx in 0..16 {
                let distance = self.distance(
                    f64::from(x) + (f64::from(sx) + 0.5) / 16.0,
                    f64::from(y) + (f64::from(sy) + 0.5) / 16.0,
                );
                covered += u32::from(distance.abs() <= self.half_width);
            }
        }
        ((covered * 255 + 128) / 256) as u8
    }
}
#[test]
fn explicit_area_candidate_has_exact_tile_and_single_canvas_coverage() {
    for (name, matrix) in [
        ("identity", Matrix::translate((0.25, 0.5))),
        (
            "scale",
            Matrix::new_all(1.25, 0.0, 0.8125, 0.0, 1.25, 0.875, 0.0, 0.0, 1.0),
        ),
        (
            "shear",
            Matrix::new_all(1.0, 0.125, 0.9375, 0.125, 1.0, 0.28125, 0.0, 0.0, 1.0),
        ),
        (
            "reflection",
            Matrix::new_all(-1.0, 0.0, 0.75, 0.0, 1.0, 0.5, 0.0, 0.0, 1.0),
        ),
    ] {
        let recipe = AreaRecipe::new(matrix, 340.0, 270.0, 29.0, 1.0);
        let (bounds, _) = matrix.map_rect(Rect::from_xywh(0.0, 0.0, 340.0, 270.0));
        let (left, top) = (
            bounds.left.floor() as i32 - 5,
            bounds.top.floor() as i32 - 5,
        );
        let full: Vec<_> = (0..512)
            .flat_map(|y| (0..512).map(move |x| (x, y)))
            .map(|(x, y)| recipe.pixel(left + x, top + y))
            .collect();
        let mut tiled = vec![0; 512 * 512];
        for iy in 0..2 {
            for ix in 0..2 {
                for y in 0..256 {
                    for x in 0..256 {
                        tiled[(iy * 256 + y) * 512 + ix * 256 + x] =
                            recipe.pixel(left + (ix * 256 + x) as i32, top + (iy * 256 + y) as i32);
                    }
                }
            }
        }
        assert!(full.iter().any(|a| *a > 0), "{name}: non-empty coverage");
        assert!(full == tiled, "{name}: exact area recipe");
    }
}
#[test]
fn explicit_area_candidate_pins_flat_edges_and_the_stroke_hole() {
    let recipe = AreaRecipe::new(Matrix::translate((0.25, 0.5)), 100.0, 100.0, 20.0, 1.0);
    assert_eq!(
        recipe.pixel(50, 0),
        255,
        "a one-pixel horizontal band at y=.5 fills this pixel"
    );
    assert_eq!(recipe.pixel(50, 1), 0, "no extra ink outside the band");
    assert_eq!(recipe.pixel(50, 50), 0, "the stroke never fills its center");
    assert_eq!(
        recipe.pixel(0, 50),
        191,
        "three quarters of the vertical pixel lie in the stroke"
    );
    assert_eq!(
        recipe.pixel(-1, 50),
        64,
        "the other quarter lies in the adjacent pixel"
    );
}
#[test]
fn explicit_area_candidate_has_repeatable_review_frames() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702/area-review");
    std::fs::create_dir_all(&directory).unwrap();
    for (slug, target, radius, width) in [
        (
            "pill",
            GeometryRect::<Committed>::new(0.0, 0.0, 300.0, 200.0),
            100.0,
            300,
        ),
        (
            "button",
            GeometryRect::new(0.0, 85.6, 33.34, 28.800001),
            6.0,
            150,
        ),
    ] {
        let ring: GeometryRect<Committed> = crate::snap_stroke_rect(
            GeometryRect::new(
                target.origin.x - 3.0,
                target.origin.y - 3.0,
                target.size.width + 6.0,
                target.size.height + 6.0,
            ),
            1.0,
            2.0,
        );
        let left = (ring.origin.x - 2.0).floor() as i32;
        let top = (ring.origin.y - 2.0).floor() as i32;
        let (w, h) = (
            (ring.origin.x + ring.size.width + 2.0).ceil() as i32 - left,
            (ring.origin.y + ring.size.height + 2.0).ceil() as i32 - top,
        );
        let recipe = AreaRecipe::new(
            Matrix::translate((ring.origin.x, ring.origin.y)),
            f64::from(ring.size.width),
            f64::from(ring.size.height),
            f64::from((radius + 3.0_f32).min(ring.size.width.min(ring.size.height) * 0.5)),
            2.0,
        );
        let coverage: Vec<_> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| recipe.pixel(left + x, top + y))
            .collect();
        let repeat: Vec<_> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| recipe.pixel(left + x, top + y))
            .collect();
        assert_eq!(coverage, repeat);
        let info = ImageInfo::new(
            (w, h),
            skia_safe::ColorType::Alpha8,
            skia_safe::AlphaType::Premul,
            None,
        );
        let image = skia_safe::images::raster_from_data(
            &info,
            skia_safe::Data::new_copy(&coverage),
            w as usize,
        )
        .unwrap();
        let mut tint = skia_safe::Paint::default();
        tint.set_color4f(
            skia_safe::Color4f::new(0.0, 105.0 / 255.0, 219.0 / 255.0, 1.0),
            None,
        );
        let mut frames = Vec::new();
        for (placement, offset) in [("clipped", (0, 0)), ("contained", (150, 110))] {
            let frame_info = ImageInfo::new(
                (1000, 700),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let mut frame = skia_safe::surfaces::raster(&frame_info, None, None).unwrap();
            frame
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 245, 245, 247));
            frame.canvas().draw_image(
                &image,
                ((left + offset.0) as f32, (top + offset.1) as f32),
                Some(&tint),
            );
            let mut pixels = vec![0; 1000 * 700 * 4];
            assert!(frame.read_pixels(&frame_info, &mut pixels, 4000, (0, 0)));
            let mut crop = Vec::new();
            for y in 0..200 {
                let start = ((y + offset.1 as usize) * 1000 + offset.0 as usize) * 4;
                crop.extend_from_slice(&pixels[start..start + width as usize * 4]);
            }
            frames.push(crop.clone());
            let mut png = png::Encoder::new(
                std::fs::File::create(directory.join(format!("{slug}-{placement}-area16.png")))
                    .unwrap(),
                width,
                200,
            );
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().unwrap().write_image_data(&crop).unwrap();
        }
        assert!(
            frames[0] == frames[1],
            "{slug}: the receiving window clip cannot change the area recipe"
        );
    }
}
#[test]
fn explicit_area_candidate_maps_known_sheared_contour_points_back_to_geometry() {
    let matrix = Matrix::new_all(1.0, 0.125, 0.9375, 0.125, 1.0, 0.28125, 0.0, 0.0, 1.0);
    let recipe = AreaRecipe::new(matrix, 340.0, 270.0, 29.0, 1.0);
    for (x, y) in [(100.0, 0.0), (100.0, 270.0), (0.0, 100.0), (340.0, 100.0)] {
        let device_x = x + 0.125 * y + 0.9375;
        let device_y = 0.125 * x + y + 0.28125;
        let distance = recipe.distance(device_x, device_y);
        assert!(
            distance.abs() < 1e-12,
            "known physical contour point ({x},{y}) maps to distance {distance}"
        );
    }
}
impl AreaRecipe {
    // Comparison experiment: the same exact geometry with a one-device-pixel
    // analytic coverage ramp, rather than a box-area stencil. Not an allowance.
    fn linear_pixel(&self, x: i32, y: i32) -> u8 {
        let [a, b, tx, c, d, ty] = self.inverse;
        let px = f64::from(x) + 0.5 - tx;
        let py = f64::from(y) + 0.5 - ty;
        let lx = a * px + b * py;
        let ly = c * px + d * py;
        let qx = (lx - self.width * 0.5).abs() - (self.width * 0.5 - self.radius);
        let qy = (ly - self.height * 0.5).abs() - (self.height * 0.5 - self.radius);
        let (nx, ny) = if qx.max(0.0).hypot(qy.max(0.0)) > 0.0 {
            let len = qx.max(0.0).hypot(qy.max(0.0));
            (
                qx.max(0.0) / len * (lx - self.width * 0.5).signum(),
                qy.max(0.0) / len * (ly - self.height * 0.5).signum(),
            )
        } else if qx > qy {
            ((lx - self.width * 0.5).signum(), 0.0)
        } else {
            (0.0, (ly - self.height * 0.5).signum())
        };
        let gradient = (a * nx + c * ny).hypot(b * nx + d * ny);
        let distance = self.distance(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let outer = (0.5 + (self.half_width - distance) / gradient).clamp(0.0, 1.0);
        let inner = (0.5 + (-self.half_width - distance) / gradient).clamp(0.0, 1.0);
        ((outer - inner) * 255.0).round() as u8
    }
}
#[test]
fn analytic_ramp_candidate_has_repeatable_review_frames() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702/area-review");
    std::fs::create_dir_all(&directory).unwrap();
    for (slug, target, radius, width) in [
        (
            "pill",
            GeometryRect::<Committed>::new(0.0, 0.0, 300.0, 200.0),
            100.0,
            300,
        ),
        (
            "button",
            GeometryRect::new(0.0, 85.6, 33.34, 28.800001),
            6.0,
            150,
        ),
    ] {
        let ring: GeometryRect<Committed> = crate::snap_stroke_rect(
            GeometryRect::new(
                target.origin.x - 3.0,
                target.origin.y - 3.0,
                target.size.width + 6.0,
                target.size.height + 6.0,
            ),
            1.0,
            2.0,
        );
        let left = (ring.origin.x - 2.0).floor() as i32;
        let top = (ring.origin.y - 2.0).floor() as i32;
        let (w, h) = (
            (ring.origin.x + ring.size.width + 2.0).ceil() as i32 - left,
            (ring.origin.y + ring.size.height + 2.0).ceil() as i32 - top,
        );
        let recipe = AreaRecipe::new(
            Matrix::translate((ring.origin.x, ring.origin.y)),
            f64::from(ring.size.width),
            f64::from(ring.size.height),
            f64::from((radius + 3.0_f32).min(ring.size.width.min(ring.size.height) * 0.5)),
            2.0,
        );
        let coverage: Vec<_> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| recipe.linear_pixel(left + x, top + y))
            .collect();
        let repeat: Vec<_> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| recipe.linear_pixel(left + x, top + y))
            .collect();
        assert_eq!(coverage, repeat);
        let info = ImageInfo::new(
            (w, h),
            skia_safe::ColorType::Alpha8,
            skia_safe::AlphaType::Premul,
            None,
        );
        let image = skia_safe::images::raster_from_data(
            &info,
            skia_safe::Data::new_copy(&coverage),
            w as usize,
        )
        .unwrap();
        let mut tint = skia_safe::Paint::default();
        tint.set_color4f(
            skia_safe::Color4f::new(0.0, 105.0 / 255.0, 219.0 / 255.0, 1.0),
            None,
        );
        let mut crops = Vec::new();
        for (placement, offset) in [("clipped", (0, 0)), ("contained", (150, 110))] {
            let frame_info = ImageInfo::new(
                (1000, 700),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let mut frame = skia_safe::surfaces::raster(&frame_info, None, None).unwrap();
            frame
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 245, 245, 247));
            frame.canvas().draw_image(
                &image,
                ((left + offset.0) as f32, (top + offset.1) as f32),
                Some(&tint),
            );
            let mut pixels = vec![0; 1000 * 700 * 4];
            assert!(frame.read_pixels(&frame_info, &mut pixels, 4000, (0, 0)));
            let mut crop = Vec::new();
            for y in 0..200 {
                let start = ((y + offset.1 as usize) * 1000 + offset.0 as usize) * 4;
                crop.extend_from_slice(&pixels[start..start + width as usize * 4]);
            }
            crops.push(crop.clone());
            let mut png = png::Encoder::new(
                std::fs::File::create(directory.join(format!("{slug}-{placement}-ramp.png")))
                    .unwrap(),
                width,
                200,
            );
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().unwrap().write_image_data(&crop).unwrap();
        }
        assert!(crops[0] == crops[1], "{slug}: no receiving-clip dependence");
    }
}

#[test]
fn dash_and_dot_recipes_refuse_explicitly_before_any_native_coverage() {
    for pattern in [StrokePattern::Dashed, StrokePattern::Dotted] {
        let panic = std::panic::catch_unwind(|| {
            kernel::Kernel::new(
                [20.0, 20.0, 4.0],
                &Stroke {
                    pattern,
                    ..Default::default()
                },
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 0.0],
            )
        });
        let error = panic
            .err()
            .expect("pattern must refuse, not silently delegate");
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(
            message.contains("unsupported dash/dot recipe"),
            "named recipe refusal: {message}"
        );
    }
}
#[test]
fn axis_uniform_hairlines_remain_one_device_pixel_and_other_transforms_refuse() {
    for scale in [1.0, 1.25, 2.0] {
        let kernel = kernel::Kernel::new(
            [100.0, 100.0, 20.0],
            &Stroke {
                width: 0.0,
                ..Default::default()
            },
            [scale, 0.0, 0.0, scale],
            [0.0, 0.5],
        );
        assert_eq!(kernel.pixel(50, 0), 255, "one device pixel at scale{scale}");
        assert_eq!(kernel.pixel(50, 1), 0, "no second pixel at scale{scale}");
    }
    let panic = std::panic::catch_unwind(|| {
        kernel::Kernel::new(
            [20.0, 20.0, 4.0],
            &Stroke {
                width: 0.0,
                ..Default::default()
            },
            [1.0, 0.125, 0.0, 1.0],
            [0.0, 0.0],
        )
    });
    let error = match panic {
        Err(error) => error,
        Ok(_) => panic!("nonuniform/sheared hairline must refuse"),
    };
    let message = error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied())
        .unwrap_or("");
    assert!(message.contains("unsupported transformed hairline"));
}
#[test]
fn closed_contour_caps_and_square_join_recipes_are_honest() {
    let mut images = Vec::new();
    for cap in [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square] {
        let kernel = kernel::Kernel::new(
            [20.0, 20.0, 4.0],
            &Stroke {
                width: 4.0,
                cap,
                ..Default::default()
            },
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0],
        );
        let mut image = vec![0; 32 * 32];
        kernel.fill(&mut image, (-6, -6), (32, 32));
        images.push(image);
    }
    assert!(
        images.windows(2).all(|p| p[0] == p[1]),
        "a closed solid contour has no end caps"
    );
    let mut corners = Vec::new();
    for join in [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel] {
        let kernel = kernel::Kernel::new(
            [20.0, 20.0, 0.0],
            &Stroke {
                width: 4.0,
                join,
                ..Default::default()
            },
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0],
        );
        assert_eq!(kernel.pixel(10, 10), 0, "stroke hole");
        corners.push(kernel.pixel(-2, -2));
    }
    assert_eq!(corners[0], 255, "miter fills its square outer corner");
    assert!(
        corners[1] > 0 && corners[1] < 255,
        "round corner is partially covered"
    );
    assert_eq!(corners[2], 0, "bevel removes the outer triangle");
}
fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(bytes))
}
#[test]
fn coverage_tiles_pin_host_independent_sha256_goldens() {
    let fixtures = [
        (
            "capsule",
            [306.0, 206.0, 103.0],
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0],
            (-5, -5),
        ),
        (
            "shear",
            [340.0, 270.0, 29.0],
            [1.0, 0.125, 0.125, 1.0],
            [0.9375, 0.28125],
            (-3, -3),
        ),
        (
            "fractional-scale",
            [340.0, 270.0, 29.0],
            [1.25, 0.0, 0.0, 1.25],
            [0.8125, 0.875],
            (-3, -3),
        ),
    ];
    let mut hashes = Vec::new();
    for (name, geometry, linear, phase, origin) in fixtures {
        let kernel = kernel::Kernel::new(
            geometry,
            &Stroke {
                width: 2.0,
                ..Default::default()
            },
            linear,
            phase,
        );
        let mut pixels = vec![0; TILE_BYTES];
        kernel.fill(&mut pixels, origin, (256, 256));
        assert!(pixels.iter().any(|p| *p > 0));
        hashes.push((name, sha256(&pixels)));
    }
    assert_eq!(
        hashes,
        vec![
            (
                "capsule",
                "2ae3c828beb72c56558a297a1edceb67542c82b76363c5edac422175b137547c".into()
            ),
            (
                "shear",
                "109e83821c1bb6ef8f63578aa08dafaa63bfae263598030f61b66abdb0a6a9a0".into()
            ),
            (
                "fractional-scale",
                "16abd92efaa8d112155abcaafc01de67d2ce38c4e2ea3f6e9fe493c14e18b5ac".into()
            )
        ]
    );
}
#[test]
fn cold_tile_cost_is_measured_without_a_latency_gate() {
    let mut report = String::new();
    for (name, linear) in [
        ("identity", [1.0, 0.0, 0.0, 1.0]),
        ("shear", [1.0, 0.125, 0.125, 1.0]),
    ] {
        let kernel = kernel::Kernel::new(
            [340.0, 270.0, 29.0],
            &Stroke::default(),
            linear,
            [0.25, 0.5],
        );
        let mut pixels = vec![0; TILE_BYTES];
        let mut samples = Vec::new();
        for _ in 0..20 {
            let start = std::time::Instant::now();
            kernel.fill(&mut pixels, (-3, -3), (256, 256));
            samples.push(start.elapsed().as_nanos());
        }
        assert!(pixels.iter().any(|p| *p > 0));
        samples.sort_unstable();
        report.push_str(&format!(
            "{name}: n=20 mean_ns={} p95_ns={} max_ns={} pooled_bytes={}\n",
            samples.iter().sum::<u128>() / 20,
            samples[18],
            samples[19],
            TILE_BYTES
        ));
    }
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("cold-tile-cost.txt"), report).unwrap();
}
#[test]
fn an_exact_sheared_inner_edge_sample_belongs_to_the_stroke() {
    // Independent exact-rational enumeration: L=[[1,1/8],[1/8,1]],
    // phase=(15/16,9/32), device pixel=(5,29), width=1. Two of the
    // 256 samples lie exactly on the inner edge; all 22 stroke samples
    // must count. This is a coverage-recipe pin, not a pixel tolerance.
    let kernel = kernel::Kernel::new(
        [340.0, 270.0, 29.0],
        &Stroke::default(),
        [1.0, 0.125, 0.125, 1.0],
        [0.9375, 0.28125],
    );
    assert_eq!(
        kernel.pixel(5, 29),
        22,
        "inner edge belongs to the closed stroke band"
    );
}

// Gate C investigation only: one small fully-contained mask. The production
// fill and clip paths remain native pending the recipe/budget review.
fn filled_area_candidate() -> Image {
    let recipe = AreaRecipe::new(Matrix::new_identity(), 424.0, 392.0, 8.0, 0.0);
    let mut pixels = vec![0; 424 * 392];
    for y in 0..392 {
        for x in 0..424 {
            let center = recipe.distance(x as f64 + 0.5, y as f64 + 0.5);
            let alpha = if center < -recipe.reach {
                255
            } else if center > recipe.reach {
                0
            } else {
                let mut covered = 0;
                for sy in 0..16 {
                    for sx in 0..16 {
                        covered += u32::from(
                            recipe.distance(
                                x as f64 + (sx as f64 + 0.5) / 16.0,
                                y as f64 + (sy as f64 + 0.5) / 16.0,
                            ) <= 0.0,
                        );
                    }
                }
                (covered * 255 + 128) / 256
            };
            pixels[y * 424 + x] = alpha as u8;
        }
    }
    let info = ImageInfo::new(
        (424, 392),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(&pixels), 424).unwrap()
}
fn filled_scene_candidate(
    mask: &Image,
    dark: bool,
    scroll: f32,
    candidate: bool,
    partial: bool,
) -> Vec<u8> {
    filled_scene_with_refinement(mask, dark, scroll, candidate, partial, false)
}
fn filled_scene_with_refinement(
    mask: &Image,
    dark: bool,
    scroll: f32,
    candidate: bool,
    partial: bool,
    refinement: bool,
) -> Vec<u8> {
    use crate::Painter;
    let mut surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
    let (background, card, outline, wash) = if dark {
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
    };
    let mut p = crate::test_support::build_test_painter(surface);
    p.clear_active_clip(background);
    if partial {
        p.clip_to_damage_rects(&[openapp_geo::Rect::new(88.0, 383.0, 424.0, 6.0)]);
    }
    p.translate(0.0, -scroll);
    let bounds = GeometryRect::<Committed>::new(88.0, 4.0 + scroll, 424.0, 392.0);
    if candidate {
        crate::skia::painter::SkiaTarget::canvas(&mut p)
            .unwrap()
            .draw_image(
                mask,
                (88.0, 4.0 + scroll),
                Some(&paint_convert::build_stroke_paint(
                    &Paint::Solid(card),
                    None,
                )),
            );
    } else {
        // Preserve the literal pre-extension native reference; production
        // fill_rrect now uses the approved canonical filled-shape recipe.
        let native = skia_safe::RRect::new_rect_xy(
            Rect::from_xywh(88.0, 4.0 + scroll, 424.0, 392.0),
            8.0,
            8.0,
        );
        let mut native_paint = paint_convert::build_stroke_paint(&Paint::Solid(card), None);
        native_paint.set_style(skia_safe::paint::Style::Fill);
        crate::skia::painter::SkiaTarget::canvas(&mut p)
            .unwrap()
            .draw_rrect(native, &native_paint);
    }
    p.stroke_rrect(
        GeometryRect::new(89.0, 5.0 + scroll, 422.0, 390.0),
        7.0,
        &Paint::Solid(outline),
        &Stroke {
            width: 2.0,
            ..Default::default()
        },
    );
    p.save();
    if refinement {
        hybrid_wash_candidate(
            &mut p,
            mask,
            scroll,
            wash,
            GeometryRect::new(88.0, 383.0 + scroll, 424.0, 6.0),
        );
    } else {
        if candidate {
            let mapping = Matrix::translate((88.0, 4.0 + scroll));
            let shader = mask
                .to_shader(
                    (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
                    skia_safe::SamplingOptions::default(),
                    Some(&mapping),
                )
                .unwrap();
            crate::skia::painter::SkiaTarget::canvas(&mut p)
                .unwrap()
                .clip_shader(shader, Some(skia_safe::ClipOp::Intersect));
        } else {
            crate::skia::painter::SkiaTarget::canvas(&mut p)
                .unwrap()
                .clip_rrect(
                    skia_safe::RRect::new_rect_xy(
                        Rect::from_xywh(
                            bounds.origin.x,
                            bounds.origin.y,
                            bounds.size.width,
                            bounds.size.height,
                        ),
                        8.0,
                        8.0,
                    ),
                    None,
                    true,
                );
        }
        p.fill_rect(
            GeometryRect::new(88.0, 383.0 + scroll, 424.0, 6.0),
            &Paint::Solid(wash),
        );
    }
    p.restore();
    surface = crate::test_support::drain_test_painter(p).unwrap();
    let info = ImageInfo::new(
        (600, 420),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut rgba = vec![0; 600 * 420 * 4];
    assert!(surface.read_pixels(&info, &mut rgba, 2400, (0, 0)));
    rgba
}
#[test]
fn filled_coverage_candidate_removes_the_measured_partial_corner_difference() {
    let mask = filled_area_candidate();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702/fill-clip-review");
    std::fs::create_dir_all(&folder).unwrap();
    let mut report = String::new();
    for (name, dark) in [("light", false), ("dark", true)] {
        let native = filled_scene_candidate(&mask, dark, 0.0, false, false);
        let candidate = filled_scene_candidate(&mask, dark, 0.0, true, false);
        assert!(
            candidate.chunks_exact(4).any(|p| p[0] != candidate[0]),
            "missing card cannot pass"
        );
        let native_partial = filled_scene_candidate(&mask, dark, 0.0, false, true);
        let native_changed = (383..389)
            .flat_map(|y| (88..512).map(move |x| (y * 600 + x) * 4))
            .filter(|&i| native[i..i + 4] != native_partial[i..i + 4])
            .count();
        assert_eq!(
            native_changed, 2,
            "keep the exact native damage-defect control"
        );
        for scroll in [0.0, 37.0] {
            let full = filled_scene_candidate(&mask, dark, scroll, true, false);
            assert_eq!(candidate, full, "integer scroll normalization");
            for _ in 0..3 {
                let partial = filled_scene_candidate(&mask, dark, scroll, true, true);
                for y in 383..389 {
                    for x in 88..512 {
                        let i = (y * 600 + x) * 4;
                        assert_eq!(
                            full[i..i + 4],
                            partial[i..i + 4],
                            "{name}, scroll{scroll}, pixel({x},{y})"
                        );
                    }
                }
            }
        }
        let repeat = filled_scene_candidate(&mask, dark, 0.0, true, false);
        assert_eq!(candidate, repeat, "exact candidate repeat");
        let changed = native
            .chunks_exact(4)
            .zip(candidate.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        let peak = native
            .iter()
            .zip(&candidate)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        report.push_str(&format!(
            "{name}: changed_pixels={changed}, max_delta={peak}\n"
        ));
        for (label, pixels) in [
            ("native", native),
            ("candidate", candidate),
            ("repeat", repeat),
        ] {
            let path = folder.join(format!("{name}-{label}.png"));
            let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 600, 420);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
    std::fs::write(folder.join("measurements.txt"), report).unwrap();
}

#[test]
fn rounded_clip_interior_preserves_the_unclipped_native_material() {
    use crate::Painter;
    let mut samples = Vec::new();
    for kind in [
        "unclipped",
        "integer-rect",
        "native-rounded",
        "alpha-shader",
    ] {
        let surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
        let mut p = crate::test_support::build_test_painter(surface);
        p.clear_active_clip(Color::rgb(45, 45, 45));
        match kind {
            "unclipped" => {}
            "integer-rect" => {
                crate::skia::painter::SkiaTarget::canvas(&mut p)
                    .unwrap()
                    .clip_rect(Rect::from_xywh(88.0, 4.0, 424.0, 392.0), None, Some(false));
            }
            "native-rounded" => p.clip_rrect(GeometryRect::new(88.0, 4.0, 424.0, 392.0), 8.0),
            "alpha-shader" => {
                let mask = filled_area_candidate();
                let mapping = Matrix::translate((88.0, 4.0));
                let shader = mask
                    .to_shader(
                        (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
                        skia_safe::SamplingOptions::default(),
                        Some(&mapping),
                    )
                    .unwrap();
                crate::skia::painter::SkiaTarget::canvas(&mut p)
                    .unwrap()
                    .clip_shader(shader, Some(skia_safe::ClipOp::Intersect));
            }
            _ => unreachable!(),
        }
        p.fill_rect(
            GeometryRect::new(100.0, 383.0, 400.0, 6.0),
            &Paint::Solid(Color::rgba(255, 255, 255, 24)),
        );
        let mut surface = crate::test_support::drain_test_painter(p).unwrap();
        let info = ImageInfo::new(
            (1, 1),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixel = vec![0; 4];
        assert!(surface.read_pixels(&info, &mut pixel, 4, (200, 385)));
        samples.push((kind, pixel));
    }
    assert!(
        samples[..3].iter().all(|(_, pixel)| pixel == &samples[0].1),
        "native interior material routes must agree exactly: {samples:?}"
    );
    assert_ne!(
        samples[3].1, samples[0].1,
        "negative control: the rejected all-shader route must expose the one-level change"
    );
    let mask = filled_area_candidate();
    let surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
    let mut p = crate::test_support::build_test_painter(surface);
    p.clear_active_clip(Color::rgb(45, 45, 45));
    hybrid_wash_candidate(
        &mut p,
        &mask,
        0.0,
        Color::rgba(255, 255, 255, 24),
        GeometryRect::new(100.0, 383.0, 400.0, 6.0),
    );
    let mut surface = crate::test_support::drain_test_painter(p).unwrap();
    let info = ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut pixel = vec![0; 4];
    assert!(surface.read_pixels(&info, &mut pixel, 4, (200, 385)));
    assert_eq!(pixel, samples[0].1, "refined interior == unclipped paint");
}

#[test]
fn filled_and_stroked_shapes_share_one_membership_kernel_without_sharing_tiles() {
    let geometry = [424.0, 392.0, 8.0];
    let linear = [1.0, 0.0, 0.0, 1.0];
    let phase = [0.0, 0.0];
    let fill = kernel::Kernel::filled(geometry, linear, phase);
    let stroke = kernel::Kernel::new(geometry, &Stroke::default(), linear, phase);
    assert_eq!(fill.pixel(200, 200), 255, "full interior");
    assert_eq!(stroke.pixel(200, 200), 0, "stroke hole");
    assert_eq!(fill.pixel(-1, 200), 0, "outside fill");
    assert!(fill.pixel(0, 1) < 255, "rounded corner");
    let mut cache = RoundedCoverage::new();
    let mut target = surface();
    let mut gradient = crate::GradientCache::new(4);
    cache.draw_fill(
        target.canvas(),
        GeometryRect::new(10.0, 10.0, 424.0, 392.0),
        8.0,
        &material(),
        &mut gradient,
        &mut crate::EffectCache::new(4),
    );
    let cold = bytes(&mut target);
    let misses = cache.misses;
    assert!(misses > 0);
    target.canvas().clear(skia_safe::Color::TRANSPARENT);
    cache.draw_fill(
        target.canvas(),
        GeometryRect::new(10.0, 10.0, 424.0, 392.0),
        8.0,
        &material(),
        &mut gradient,
        &mut crate::EffectCache::new(4),
    );
    assert_eq!(cold, bytes(&mut target));
    assert_eq!(cache.misses, misses, "warm fill hit");
    cache.draw(
        target.canvas(),
        GeometryRect::new(10.0, 10.0, 424.0, 392.0),
        8.0,
        &material(),
        &Stroke::default(),
        (
            &mut crate::GradientCache::new(4),
            &mut crate::EffectCache::new(4),
        ),
    );
    assert!(
        cache.misses > misses,
        "stroke and filled shape identities differ"
    );
    assert!(
        cache.owned_bytes() <= cache.budget,
        "one combined byte budget"
    );
}

// Test-only operation partition; production lifetime/router integration is
// separate. Full pixels within an edge tile also use integer rectangles.
fn hybrid_wash_candidate(
    p: &mut crate::SkiaPainter<'_>,
    mask: &Image,
    scroll: f32,
    wash: Color,
    rect: GeometryRect<Committed>,
) {
    let info = ImageInfo::new(
        (424, 392),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut alpha = vec![0; 424 * 392];
    assert!(mask.read_pixels(
        &info,
        &mut alpha,
        424,
        (0, 0),
        skia_safe::image::CachingHint::Allow
    ));
    let mut interior = skia_safe::Region::new();
    for y in 0..392 {
        let mut x = 0;
        while x < 424 {
            if alpha[y * 424 + x] != 255 {
                x += 1;
                continue;
            }
            let start = x;
            while x < 424 && alpha[y * 424 + x] == 255 {
                alpha[y * 424 + x] = 0;
                x += 1;
            }
            interior.op_rect(
                skia_safe::IRect::new(start as i32 + 88, y as i32 + 4, x as i32 + 88, y as i32 + 5),
                skia_safe::region::RegionOp::Union,
            );
        }
    }
    let edge =
        skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(&alpha), 424).unwrap();
    let mapping = Matrix::translate((88.0, 4.0));
    let shader = edge
        .to_shader(
            (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
            skia_safe::SamplingOptions::default(),
            Some(&mapping),
        )
        .unwrap();
    let mut paint = paint_convert::build_stroke_paint(&Paint::Solid(wash), None);
    paint.set_style(skia_safe::paint::Style::Fill);
    let canvas = crate::skia::painter::SkiaTarget::canvas(p).unwrap();
    let original = canvas.local_to_device();
    let r = Rect::from_xywh(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    );
    let count = canvas.save();
    canvas.reset_matrix();
    canvas.clip_region(&interior, Some(skia_safe::ClipOp::Intersect));
    canvas.set_matrix(&original);
    canvas.draw_rect(r, &paint);
    canvas.restore_to_count(count);
    let count = canvas.save();
    canvas.reset_matrix();
    canvas.clip_shader(shader, Some(skia_safe::ClipOp::Intersect));
    canvas.set_matrix(&original);
    canvas.draw_rect(r, &paint);
    canvas.restore_to_count(count);
    let _ = scroll; // the mask's integer device placement is unchanged by scroll
}
#[test]
fn refined_filled_clip_candidate_keeps_flat_material_and_exact_partial_edges() {
    let mask = filled_area_candidate();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702/refined-fill-clip-review");
    std::fs::create_dir_all(&folder).unwrap();
    let mut report = String::new();
    for (name, dark) in [("light", false), ("dark", true)] {
        let native = filled_scene_candidate(&mask, dark, 0.0, false, false);
        let full = filled_scene_with_refinement(&mask, dark, 0.0, true, false, true);
        // The entire flat band, not one sample or a comparison tolerance.
        for y in 383..389 {
            for x in 100..500 {
                let i = (y * 600 + x) * 4;
                assert_eq!(native[i..i + 4], full[i..i + 4], "{name} flat({x},{y})");
            }
        }
        for scroll in [0.0, 37.0] {
            let scrolled = filled_scene_with_refinement(&mask, dark, scroll, true, false, true);
            assert_eq!(full, scrolled);
            for _ in 0..3 {
                let partial = filled_scene_with_refinement(&mask, dark, scroll, true, true, true);
                for y in 383..389 {
                    for x in 88..512 {
                        let i = (y * 600 + x) * 4;
                        assert_eq!(full[i..i + 4], partial[i..i + 4], "{name} partial({x},{y})");
                    }
                }
            }
        }
        let repeat = filled_scene_with_refinement(&mask, dark, 0.0, true, false, true);
        assert_eq!(full, repeat);
        let changed = native
            .chunks_exact(4)
            .zip(full.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        let peak = native
            .iter()
            .zip(&full)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        report.push_str(&format!(
            "{name}: changed_pixels={changed}, peak={peak}; flat interior exact\n"
        ));
        for (label, pixels) in [("native", native), ("refined", full), ("repeat", repeat)] {
            let mut encoder = png::Encoder::new(
                std::fs::File::create(folder.join(format!("{name}-{label}.png"))).unwrap(),
                600,
                420,
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
    std::fs::write(folder.join("measurements.txt"), report).unwrap();
}

#[test]
fn filled_coverage_interior_applies_translucent_material_exactly_once() {
    use crate::Painter;
    let mut samples = Vec::new();
    for rounded in [false, true] {
        let surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
        let mut p = crate::test_support::build_test_painter(surface);
        p.clear_active_clip(Color::rgb(45, 45, 45));
        let rect = GeometryRect::new(88.0, 4.0, 424.0, 392.0);
        let paint = Paint::Solid(Color::rgba(255, 255, 255, 24));
        if rounded {
            p.fill_rrect(rect, 8.0, &paint);
        } else {
            p.fill_rect(rect, &paint);
        }
        let mut surface = crate::test_support::drain_test_painter(p).unwrap();
        let info = ImageInfo::new(
            (1, 1),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixel = vec![0; 4];
        assert!(surface.read_pixels(&info, &mut pixel, 4, (200, 200)));
        samples.push(pixel);
    }
    assert_eq!(
        samples[0], samples[1],
        "full coverage must preserve the original native material: {samples:?}"
    );
}

#[test]
fn a_backdrop_cannot_read_the_destination_between_clip_partition_passes() {
    let mask = filled_area_candidate();
    let info = ImageInfo::new(
        (424, 392),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut alpha = vec![0; 424 * 392];
    assert!(mask.read_pixels(
        &info,
        &mut alpha,
        424,
        (0, 0),
        skia_safe::image::CachingHint::Allow
    ));
    let mut interior = skia_safe::Region::new();
    for y in 0..392 {
        let mut x = 0;
        while x < 424 {
            if alpha[y * 424 + x] != 255 {
                x += 1;
                continue;
            }
            let left = x;
            while x < 424 && alpha[y * 424 + x] == 255 {
                alpha[y * 424 + x] = 0;
                x += 1;
            }
            interior.op_rect(
                skia_safe::IRect::new(left as i32 + 88, y as i32 + 4, x as i32 + 88, y as i32 + 5),
                skia_safe::region::RegionOp::Union,
            );
        }
    }
    let edge =
        skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(&alpha), 424).unwrap();
    let mapping = Matrix::translate((88.0, 4.0));
    let shader = edge
        .to_shader(
            (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
            skia_safe::SamplingOptions::default(),
            Some(&mapping),
        )
        .unwrap();
    let render = |edge_first: bool| {
        let mut surface = skia_safe::surfaces::raster_n32_premul((600, 420)).unwrap();
        let canvas = surface.canvas();
        for y in (0..420).step_by(8) {
            for x in (0..600).step_by(8) {
                let mut paint = skia_safe::Paint::default();
                paint.set_color(if (x / 8 + y / 8) % 2 == 0 {
                    skia_safe::Color::WHITE
                } else {
                    skia_safe::Color::BLACK
                });
                canvas.draw_rect(Rect::from_xywh(x as f32, y as f32, 8.0, 8.0), &paint);
            }
        }
        let blur = skia_safe::image_filters::blur((6.0, 6.0), None, None, None).unwrap();
        for edge_pass in [edge_first, !edge_first] {
            let count = canvas.save();
            if edge_pass {
                canvas.clip_shader(shader.clone(), Some(skia_safe::ClipOp::Intersect));
            } else {
                canvas.clip_region(&interior, Some(skia_safe::ClipOp::Intersect));
            }
            canvas.save_layer(&skia_safe::canvas::SaveLayerRec::default().backdrop(&blur));
            canvas.restore();
            canvas.restore_to_count(count);
        }
        let info = ImageInfo::new(
            (600, 420),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut pixels = vec![0; 600 * 420 * 4];
        assert!(surface.read_pixels(&info, &mut pixels, 2400, (0, 0)));
        pixels
    };
    let interior_first = render(false);
    let edge_first = render(true);
    assert!(
        interior_first
            .chunks_exact(4)
            .any(|p| p[0] > 0 && p[0] < 255),
        "the backdrop must actually blur"
    );
    let changed = interior_first
        .chunks_exact(4)
        .zip(edge_first.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    // The naive two-submission destination-re-read route stays a required
    // failing negative control.
    assert!(
        changed > 0,
        "the old native partition defect must remain observable"
    );
    let fixed = production_glass_frame(false, false);
    let reversed = production_glass_frame(true, false);
    assert!(
        fixed.chunks_exact(4).any(|p| p[0] > 0 && p[0] < 255),
        "the production backdrop actually blurs"
    );
    assert!(
        fixed == reversed,
        "both production partitions share one immutable original input"
    );
}

fn pixel_differences(a: &[u8], b: &[u8]) -> String {
    let differences: Vec<_> = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .collect();
    format!(
        "{} differing pixels; samples={:?}",
        differences.len(),
        differences
            .iter()
            .take(12)
            .map(|(at, (a, b))| ((at % 800, at / 800), a, b))
            .collect::<Vec<_>>()
    )
}

// w7-02c: one shape recipe must cover both paint and the receiving clip.
fn production_clip_frame(clipped: bool, damage: bool) -> Vec<u8> {
    use crate::Painter;
    let target = skia_safe::surfaces::raster_n32_premul((800, 600)).unwrap();
    let mut painter = crate::test_support::build_test_painter(target);
    painter.clear_active_clip(Color::rgb(45, 45, 45));
    if damage {
        painter.clip_rect(GeometryRect::new(80.0, 380.0, 450.0, 10.0));
    }
    painter.translate(88.0, 4.0);
    let shape = GeometryRect::new(0.0, 0.0, 424.0, 392.0);
    let white = Paint::Solid(Color::rgb(255, 255, 255));
    if clipped {
        painter.clip_rrect(shape, 8.0);
        painter.fill_rect(shape, &white);
    } else {
        painter.fill_rrect(shape, 8.0, &white);
    }
    let mut target = crate::test_support::drain_test_painter(painter).unwrap();
    bytes(&mut target)
}
#[test]
fn production_rounded_clip_and_filled_shape_have_one_exact_coverage() {
    let fill = production_clip_frame(false, false);
    let clip = production_clip_frame(true, false);
    assert!(
        clip.chunks_exact(4).any(|p| p[0] == 255),
        "missing artwork fails"
    );
    let changed = fill
        .chunks_exact(4)
        .zip(clip.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        fill == clip,
        "clip and fill use the same coverage: {changed} differing pixels; {}",
        pixel_differences(&fill, &clip)
    );
}
#[test]
fn production_rounded_clip_damage_does_not_change_its_coverage() {
    let full = production_clip_frame(true, false);
    let damaged = production_clip_frame(true, true);
    for y in 380..390 {
        for x in 80..530 {
            let at = (y * 800 + x) * 4;
            assert_eq!(
                full[at..at + 4],
                damaged[at..at + 4],
                "receiving damage ({x},{y})"
            );
        }
    }
}

#[test]
fn nested_clip_restore_keeps_parent_and_releases_only_inner_backing() {
    let mut target = surface();
    let canvas = target.canvas();
    let mut cache = RoundedCoverage::new();
    canvas.save();
    cache.clip(canvas, GeometryRect::new(88.0, 4.0, 424.0, 392.0), 8.0);
    let parent_bytes = cache.clip_bytes;
    assert!(parent_bytes > 0);
    canvas.save();
    cache.clip(canvas, GeometryRect::new(100.0, 20.0, 80.0, 60.0), 16.0);
    assert!(cache.clip_bytes > parent_bytes);
    canvas.restore();
    cache.restore_clips(canvas.save_count());
    assert_eq!(cache.clip_bytes, parent_bytes);
    let white = skia_safe::Paint::new(skia_safe::Color4f::new(1.0, 1.0, 1.0, 1.0), None);
    cache.submit(canvas, |canvas| {
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &white);
    });
    let nested = bytes(&mut target);
    let mut expected = surface();
    let mut other = RoundedCoverage::new();
    other.clip(
        expected.canvas(),
        GeometryRect::new(88.0, 4.0, 424.0, 392.0),
        8.0,
    );
    other.submit(expected.canvas(), |canvas| {
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &white);
    });
    assert_eq!(
        nested,
        bytes(&mut expected),
        "restored inner clip cannot shrink its parent"
    );
    target.canvas().restore();
    cache.restore_clips(target.canvas().save_count());
    assert_eq!(cache.clip_bytes, 0);
    assert!(cache.clips.is_empty());
}
#[test]
fn oversized_live_clip_refuses_before_backing_or_native_state_changes() {
    let mut target = surface();
    let canvas = target.canvas();
    let mut cache = RoundedCoverage::with_budget(POOL_BYTES + 8192 + 2 * ENTRY_BYTES);
    let before = (
        cache.owned_bytes(),
        canvas.save_count(),
        canvas.device_clip_bounds(),
    );
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cache.clip(canvas, GeometryRect::new(0.0, 0.0, 800.0, 600.0), 12.0)
    }));
    assert!(refused.is_err());
    assert_eq!(cache.clip_bytes, 0);
    assert!(cache.clips.is_empty());
    assert_eq!(
        (
            cache.owned_bytes(),
            canvas.save_count(),
            canvas.device_clip_bounds()
        ),
        before,
        "refusal precedes allocation and native mutation"
    );
}
#[test]
fn live_clip_survives_tile_eviction_and_keeps_one_byte_budget() {
    let mut target = surface();
    let mut cache = RoundedCoverage::with_budget(POOL_BYTES + 8192 + 8 * ENTRY_BYTES);
    target.canvas().save();
    cache.clip(
        target.canvas(),
        GeometryRect::new(10.0, 10.0, 50.0, 50.0),
        12.0,
    );
    let retained = cache.clip_bytes;
    let white = skia_safe::Paint::new(skia_safe::Color4f::new(1.0, 1.0, 1.0, 1.0), None);
    cache.submit(target.canvas(), |canvas| {
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &white);
    });
    let cold = bytes(&mut target);
    for i in 0..24 {
        cache.draw(
            target.canvas(),
            GeometryRect::new(15.0, 15.0, 20.0 + i as f32, 20.0),
            4.0,
            &material(),
            &Stroke::default(),
            (
                &mut crate::GradientCache::new(4),
                &mut crate::EffectCache::new(4),
            ),
        );
    }
    assert!(cache.misses > 8, "actual eviction");
    assert_eq!(cache.clip_bytes, retained);
    assert!(cache.owned_bytes() <= cache.budget);
    target.canvas().clear(skia_safe::Color::TRANSPARENT);
    cache.submit(target.canvas(), |canvas| {
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &white);
    });
    assert_eq!(cold, bytes(&mut target));
    target.canvas().restore();
    cache.restore_clips(target.canvas().save_count());
    assert_eq!(cache.clip_bytes, 0);
}

fn production_glass_frame(edge_first: bool, layered: bool) -> Vec<u8> {
    use crate::Painter;
    let target = surface();
    let mut painter = crate::test_support::build_test_painter(target);

    painter.clear_active_clip(Color::rgb(0, 0, 0));
    if layered {
        painter.push_layer(1.0);
    }
    for y in (0..600).step_by(8) {
        for x in (0..800).step_by(8) {
            let color = if (x / 8 + y / 8) % 2 == 0 {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(0, 0, 0)
            };
            painter.fill_rect(
                GeometryRect::new(x as f32, y as f32, 8.0, 8.0),
                &Paint::Solid(color),
            );
        }
    }
    super::super::painter::SkiaTarget::draw_parts(&mut painter)
        .rounded_coverage
        .edge_first = edge_first;
    crate::__private::begin_composition(
        &mut painter,
        GeometryRect::new(88.0, 4.0, 424.0, 392.0),
        8.0,
        crate::BackdropMaterial::new(
            6.0,
            1.0,
            Color::rgba(255, 255, 255, 0),
            Color::rgb(255, 255, 255),
        ),
        None,
        false,
    );
    if layered {
        painter.pop_layer();
    }
    let mut target = crate::test_support::drain_test_painter(painter).unwrap();
    bytes(&mut target)
}
#[test]
fn glass_reads_the_current_opacity_layer_instead_of_the_window_root() {
    let direct = production_glass_frame(false, false);
    let layered = production_glass_frame(false, true);
    let changes: Vec<_> = direct
        .chunks_exact(4)
        .zip(layered.chunks_exact(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .take(8)
        .map(|(at, (a, b))| ((at % 800, at / 800), a.to_vec(), b.to_vec()))
        .collect();
    assert!(
        direct == layered,
        "opacity1 layer retains its checkerboard input: {changes:?}"
    );
}
#[test]
fn opacity_layer_applies_the_inherited_rounded_clip_once_at_composition() {
    use crate::Painter;
    let render = |layered: bool| {
        let mut painter = crate::test_support::build_test_painter(surface());
        painter.clear_active_clip(Color::rgb(45, 45, 45));
        painter.save();
        painter.clip_rrect(GeometryRect::new(88.0, 4.0, 424.0, 392.0), 8.0);
        if layered {
            painter.push_layer(1.0);
        }
        painter.fill_rect(
            GeometryRect::new(0.0, 0.0, 800.0, 600.0),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        if layered {
            painter.pop_layer();
        }
        painter.restore();
        assert_eq!(
            super::super::painter::SkiaTarget::draw_parts(&mut painter)
                .rounded_coverage
                .clip_bytes,
            0
        );
        assert!(super::super::painter::SkiaTarget::layers(&mut painter).is_empty());
        let mut target = crate::test_support::drain_test_painter(painter).unwrap();
        bytes(&mut target)
    };
    let direct = render(false);
    let layered = render(true);
    assert!(
        direct == layered,
        "no second coverage multiplication at the inherited edge: {}",
        pixel_differences(&direct, &layered)
    );
}

#[test]
fn a_root_rounded_clip_cannot_leak_into_the_next_frame_handoff() {
    use crate::Painter;
    let state = crate::WindowPainterState::for_test_raster((800, 600));
    let mut first =
        crate::SkiaPainter::begin_test_frame_into(state, (800, 600), 1.0, Color::rgb(0, 0, 0));
    first.clip_rrect(GeometryRect::new(10.0, 10.0, 50.0, 50.0), 12.0);
    first.fill_rect(GeometryRect::new(0.0, 0.0, 800.0, 600.0), &material());
    let state = first.end_test_frame_into();
    let mut second =
        crate::SkiaPainter::begin_test_frame_into(state, (800, 600), 1.0, Color::rgb(0, 0, 0));
    let color = Color::rgb(21, 100, 201);
    second.fill_rect(
        GeometryRect::new(0.0, 0.0, 800.0, 600.0),
        &Paint::Solid(color),
    );
    let mut target = crate::test_support::drain_test_painter(second).unwrap();
    let pixels = bytes(&mut target);
    assert!(
        pixels
            .chunks_exact(4)
            .all(|pixel| pixel == [21, 100, 201, 255]),
        "the next frame paints every pixel; old clip state must not survive its lifetime"
    );
}

#[test]
fn a_large_flat_clip_fits_the_budget_without_retaining_its_whole_interior() {
    use crate::Painter;
    let target = skia_safe::surfaces::raster_n32_premul((2048, 2048)).unwrap();
    let mut painter = crate::test_support::build_test_painter(target);
    painter.clear_active_clip(Color::rgb(0, 0, 0));
    painter.clip_rrect(GeometryRect::new(16.0, 16.0, 2016.0, 2016.0), 8.0);
    painter.fill_rect(
        GeometryRect::new(0.0, 0.0, 2048.0, 2048.0),
        &Paint::Solid(Color::rgb(255, 255, 255)),
    );
    let owner = super::super::painter::SkiaTarget::draw_parts(&mut painter).rounded_coverage;
    assert!(
        owner.clip_bytes < 2 * 1024 * 1024,
        "only partial edge backing, never the flat interior image"
    );
    assert!(owner.owned_bytes() <= owner.budget);
    let mut target = crate::test_support::drain_test_painter(painter).unwrap();
    let info = ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut pixel = [0; 4];
    assert!(target.read_pixels(&info, &mut pixel, 4, (1024, 1024)));
    assert_eq!(pixel, [255; 4]);
    assert!(target.read_pixels(&info, &mut pixel, 4, (0, 0)));
    assert_eq!(
        pixel,
        [0, 0, 0, 255],
        "receiving clip still rejects outside ink"
    );
}

#[test]
fn a_scoped_clear_uses_the_same_rounded_coverage_as_opaque_paint() {
    use crate::Painter;
    let render = |clear: bool| {
        let mut painter = crate::test_support::build_test_painter(surface());
        painter.clear_active_clip(Color::rgb(0, 0, 0));
        painter.clip_rrect(GeometryRect::new(88.0, 4.0, 424.0, 392.0), 8.0);
        if clear {
            painter.clear_active_clip(Color::rgb(255, 255, 255));
        } else {
            painter.fill_rect(
                GeometryRect::new(0.0, 0.0, 800.0, 600.0),
                &Paint::Solid(Color::rgb(255, 255, 255)),
            );
        }
        let mut target = crate::test_support::drain_test_painter(painter).unwrap();
        bytes(&mut target)
    };
    let paint = render(false);
    let clear = render(true);
    let changed = paint
        .chunks_exact(4)
        .zip(clear.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        paint == clear,
        "clear cannot bypass the receiving rounded coverage: {changed} differing pixels"
    );
}

#[test]
fn a_circle_keeps_identical_scene_inputs_under_integer_placement() {
    use crate::Painter;
    let render = |offset: f32| {
        let mut painter = crate::test_support::build_test_painter(surface());
        painter.clear_active_clip(Color::rgb(245, 245, 247));
        painter.translate(32.625 + offset, 32.0);
        painter.fill_circle(
            openapp_geo::space::Point::new(9.208, 12.5),
            5.208,
            &Paint::Solid(Color::rgb(0, 105, 219)),
        );
        let mut target = crate::test_support::drain_test_painter(painter).unwrap();
        let all = bytes(&mut target);
        let mut crop = Vec::new();
        for y in 32..62 {
            let at = (y * 800 + 32 + offset as usize) * 4;
            crop.extend_from_slice(&all[at..at + 30 * 4]);
        }
        crop
    };
    let a = render(0.0);
    let b = render(150.0);
    let changed = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        a == b,
        "same local circle scene, whole placement once: {changed} differing pixels"
    );
}

#[test]
fn a_scaled_image_keeps_its_local_bytes_under_integer_placement() {
    use crate::Painter;
    let mut source = skia_safe::surfaces::raster_n32_premul((18, 18)).unwrap();
    for y in 0..18 {
        for x in 0..18 {
            let mut paint = skia_safe::Paint::default();
            paint.set_color(skia_safe::Color::from_argb(
                255,
                (x * 13) as u8,
                (y * 13) as u8,
                128,
            ));
            source
                .canvas()
                .draw_rect(Rect::from_xywh(x as f32, y as f32, 1.0, 1.0), &paint);
        }
    }
    let image = crate::Image::from_skia_image(source.image_snapshot());
    let render = |offset: f32| {
        let mut painter = crate::test_support::build_test_painter(surface());
        painter.clear_active_clip(Color::rgb(245, 245, 247));
        painter.draw_image(&image, GeometryRect::new(44.75 + offset, 41.25, 17.5, 17.5));
        let mut target = crate::test_support::drain_test_painter(painter).unwrap();
        let all = bytes(&mut target);
        let mut crop = Vec::new();
        for y in 32..72 {
            let at = (y * 800 + 32 + offset as usize) * 4;
            crop.extend_from_slice(&all[at..at + 50 * 4]);
        }
        crop
    };
    let a = render(0.0);
    let b = render(7.0);
    let changed = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        a == b,
        "same immutable image and local destination: {changed} differing pixels"
    );
}

#[test]
fn a_normalized_image_sampler_prototype_removes_integer_placement_before_evaluation() {
    let mut source = skia_safe::surfaces::raster_n32_premul((18, 18)).unwrap();
    for y in 0..18 {
        for x in 0..18 {
            let mut paint = skia_safe::Paint::default();
            paint.set_color(skia_safe::Color::from_argb(
                255,
                (x * 13) as u8,
                (y * 13) as u8,
                128,
            ));
            source
                .canvas()
                .draw_rect(Rect::from_xywh(x as f32, y as f32, 1.0, 1.0), &paint);
        }
    }
    let image = source.image_snapshot();
    let effect=skia_safe::RuntimeEffect::make_for_shader("uniform float2 placement; uniform shader material; half4 main(float2 p) { return material.eval(p - placement); }",None).unwrap();
    let render = |offset: f32, candidate: bool| {
        let mut target = surface();
        let canvas = target.canvas();
        canvas.clear(skia_safe::Color::from_rgb(245, 245, 247));
        let dst = Rect::from_xywh(44.75 + offset, 41.25, 17.5, 17.5);
        let mut paint = skia_safe::Paint::default();
        if candidate {
            let integer = (dst.left.floor(), dst.top.floor());
            let mapping = Matrix::scale_translate(
                (17.5 / 18.0, 17.5 / 18.0),
                (dst.left - integer.0, dst.top - integer.1),
            );
            let child = image
                .to_shader(
                    (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
                    skia_safe::SamplingOptions::default(),
                    Some(&mapping),
                )
                .unwrap();
            let uniforms: [u8; 8] = [integer.0.to_le_bytes(), integer.1.to_le_bytes()]
                .concat()
                .try_into()
                .unwrap();
            paint.set_shader(
                effect
                    .make_shader(
                        skia_safe::Data::new_copy(&uniforms),
                        &[skia_safe::runtime_effect::ChildPtr::Shader(child)],
                        None,
                    )
                    .unwrap(),
            );
            canvas.draw_rect(dst, &paint);
        } else {
            canvas.draw_image_rect(&image, None, dst, &paint);
        }
        let all = bytes(&mut target);
        let mut crop = Vec::new();
        for y in 32..72 {
            let at = (y * 800 + 32 + offset as usize) * 4;
            crop.extend_from_slice(&all[at..at + 50 * 4]);
        }
        crop
    };
    let a = render(0.0, true);
    let b = render(7.0, true);
    let changed = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(a==b,"normalized material coordinates remove whole placement before sampling: {changed} differing pixels");
    let native = render(0.0, false);
    let moved = render(7.0, false);
    assert!(
        native != moved,
        "the original native negative control stays sensitive"
    );
    let recipe_changes = native
        .chunks_exact(4)
        .zip(a.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    println!("normalized sampler prototype: native-reference changes={recipe_changes}; integer-placement changes={changed}");
}

#[test]
fn image_sampling_keeps_affine_material_and_receiving_clip_under_integer_placement() {
    use crate::Painter;
    let mut source = skia_safe::surfaces::raster_n32_premul((18, 18)).unwrap();
    for y in 0..18 {
        for x in 0..18 {
            let mut paint = skia_safe::Paint::default();
            paint.set_color(skia_safe::Color::from_argb(
                255,
                (x * 13) as u8,
                (y * 13) as u8,
                128,
            ));
            source
                .canvas()
                .draw_rect(Rect::from_xywh(x as f32, y as f32, 1.0, 1.0), &paint);
        }
    }
    let image = crate::Image::from_skia_image(source.image_snapshot());
    for (name, linear) in [
        ("scale", [1.25, 0.0, 0.0, 2.0]),
        ("shear", [1.0, 0.25, 0.125, 1.0]),
        ("reflection", [-1.0, 0.0, 0.0, 1.0]),
    ] {
        for clipped in [false, true] {
            let render = |offset: f32| {
                let mut painter = crate::test_support::build_test_painter(surface());
                painter.clear_active_clip(Color::rgb(245, 245, 247));
                let matrix = Matrix::new_all(
                    linear[0],
                    linear[1],
                    100.25 + offset,
                    linear[2],
                    linear[3],
                    80.5,
                    0.0,
                    0.0,
                    1.0,
                );
                super::super::painter::SkiaTarget::canvas(&mut painter)
                    .unwrap()
                    .set_matrix(&matrix.into());
                painter.save();
                if clipped {
                    painter.clip_rrect(GeometryRect::new(0.0, 0.0, 24.0, 23.0), 5.0);
                }
                painter.draw_image(&image, GeometryRect::new(2.75, 3.25, 17.5, 17.5));
                painter.restore();
                let mut target = crate::test_support::drain_test_painter(painter).unwrap();
                let all = bytes(&mut target);
                let mut crop = Vec::new();
                for y in 64..144 {
                    let at = (y * 800 + 64 + offset as usize) * 4;
                    crop.extend_from_slice(&all[at..at + 100 * 4]);
                }
                crop
            };
            let a = render(0.0);
            let b = render(150.0);
            let changed = a
                .chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert!(
                a.chunks_exact(4).any(|pixel| pixel != [245, 245, 247, 255]),
                "{name}: missing image"
            );
            assert!(
                a == b,
                "{name}, clipped={clipped}: integer placement changed {changed} pixels"
            );
        }
    }
}

#[test]
fn filled_coverage_tiles_pin_host_independent_sha256_goldens() {
    let fixtures = [
        (
            "capsule",
            [306.0, 206.0, 103.0],
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0],
            (-5, -5),
        ),
        (
            "shear",
            [340.0, 270.0, 29.0],
            [1.0, 0.125, 0.125, 1.0],
            [0.9375, 0.28125],
            (-3, -3),
        ),
        (
            "fractional-scale",
            [340.0, 270.0, 29.0],
            [1.25, 0.0, 0.0, 1.25],
            [0.8125, 0.875],
            (-3, -3),
        ),
    ];
    let mut hashes = Vec::new();
    for (name, geometry, linear, phase, origin) in fixtures {
        let kernel = kernel::Kernel::filled(geometry, linear, phase);
        let mut pixels = vec![0; TILE_BYTES];
        kernel.fill(&mut pixels, origin, (256, 256));
        assert!(
            pixels.iter().any(|p| *p > 0) && pixels.contains(&0),
            "{name}: missing shape/edge"
        );
        hashes.push((name, sha256(&pixels)));
    }
    assert_eq!(
        hashes,
        vec![
            (
                "capsule",
                "94efec1e36197ece078b06d80cff6a51f9eedccc9b06eae43ae51e8b71e8cfee".into()
            ),
            (
                "shear",
                "54a192e87093a8cf14726bc0ccf2f3d1f30eb03d9a8edf1725e24aad73170cf3".into()
            ),
            (
                "fractional-scale",
                "96204e0233fe9191526dbe8a5ac5d615abbf2c64082a4838d2a4331f20d12cb0".into()
            )
        ]
    );
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("filled-kernel-hash-candidates.txt"),
        hashes
            .iter()
            .map(|(name, hash)| format!("{name} {hash}\n"))
            .collect::<String>(),
    )
    .unwrap();
}

#[test]
fn rectangle_patterns_have_width_relative_phase_and_real_round_dots() {
    let make = |pattern| {
        kernel::Kernel::new(
            [64.0, 40.0, 0.0],
            &Stroke {
                width: 4.0,
                pattern,
                ..Default::default()
            },
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0],
        )
    };
    let dash = make(StrokePattern::Dashed);
    let dot = make(StrokePattern::Dotted);
    assert_eq!(dash.pixel(4, 0), 255);
    assert_eq!(dash.pixel(14, 0), 0);
    assert_eq!(dash.pixel(28, 0), 255);
    assert_eq!(dot.pixel(12, 0), 255);
    assert_eq!(dot.pixel(6, 0), 0);
    assert!(
        dot.pixel(13, 1) > 0 && dot.pixel(13, 1) < 255,
        "dot corner has circle coverage, not a square cap"
    );
    assert_eq!(dot.pixel(20, 20), 0);
    assert_ne!(dash.pixel(4, 0), dot.pixel(4, 0));
}
#[test]
fn rectangle_pattern_tiles_keep_the_same_phase_through_shear_and_reflection() {
    for pattern in [StrokePattern::Dashed, StrokePattern::Dotted] {
        for linear in [
            [1.0, 0.0, 0.0, 1.0],
            [1.25, 0.5, -0.25, 1.5],
            [-1.0, 0.0, 0.0, 1.0],
        ] {
            let recipe = kernel::Kernel::new(
                [64.0, 40.0, 0.0],
                &Stroke {
                    width: 4.0,
                    pattern,
                    ..Default::default()
                },
                linear,
                [0.25, 0.5],
            );
            let mut whole = vec![0; 160 * 100];
            recipe.fill(&mut whole, (-80, -20), (160, 100));
            let mut joined = vec![0; 160 * 100];
            for tx in 0..4 {
                for ty in 0..5 {
                    let mut tile = vec![0; 40 * 20];
                    recipe.fill(&mut tile, (-80 + tx * 40, -20 + ty * 20), (40, 20));
                    for y in 0..20 {
                        let row = (ty as usize * 20 + y) * 160 + tx as usize * 40;
                        joined[row..row + 40].copy_from_slice(&tile[y * 40..(y + 1) * 40]);
                    }
                }
            }
            assert_eq!(
                whole, joined,
                "{pattern:?} {linear:?}: tile seams cannot restart phase"
            );
            assert!(
                whole.iter().any(|p| *p > 0) && whole.contains(&0),
                "both ink and gaps must exist"
            );
        }
    }
}

#[test]
fn empty_rounded_clips_release_their_checkpoint_before_the_next_frame() {
    use crate::Painter;
    for rect in [
        GeometryRect::new(20.0, 20.0, 0.0, 30.0),
        GeometryRect::new(900.0, 900.0, 20.0, 20.0),
    ] {
        let state = crate::WindowPainterState::for_test_raster((800, 600));
        let mut first = crate::SkiaPainter::begin_test_frame_into(
            state,
            (800, 600),
            1.0,
            Color::rgb(12, 23, 34),
        );
        first.clip_rrect(rect, 8.0);
        first.push_layer(0.5);
        first.fill_rect(GeometryRect::new(0.0, 0.0, 800.0, 600.0), &material());
        first.pop_layer();
        let state = first.end_test_frame_into();
        let mut next = crate::SkiaPainter::begin_test_frame_into(
            state,
            (800, 600),
            1.0,
            Color::rgb(12, 23, 34),
        );
        next.fill_rect(
            GeometryRect::new(0.0, 0.0, 800.0, 600.0),
            &Paint::Solid(Color::rgb(21, 100, 201)),
        );
        let mut target = crate::test_support::drain_test_painter(next).unwrap();
        assert!(
            bytes(&mut target)
                .chunks_exact(4)
                .all(|pixel| pixel == [21, 100, 201, 255]),
            "empty clip cannot survive handoff"
        );
    }
}
#[test]
fn an_unwound_unfinished_layer_and_inner_clip_do_not_survive_frame_handoff() {
    use crate::Painter;
    let state = crate::WindowPainterState::for_test_raster((800, 600));
    let mut first =
        crate::SkiaPainter::begin_test_frame_into(state, (800, 600), 1.0, Color::rgb(12, 23, 34));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        first.clip_rrect(GeometryRect::new(10.0, 10.0, 50.0, 50.0), 12.0);
        first.push_layer(0.5);
        first.save();
        first.clip_rrect(GeometryRect::new(20.0, 20.0, 20.0, 20.0), 4.0);
        first.fill_rect(GeometryRect::new(0.0, 0.0, 800.0, 600.0), &material());
        panic!("test-only paint unwind");
    }));
    assert!(result.is_err());
    let state = first.end_test_frame_into();
    let mut next =
        crate::SkiaPainter::begin_test_frame_into(state, (800, 600), 1.0, Color::rgb(12, 23, 34));
    let coverage = super::super::painter::SkiaTarget::rounded_coverage_for_test(&next);
    assert_eq!(coverage.clip_bytes, 0);
    assert!(coverage.clips.is_empty());
    assert!(super::super::painter::SkiaTarget::layers(&mut next).is_empty());
    next.fill_rect(
        GeometryRect::new(0.0, 0.0, 800.0, 600.0),
        &Paint::Solid(Color::rgb(21, 100, 201)),
    );
    let mut target = crate::test_support::drain_test_painter(next).unwrap();
    assert!(
        bytes(&mut target)
            .chunks_exact(4)
            .all(|pixel| pixel == [21, 100, 201, 255]),
        "unwind cannot retain native clip or layer ink"
    );
}
#[test]
fn nested_unit_opacity_layers_preserve_receiving_clip_matrix_and_exact_pixels() {
    use crate::Painter;
    let render = |depth: usize| {
        let mut painter = crate::test_support::build_test_painter(surface());
        painter.clear_active_clip(Color::rgb(45, 45, 45));
        painter.save();
        painter.translate(7.0, 11.0);
        painter.scale(1.25, 1.25);
        painter.clip_rrect(GeometryRect::new(20.0, 20.0, 250.0, 190.0), 18.0);
        for _ in 0..depth {
            painter.push_layer(1.0);
        }
        painter.fill_rrect(
            GeometryRect::new(25.0, 25.0, 240.0, 180.0),
            12.0,
            &Paint::Solid(Color::rgb(21, 100, 201)),
        );
        for _ in 0..depth {
            painter.pop_layer();
        }
        painter.restore();
        assert_eq!(
            *super::super::painter::SkiaTarget::draw_parts(&mut painter).fill_pixel_count,
            240 * 180,
            "a private composition cannot duplicate public fill counters"
        );
        let mut target = crate::test_support::drain_test_painter(painter).unwrap();
        bytes(&mut target)
    };
    // Exact equality with bounded diagnostics.
    let direct = render(0);
    let layered = render(2);
    assert!(
        direct == layered,
        "nested receiving surfaces apply material and inherited coverage once: {}",
        pixel_differences(&direct, &layered)
    );
}

#[test]
fn unit_opacity_groups_keep_inherited_edge_coverage_out_of_overlapping_children() {
    use crate::Painter;
    let render = |layered: bool| {
        let mut p = crate::test_support::build_test_painter(surface());
        p.clear_active_clip(Color::rgb(45, 45, 45));
        p.save();
        p.clip_rrect(GeometryRect::new(88.0, 4.0, 424.0, 392.0), 8.0);
        if layered {
            p.push_layer(1.0);
        }
        p.fill_rect(
            GeometryRect::new(0.0, 0.0, 800.0, 600.0),
            &Paint::Solid(Color::rgb(230, 20, 30)),
        );
        p.fill_rect(
            GeometryRect::new(0.0, 0.0, 800.0, 600.0),
            &Paint::Solid(Color::rgba(20, 40, 220, 128)),
        );
        if layered {
            p.pop_layer();
        }
        p.restore();
        assert!(super::super::painter::SkiaTarget::layers(&mut p).is_empty());
        let mut target = crate::test_support::drain_test_painter(p).unwrap();
        bytes(&mut target)
    };
    let direct = render(false);
    let grouped = render(true);
    let inside = (20 * 800 + 100) * 4;
    assert_eq!(
        &direct[inside..inside + 4],
        &grouped[inside..inside + 4],
        "opaque interior keeps the child draw order"
    );
    assert!(direct!=grouped,"a group applies the inherited antialiased edge once; unit opacity cannot bypass a multi-draw group");
}

#[test]
fn unit_opacity_group_keeps_its_child_transform() {
    use crate::Painter;
    let mut p = crate::test_support::build_test_painter(surface());
    p.clear_active_clip(Color::rgb(45, 45, 45));
    p.push_layer(1.0);
    p.translate(9.0, 17.0);
    p.fill_rect(
        GeometryRect::new(5.0, 5.0, 10.0, 10.0),
        &Paint::Solid(Color::rgb(230, 20, 30)),
    );
    p.pop_layer();
    let mut target = crate::test_support::drain_test_painter(p).unwrap();
    let pixels = bytes(&mut target);
    let origin = (5 * 800 + 5) * 4;
    let translated = (22 * 800 + 14) * 4;
    assert_eq!(
        &pixels[origin..origin + 4],
        &[45, 45, 45, 255],
        "parent coordinates must stay clear"
    );
    assert_eq!(
        &pixels[translated..translated + 4],
        &[230, 20, 30, 255],
        "the child transform survives composition"
    );
}

#[test]
fn overlapping_damage_rectangles_cannot_change_translucent_rounded_edge_pixels() {
    use crate::Painter;
    let render = |damage: bool| {
        let mut p = crate::test_support::build_test_painter(surface());
        p.clear_active_clip(Color::rgb(245, 245, 247));
        if damage {
            p.clip_to_damage_rects(&[
                openapp_geo::Rect::new(240.0, 210.0, 320.0, 180.0),
                openapp_geo::Rect::new(350.0, 230.0, 80.0, 100.0),
            ]);
        }
        p.fill_rect(
            GeometryRect::new(240.0, 210.0, 320.0, 180.0),
            &Paint::Solid(Color::rgb(44, 44, 47)),
        );
        p.fill_rrect(
            GeometryRect::new(548.0, 232.0, 12.0, 146.0),
            6.0,
            &Paint::Solid(Color::rgba(255, 255, 255, 15)),
        );
        p.fill_rrect(
            GeometryRect::new(548.0, 232.0, 12.0, 111.02084),
            6.0,
            &Paint::Solid(Color::rgba(255, 255, 255, 120)),
        );
        let mut target = crate::test_support::drain_test_painter(p).unwrap();
        bytes(&mut target)
    };
    let direct = render(false);
    let clipped = render(true);
    assert!(
        direct == clipped,
        "a fully containing integer damage union changes no material or coverage: {}",
        pixel_differences(&direct, &clipped)
    );
}

#[test]
fn owned_layer_cost_and_window_relative_storage_are_measured_without_a_latency_gate() {
    use super::super::painter::SkiaTarget;
    use crate::Painter;
    let mut report = String::new();
    for size in [(320, 220), (1000, 700)] {
        for depth in [1, 3] {
            let mut samples = Vec::new();
            let bytes = (size.0 as usize)
                .checked_mul(size.1 as usize)
                .unwrap()
                .checked_mul(4)
                .unwrap();
            for _ in 0..20 {
                let state = crate::WindowPainterState::for_test_raster(size);
                let mut p = crate::SkiaPainter::begin_test_frame_into(
                    state,
                    size,
                    1.0,
                    Color::rgb(12, 23, 34),
                );
                let start = std::time::Instant::now();
                for _ in 0..depth {
                    p.push_layer(0.75);
                }
                assert_eq!(SkiaTarget::layers(&mut p).len(), depth);
                for layer in SkiaTarget::layers(&mut p).iter() {
                    assert_eq!(
                        (layer.surface.width(), layer.surface.height()),
                        (size.0 as i32, size.1 as i32),
                        "backing follows the receiving window, never shape extent"
                    );
                }
                p.fill_rect(
                    GeometryRect::new(3.0, 5.0, 10.0, 12.0),
                    &Paint::Solid(Color::rgb(21, 100, 201)),
                );
                for _ in 0..depth {
                    p.pop_layer();
                }
                samples.push(start.elapsed().as_nanos());
                assert!(SkiaTarget::layers(&mut p).is_empty());
                let _ = p.end_test_frame_into();
            }
            samples.sort_unstable();
            report.push_str(&format!("window={size:?} depth={depth} n=20 rgba_payload_bytes={} mean_ns={} p95_ns={} max_ns={} retained_layers=0\n",bytes*depth,samples.iter().sum::<u128>()/20,samples[18],samples[19]));
        }
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("owned-layer-cost.txt"), report).unwrap();
}

#[test]
fn full_window_composite_cost_is_measured_with_exact_restore_and_no_latency_gate() {
    use crate::Painter;
    let size = (2560u32, 1600u32);
    let scale = 2.0;
    let mut samples = Vec::new();
    let mut state = crate::WindowPainterState::for_test_raster(size);
    let info = ImageInfo::new(
        (size.0 as i32, size.1 as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let read = |state: &mut crate::WindowPainterState| {
        let mut out = vec![0; size.0 as usize * size.1 as usize * 4];
        assert!(state.surface_mut_for_test().unwrap().read_pixels(
            &info,
            &mut out,
            size.0 as usize * 4,
            (0, 0)
        ));
        out
    };
    let mut seed =
        crate::SkiaPainter::begin_test_frame_into(state, size, scale, Color::rgb(12, 23, 34));
    seed.fill_rect(
        GeometryRect::new(0.0, 0.0, 1280.0, 800.0),
        &Paint::Solid(Color::rgb(21, 100, 201)),
    );
    assert!(crate::__private::prepare_overlay_target(&mut seed));
    state = seed.end_test_frame_into();
    let expected = read(&mut state);
    assert!(expected.chunks_exact(4).all(|p| p == [21, 100, 201, 255]));
    for _ in 0..30 {
        let mut p =
            crate::SkiaPainter::begin_test_frame_into(state, size, scale, Color::rgb(12, 23, 34));
        // This is the existing full restore, not a candidate rectangle route.
        let start = std::time::Instant::now();
        assert!(crate::__private::prepare_overlay_target(&mut p));
        samples.push(start.elapsed().as_nanos());
        // Dirty the composite outside a small hypothetical overlay footprint.
        // The next full restore must remove this too, not retain old pixels.
        state = p.end_test_frame_into();
        assert_eq!(read(&mut state), expected);
        let mut p =
            crate::SkiaPainter::begin_test_frame_into(state, size, scale, Color::rgb(12, 23, 34));
        assert!(crate::__private::prepare_overlay_target(&mut p));
        p.fill_rect(
            GeometryRect::new(1100.0, 700.0, 100.0, 60.0),
            &Paint::Solid(Color::rgb(230, 40, 90)),
        );
        state = p.end_test_frame_into();
        assert_ne!(read(&mut state), expected);
    }
    samples.sort_unstable();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w702");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("full-window-composite-cost.txt"),format!("logical=1280x800 scale=2 physical=2560x1600 n=30 copied_rgba_payload=16384000 mean_ns={} p95_ns={} max_ns={} exact_restores=30\n",samples.iter().sum::<u128>()/30,samples[28],samples[29])).unwrap();
}

/// A window holds the composite only while an overlay is painted: the first
/// painted frame without one gives the second window of pixels back, and an
/// overlay opening again composes over the tree exactly as the first time.
#[test]
fn composite_is_given_back_by_a_frame_without_an_overlay() {
    use crate::Painter;
    let size = (640u32, 400u32);
    let clear = Color::rgb(12, 23, 34);
    let info = ImageInfo::new(
        (size.0 as i32, size.1 as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let read = |state: &mut crate::WindowPainterState| {
        let mut out = vec![0; size.0 as usize * size.1 as usize * 4];
        assert!(state.surface_mut_for_test().unwrap().read_pixels(
            &info,
            &mut out,
            size.0 as usize * 4,
            (0, 0)
        ));
        out
    };
    let tree = |p: &mut crate::SkiaPainter| {
        p.fill_rect(
            GeometryRect::new(0.0, 0.0, 320.0, 200.0),
            &Paint::Solid(Color::rgb(21, 100, 201)),
        );
    };
    let with_overlay = |state: crate::WindowPainterState| {
        let mut p = crate::SkiaPainter::begin_test_frame_into(state, size, 2.0, clear);
        tree(&mut p);
        assert!(crate::__private::prepare_overlay_target(&mut p));
        p.fill_rect(
            GeometryRect::new(40.0, 30.0, 100.0, 60.0),
            &Paint::Solid(Color::rgb(230, 40, 90)),
        );
        p.end_test_frame_into()
    };
    let mut state = crate::WindowPainterState::for_test_raster(size);
    assert!(!state.composite_allocated_for_test());

    state = with_overlay(state);
    assert!(state.composite_allocated_for_test());
    let overlaid = read(&mut state);

    let mut p = crate::SkiaPainter::begin_test_frame_into(state, size, 2.0, clear);
    tree(&mut p);
    state = p.end_test_frame_into();
    assert!(
        !state.composite_allocated_for_test(),
        "a frame without an overlay still holds the second window of pixels"
    );
    let plain = read(&mut state);
    assert_ne!(plain, overlaid);

    state = with_overlay(state);
    assert!(state.composite_allocated_for_test());
    assert_eq!(read(&mut state), overlaid);
}

#[test]
fn region_restore_prototype_requires_old_new_damage_and_full_backdrop_transitions() {
    use crate::Painter;
    const SZ: (i32, i32) = (800, 600);
    fn image(frame: usize, transparent: bool) -> skia_safe::Image {
        let mut surface = skia_safe::surfaces::raster_n32_premul(SZ).unwrap();
        surface.canvas().clear(if transparent {
            skia_safe::Color::TRANSPARENT
        } else {
            skia_safe::Color::from_rgb(90, 120, 150)
        });
        let mut ink = skia_safe::Paint::default();
        ink.set_color(skia_safe::Color::from_rgb(
            if frame % 2 == 0 { 220 } else { 40 },
            70,
            90,
        ));
        surface
            .canvas()
            .draw_rect(skia_safe::Rect::from_xywh(640.0, 360.0, 40.0, 30.0), &ink);
        surface.image_snapshot()
    }
    fn panel(frame: usize) -> GeometryRect<Committed> {
        GeometryRect::new(if frame < 2 { 110.25 } else { 320.25 }, 80.5, 240.0, 160.0)
    }
    fn regions(
        old: usize,
        new: usize,
        omit_old: bool,
        omit_damage: bool,
    ) -> Vec<openapp_geo::Rect> {
        let mut rs = vec![openapp_geo::Rect::new(
            panel(new).origin.x - 8.0,
            72.0,
            256.0,
            177.0,
        )];
        if !omit_old {
            rs.push(openapp_geo::Rect::new(
                panel(old).origin.x - 8.0,
                72.0,
                256.0,
                177.0,
            ));
        }
        if !omit_damage {
            rs.push(openapp_geo::Rect::new(640.0, 360.0, 40.0, 30.0));
        }
        rs
    }
    fn composite(
        mut surface: Surface,
        store: &skia_safe::Image,
        frame: usize,
        rs: Option<&[openapp_geo::Rect]>,
        src: bool,
    ) -> Surface {
        let canvas = surface.canvas();
        let count = canvas.save();
        if let Some(rs) = rs {
            let mut region = skia_safe::Region::new();
            for r in rs {
                region.op_rect(
                    skia_safe::IRect::new(
                        r.origin.x.floor() as i32,
                        r.origin.y.floor() as i32,
                        (r.origin.x + r.size.width).ceil() as i32,
                        (r.origin.y + r.size.height).ceil() as i32,
                    ),
                    skia_safe::region::RegionOp::Union,
                );
            }
            canvas.clip_region(&region, Some(skia_safe::ClipOp::Intersect));
        }
        let mut overwrite = skia_safe::Paint::default();
        if src {
            overwrite.set_blend_mode(skia_safe::BlendMode::Src);
        }
        canvas.draw_image(store, (0.0, 0.0), Some(&overwrite));
        canvas.restore_to_count(count);
        let mut p = crate::test_support::build_test_painter(surface);
        p.save();
        if let Some(rs) = rs {
            p.clip_to_damage_rects(rs);
        }
        if frame < 3 {
            p.fill_rect(
                GeometryRect::new(0.0, 0.0, 800.0, 600.0),
                &Paint::Solid(Color::rgba(0, 0, 0, 90)),
            );
            p.fill_rrect(
                panel(frame),
                17.0,
                &Paint::Solid(Color::rgba(210, 220, 230, 230)),
            );
            p.stroke_rrect(
                panel(frame),
                17.0,
                &Paint::Solid(Color::rgb(40, 60, 80)),
                &Stroke::default(),
            );
        }
        p.restore();
        crate::test_support::drain_test_painter(p).unwrap()
    }
    fn empty() -> Surface {
        let mut s = skia_safe::surfaces::raster_n32_premul(SZ).unwrap();
        s.canvas().clear(skia_safe::Color::TRANSPARENT);
        s
    }
    for transparent in [false, true] {
        let mut actual = composite(empty(), &image(0, transparent), 0, None, true);
        for frame in 1..4 {
            let store = image(frame, transparent);
            let mut expected = composite(empty(), &store, frame, None, true);
            let rs = regions(frame - 1, frame, false, false);
            let roi = if frame == 3 {
                None
            } else {
                Some(rs.as_slice())
            };
            actual = composite(actual, &store, frame, roi, true);
            let a = bytes(&mut actual);
            let b = bytes(&mut expected);
            let changed = a
                .chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(
                changed, 0,
                "exact prototype: transparent={transparent},frame={frame}"
            );
        }
        // Each omission must fail against the SAME full reference.
        let store = image(2, transparent);
        let mut expected = composite(empty(), &store, 2, None, true);
        let expected = bytes(&mut expected);
        for (name, old, damage, src) in [
            ("old footprint", true, false, true),
            ("tree damage", false, true, true),
            ("Src overwrite", false, false, false),
        ] {
            if name == "Src overwrite" && !transparent {
                continue;
            }
            let previous = composite(empty(), &image(1, transparent), 1, None, true);
            let rs = regions(1, 2, old, damage);
            let mut wrong = composite(previous, &store, 2, Some(&rs), src);
            assert!(
                bytes(&mut wrong) != expected,
                "{name}: missing region/overwrite escaped the prototype oracle"
            );
        }
        let previous = composite(empty(), &image(2, transparent), 2, None, true);
        let store = image(3, transparent);
        let rs = regions(2, 3, false, false);
        let mut wrong = composite(previous, &store, 3, Some(&rs), true);
        let mut full = composite(empty(), &store, 3, None, true);
        assert!(
            bytes(&mut wrong) != bytes(&mut full),
            "backdrop removal requires full restoration, not card-only regions"
        );
    }
}

#[test]
fn warm_clip_preflight_reuses_geometry_without_baking_its_parent_mask() {
    fn scene(
        cache: &mut RoundedCoverage,
        parent: GeometryRect<Committed>,
        matrix: Matrix,
    ) -> Vec<u8> {
        cache.finish_clips();
        let mut target = surface();
        let canvas = target.canvas();
        canvas.clear(skia_safe::Color::TRANSPARENT);
        canvas.set_matrix(&matrix.into());
        let baseline = canvas.save();
        cache.clip(canvas, parent, 17.0);
        canvas.save();
        cache.clip(canvas, geometry(), 29.0);
        let tint = skia_safe::Paint::new(skia_safe::Color4f::new(0.2, 0.4, 0.8, 0.6), None);
        cache.submit(canvas, |canvas| {
            canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &tint);
        });
        canvas.restore_to_count(baseline);
        cache.restore_clips(canvas.save_count());
        assert_eq!(cache.clip_bytes, 0);
        assert!(cache.clips.is_empty());
        assert!(cache.owned_bytes() <= cache.budget);
        bytes(&mut target)
    }
    let parent = GeometryRect::new(80.25, 50.5, 220.0, 180.0);
    for matrix in [
        Matrix::new_identity(),
        Matrix::scale((1.25, 1.25)),
        Matrix::new_all(-1.0, 0.0, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
    ] {
        let mut cache = RoundedCoverage::new();
        let cold = scene(&mut cache, parent, matrix);
        assert!(cold.chunks_exact(4).any(|p| p[3] > 0));
        let rasterizations = cache.preflight_rasterizations + cache.misses;
        assert!(rasterizations > 0);
        let warm = scene(&mut cache, parent, matrix);
        assert_eq!(cold, warm, "warm nested clipping retains exact coverage");
        assert_eq!(
            (cache.preflight_rasterizations + cache.misses),
            rasterizations,
            "warm preflight must reuse the intrinsic coverage raster"
        );
    }
    let mut cache = RoundedCoverage::new();
    let original = scene(&mut cache, parent, Matrix::new_identity());
    let rasterizations = cache.preflight_rasterizations + cache.misses;
    let moved = GeometryRect::new(92.25, 50.5, 220.0, 180.0);
    let actual = scene(&mut cache, moved, Matrix::new_identity());
    assert_ne!(original, actual, "parent placement changes actual clipping");
    assert_eq!(
        (cache.preflight_rasterizations + cache.misses),
        rasterizations,
        "integer placement and parent composition do not rerasterize geometry"
    );
    let fresh = scene(&mut RoundedCoverage::new(), moved, Matrix::new_identity());
    assert_eq!(
        actual, fresh,
        "cached child coverage must not contain an old parent mask"
    );
    cache.tiles.clear();
    cache.tile_bytes = 0;
    let evicted = scene(&mut cache, moved, Matrix::new_identity());
    assert_eq!(actual, evicted, "eviction cannot change pixels");
    assert!((cache.preflight_rasterizations + cache.misses) > rasterizations);
}

#[test]
fn direct_square_fills_and_flat_tiles_match_the_tiled_material_and_nested_clip_reference() {
    let g = GeometryRect::<Committed>::new(24.0, 16.0, 510.0, 360.0);
    let gradient = Paint::LinearGradient(crate::LinearGradient {
        start: openapp_geo::space::Point::new(24.0, 16.0),
        end: openapp_geo::space::Point::new(534.0, 376.0),
        stops: vec![
            (0.0, Color::rgba(255, 0, 0, 190)),
            (1.0, Color::rgba(0, 0, 255, 120)),
        ],
    });
    for matrix in [
        Matrix::new_identity(),
        Matrix::translate((0.25, 0.5)),
        Matrix::scale((1.25, 1.25)),
        Matrix::new_all(-1.0, 0.0, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
        Matrix::new_all(1.0, 0.125, 0.0, 0.125, 1.0, 0.0, 0.0, 0.0, 1.0),
    ] {
        for radius in [0.0, 17.0] {
            for nested in [false, true] {
                for paint in [&material(), &gradient] {
                    let scene = |force_tiled| {
                        let mut target = surface();
                        let canvas = target.canvas();
                        canvas.clear(skia_safe::Color::from_argb(255, 30, 70, 90));
                        canvas.clip_rect(
                            Rect::from_xywh(80.0, 10.0, 440.0, 500.0),
                            None,
                            Some(false),
                        );
                        canvas.set_matrix(&matrix.into());
                        let mut cache = RoundedCoverage::new();
                        cache.force_tiled_fill = force_tiled;
                        if nested {
                            cache.clip(canvas, GeometryRect::new(50.0, 30.0, 480.0, 380.0), 29.0);
                        }
                        let before = cache.misses;
                        cache.draw_fill(
                            canvas,
                            g,
                            radius,
                            paint,
                            &mut crate::GradientCache::new(4),
                            &mut crate::EffectCache::new(4),
                        );
                        (bytes(&mut target), cache.misses - before)
                    };
                    let (actual, work) = scene(false);
                    let (reference, old_work) = scene(true);
                    assert_eq!(
                        actual, reference,
                        "radius={radius}, nested={nested}, matrix={matrix:?}"
                    );
                    if matrix == Matrix::new_identity() && radius == 0.0 {
                        assert_eq!(work, 0, "integer square fills allocate no coverage tiles");
                        assert!(old_work > 0, "reference actually exercises the tiled path");
                    }
                }
            }
        }
    }
    // A rounded f32 multiplication is not proof of an integer device edge.
    let mut target = surface();
    let fractional = GeometryRect::<Committed>::new(0.0, 0.0, 255.99998, 120.0);
    target.canvas().scale((1.0000001, 1.0));
    assert!(coverage_plan(target.canvas(), fractional, 0.0, None)
        .unwrap()
        .opaque
        .is_none());
}

#[test]
fn opaque_clip_shortcuts_match_tiled_coverage_and_restore_parent_state() {
    // Compare against the original tiled algorithm, including fractional,
    // reflected and rotated geometry, parent AA, damage and save restoration.
    for matrix in [
        Matrix::new_identity(),
        Matrix::scale((1.25, 1.25)),
        Matrix::new_all(-1.0, 0.0, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
        Matrix::rotate_deg(7.0),
    ] {
        for radius in [0.0, 17.0] {
            for offset in [0.0, 0.25] {
                for damage in [
                    Rect::from_xywh(180.0, 160.0, 80.0, 25.0),
                    Rect::from_xywh(80.0, 70.0, 250.0, 180.0),
                ] {
                    let scene = |force_tiled| {
                        let mut target = surface();
                        let canvas = target.canvas();
                        canvas.clear(skia_safe::Color::TRANSPARENT);
                        let mut cache = RoundedCoverage::new();
                        cache.force_tiled_clip = force_tiled;
                        let base = canvas.save();
                        canvas.clip_rect(damage, None, Some(false));
                        canvas.set_matrix(&matrix.into());
                        cache.clip(canvas, GeometryRect::new(90.25, 80.5, 300.0, 240.0), 23.0);
                        let parent_depth = canvas.save();
                        cache.clip(
                            canvas,
                            GeometryRect::new(100.0 + offset, 90.0 + offset, 240.0, 210.0),
                            radius,
                        );
                        let paint = skia_safe::Paint::new(
                            skia_safe::Color4f::new(0.2, 0.4, 0.8, 0.6),
                            None,
                        );
                        cache.submit(canvas, |c| {
                            c.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &paint);
                        });
                        canvas.restore_to_count(parent_depth);
                        cache.restore_clips(canvas.save_count());
                        cache.submit(canvas, |c| {
                            c.draw_rect(Rect::from_xywh(90.0, 80.0, 30.0, 30.0), &paint);
                        });
                        canvas.restore_to_count(base);
                        cache.restore_clips(canvas.save_count());
                        assert_eq!(cache.clip_bytes, 0);
                        assert!(cache.clips.is_empty());
                        bytes(&mut target)
                    };
                    assert_eq!(
                        scene(false),
                        scene(true),
                        "radius={radius} offset={offset} damage={damage:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn opaque_receiving_clip_needs_no_coverage_backing() {
    let mut target = surface();
    let canvas = target.canvas();
    let mut cache = RoundedCoverage::new();
    canvas.clip_rect(
        Rect::from_xywh(100.0, 100.0, 400.0, 60.0),
        None,
        Some(false),
    );
    let depth = canvas.save_count();
    cache.clip(canvas, GeometryRect::new(20.25, 20.5, 600.0, 400.0), 30.0);
    assert_eq!(canvas.save_count(), depth);
    assert_eq!(cache.preflight_rasterizations, 0);
    assert_eq!(cache.misses, 0);
    assert_eq!(cache.clip_bytes, 0);
    assert!(cache.clips.is_empty());
}

#[test]
fn opaque_receiving_clip_cost() {
    for force_tiled in [true, false] {
        let mut target = surface();
        let canvas = target.canvas();
        let mut cache = RoundedCoverage::new();
        cache.force_tiled_clip = force_tiled;
        canvas.clip_rect(
            Rect::from_xywh(100.0, 100.0, 400.0, 60.0),
            None,
            Some(false),
        );
        let mut samples = Vec::new();
        for i in 0..110 {
            let depth = canvas.save();
            let start = std::time::Instant::now();
            cache.clip(canvas, GeometryRect::new(20.25, 20.5, 600.0, 400.0), 30.0);
            let elapsed = start.elapsed().as_nanos();
            canvas.restore_to_count(depth);
            cache.restore_clips(canvas.save_count());
            if i >= 10 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        eprintln!(
            "opaque clip tiled={force_tiled}: median={} ns, p90={} ns",
            samples[50], samples[90]
        );
    }
}

#[test]
fn rounded_fill_interior_matches_tiled_material_without_allocating_coverage() {
    let gradient = Paint::LinearGradient(crate::LinearGradient {
        start: openapp_geo::space::Point::new(0.0, 0.0),
        end: openapp_geo::space::Point::new(600.0, 400.0),
        stops: vec![
            (0.0, Color::rgba(255, 0, 0, 190)),
            (1.0, Color::rgba(0, 0, 255, 120)),
        ],
    });
    for matrix in [
        Matrix::new_identity(),
        Matrix::translate((0.25, 0.5)),
        Matrix::scale((1.25, 1.25)),
        Matrix::new_all(-1.0, 0.0, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
        Matrix::new_all(1.0, 0.125, 0.0, 0.125, 1.0, 0.0, 0.0, 0.0, 1.0),
    ] {
        for nested in [false, true] {
            for paint in [&material(), &gradient] {
                let scene = |force_tiled| {
                    let mut target = surface();
                    let canvas = target.canvas();
                    canvas.clear(skia_safe::Color::from_argb(255, 30, 70, 90));
                    canvas.clip_rect(
                        Rect::from_xywh(180.0, 160.0, 100.0, 60.0),
                        None,
                        Some(false),
                    );
                    canvas.set_matrix(&matrix.into());
                    let mut cache = RoundedCoverage::new();
                    cache.force_tiled_fill = force_tiled;
                    if nested {
                        cache.clip(canvas, GeometryRect::new(100.25, 90.5, 350.0, 200.0), 35.0);
                    }
                    let before = cache.misses;
                    cache.draw_fill(
                        canvas,
                        GeometryRect::new(20.0, 20.0, 600.0, 400.0),
                        30.0,
                        paint,
                        &mut crate::GradientCache::new(4),
                        &mut crate::EffectCache::new(4),
                    );
                    (bytes(&mut target), cache.misses - before)
                };
                let (actual, misses) = scene(false);
                let (reference, old_misses) = scene(true);
                assert_eq!(actual, reference, "matrix={matrix:?}, nested={nested}");
                assert_eq!(misses, 0, "an opaque interior needs no shape tiles");
                assert!(old_misses > 0, "the reference uses the original tiled fill");
            }
        }
    }
}

#[test]
fn rounded_operations_cost() {
    for (label, g, radius) in [
        ("field", GeometryRect::new(20.0, 20.0, 480.0, 40.0), 6.0),
        (
            "fractional",
            GeometryRect::new(20.25, 20.5, 480.0, 40.0),
            6.0,
        ),
        ("panel", GeometryRect::new(20.0, 20.0, 600.0, 400.0), 12.0),
    ] {
        for operation in [
            "border",
            "fill",
            "clip",
            "native_border",
            "native_fill",
            "native_clip",
        ] {
            let mut target = surface();
            let mut cache = RoundedCoverage::new();
            let mut gradients = crate::GradientCache::new(4);
            let mut effects = crate::EffectCache::new(4);
            let paint = material();
            let stroke = Stroke::default();
            let mut samples = Vec::new();
            for i in 0..110 {
                let canvas = target.canvas();
                canvas.clear(skia_safe::Color::TRANSPARENT);
                let depth = canvas.save();
                let start = std::time::Instant::now();
                match operation {
                    "border" => cache.draw(
                        canvas,
                        g,
                        radius,
                        &paint,
                        &stroke,
                        (&mut gradients, &mut effects),
                    ),
                    "fill" => {
                        cache.draw_fill(canvas, g, radius, &paint, &mut gradients, &mut effects)
                    }
                    "clip" => cache.clip(canvas, g, radius),
                    _ => {
                        let rrect = skia_safe::RRect::new_rect_xy(
                            Rect::from_xywh(g.origin.x, g.origin.y, g.size.width, g.size.height),
                            radius,
                            radius,
                        );
                        if operation == "native_clip" {
                            canvas.clip_rrect(rrect, None, true);
                        } else {
                            let native = if operation == "native_border" {
                                paint_convert::normalized_stroke_paint(
                                    &paint,
                                    &stroke,
                                    &mut gradients,
                                    &Matrix::new_identity(),
                                    &mut effects,
                                )
                            } else {
                                paint_convert::normalized_fill_paint(
                                    &paint,
                                    &mut gradients,
                                    Some(g),
                                    &Matrix::new_identity(),
                                    &mut effects,
                                )
                            };
                            canvas.draw_rrect(rrect, &native);
                        }
                    }
                }
                let ns = start.elapsed().as_nanos();
                canvas.restore_to_count(depth);
                cache.restore_clips(canvas.save_count());
                if i == 0 {
                    eprintln!("ROUND {label} {operation} cold_ns={ns}");
                }
                if i >= 10 {
                    samples.push(ns);
                }
            }
            samples.sort_unstable();
            eprintln!(
                "ROUND {label} {operation} median_ns={} p90_ns={} misses={}",
                samples[50], samples[90], cache.misses
            );
            std::hint::black_box(bytes(&mut target));
        }
    }
}

#[test]
fn sparse_strokes_and_cached_clip_regions_match_original_submissions() {
    let gradient = Paint::LinearGradient(crate::LinearGradient {
        start: openapp_geo::space::Point::new(0.0, 0.0),
        end: openapp_geo::space::Point::new(600.0, 400.0),
        stops: vec![
            (0.0, Color::rgba(255, 0, 0, 190)),
            (1.0, Color::rgba(0, 0, 255, 120)),
        ],
    });
    for matrix in [
        Matrix::new_identity(),
        Matrix::scale((1.25, 1.25)),
        Matrix::rotate_deg(11.0),
        Matrix::new_all(-1.0, 0.125, 700.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
    ] {
        for width in [0.5, 1.0, 7.5] {
            for clipped in [false, true] {
                for damage in [false, true] {
                    for paint in [
                        &material(),
                        &Paint::Solid(Color::rgb(15, 120, 210)),
                        &gradient,
                    ] {
                        let scene = |reference| {
                            let mut target = surface();
                            let canvas = target.canvas();
                            canvas.clear(skia_safe::Color::from_argb(255, 30, 70, 90));
                            let mut cache = RoundedCoverage::new();
                            cache.force_tiled_fill = reference;
                            cache.force_tiled_clip = reference;
                            if damage {
                                canvas.clip_rect(
                                    Rect::from_xywh(77.0, 63.0, 313.0, 215.0),
                                    None,
                                    Some(false),
                                );
                            }
                            canvas.set_matrix(&matrix.into());
                            let depth = canvas.save();
                            if clipped {
                                cache.clip(
                                    canvas,
                                    GeometryRect::new(70.25, 45.5, 340.0, 270.0),
                                    29.0,
                                );
                            }
                            cache.draw(
                                canvas,
                                GeometryRect::new(60.25, 40.5, 400.0, 310.0),
                                17.0,
                                paint,
                                &Stroke {
                                    width,
                                    ..Default::default()
                                },
                                (
                                    &mut crate::GradientCache::new(4),
                                    &mut crate::EffectCache::new(4),
                                ),
                            );
                            canvas.restore_to_count(depth);
                            cache.restore_clips(canvas.save_count());
                            assert_eq!(cache.clip_bytes, 0);
                            assert!(cache.owned_bytes() <= cache.budget);
                            bytes(&mut target)
                        };
                        let actual = scene(false);
                        let reference = scene(true);
                        let differences: Vec<_> = actual
                            .chunks_exact(4)
                            .zip(reference.chunks_exact(4))
                            .enumerate()
                            .filter(|(_, (a, b))| a != b)
                            .take(8)
                            .collect();
                        assert!(differences.is_empty(),"matrix={matrix:?} width={width} clipped={clipped} first differences={differences:?}");
                    }
                }
            }
        }
    }
}

fn cold_cases() -> [(&'static str, GeometryRect<Committed>, f32, Matrix); 5] {
    [
        (
            "field",
            GeometryRect::new(20.0, 20.0, 480.0, 40.0),
            6.0,
            Matrix::new_identity(),
        ),
        (
            "fractional",
            GeometryRect::new(20.25, 20.5, 480.0, 40.0),
            6.0,
            Matrix::new_identity(),
        ),
        (
            "panel",
            GeometryRect::new(20.0, 20.0, 600.0, 400.0),
            12.0,
            Matrix::new_identity(),
        ),
        (
            "panel_2x",
            GeometryRect::new(10.0, 10.0, 300.0, 200.0),
            12.0,
            Matrix::scale((2.0, 2.0)),
        ),
        (
            "panel_skew",
            GeometryRect::new(20.0, 20.0, 600.0, 400.0),
            12.0,
            Matrix::new_all(1.0, 0.125, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
        ),
    ]
}

/// Cold cost: every sample uses a fresh coverage owner, so each draw
/// rasterizes its tiles. `kernel` times only the per-pixel coverage fill of
/// the same tiles; the remainder is image/region bookkeeping and submission.
#[test]
fn rounded_cold_cost() {
    let n = crate::test_samples(31);
    for (label, g, radius, matrix) in cold_cases() {
        for operation in ["border", "fill", "clip", "nested_clip"] {
            let mut target = surface();
            let paint = material();
            let stroke = Stroke::default();
            let mut samples = Vec::with_capacity(n);
            let mut kernel_samples = Vec::with_capacity(n);
            let mut tile_samples = Vec::with_capacity(n);
            let mut tiles = 0;
            for _ in 0..n {
                let canvas = target.canvas();
                canvas.clear(skia_safe::Color::TRANSPARENT);
                let depth = canvas.save();
                canvas.set_matrix(&matrix.into());
                let mut cache = RoundedCoverage::new();
                let mut gradients = crate::GradientCache::new(4);
                let mut effects = crate::EffectCache::new(4);
                let start = std::time::Instant::now();
                match operation {
                    "border" => cache.draw(
                        canvas,
                        g,
                        radius,
                        &paint,
                        &stroke,
                        (&mut gradients, &mut effects),
                    ),
                    "fill" => {
                        cache.draw_fill(canvas, g, radius, &paint, &mut gradients, &mut effects)
                    }
                    "clip" => cache.clip(canvas, g, radius),
                    _ => {
                        // A rounded parent whose edge crosses the child: the
                        // child's tiles compose with the parent mask.
                        cache.clip(
                            canvas,
                            GeometryRect::new(
                                g.origin.x + 4.0,
                                g.origin.y - 6.0,
                                g.size.width - 8.0,
                                g.size.height + 12.0,
                            ),
                            radius * 2.0,
                        );
                        canvas.save();
                        cache.clip(canvas, g, radius);
                    }
                }
                samples.push(start.elapsed().as_nanos());
                tiles = cache.misses;
                canvas.restore_to_count(depth);
                cache.restore_clips(canvas.save_count());
                // Same tiles, kernel fill only.
                let canvas = target.canvas();
                let depth = canvas.save();
                canvas.set_matrix(&matrix.into());
                let declaration = (operation == "border").then_some(&stroke);
                let plan = coverage_plan(canvas, g, radius, declaration).expect("visible plan");
                canvas.restore_to_count(depth);
                let mut pixels = vec![0; TILE_BYTES];
                let start = std::time::Instant::now();
                for iy in plan.first_y..plan.last_y {
                    for ix in plan.first_x..plan.last_x {
                        let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                        if plan
                            .kernel
                            .fully_covers(origin, (TILE as usize, TILE as usize))
                        {
                            continue;
                        }
                        plan.kernel
                            .fill(&mut pixels, origin, (TILE as usize, TILE as usize));
                        std::hint::black_box(&pixels);
                    }
                }
                kernel_samples.push(start.elapsed().as_nanos());
                // Same tiles through the cache: kernel + image + metadata.
                let mut fresh = RoundedCoverage::new();
                let start = std::time::Instant::now();
                for iy in plan.first_y..plan.last_y {
                    for ix in plan.first_x..plan.last_x {
                        let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                        if plan
                            .kernel
                            .fully_covers(origin, (TILE as usize, TILE as usize))
                        {
                            continue;
                        }
                        let key = TileKey {
                            recipe: plan.recipe.clone(),
                            x: ix,
                            y: iy,
                        };
                        std::hint::black_box(fresh.tile(key, &plan.kernel, origin));
                    }
                }
                tile_samples.push(start.elapsed().as_nanos());
            }
            samples.sort_unstable();
            kernel_samples.sort_unstable();
            tile_samples.sort_unstable();
            eprintln!(
                "COLD {label} {operation} tiles={tiles} median_us={:.1} p90_us={:.1} kernel_median_us={:.1} tile_median_us={:.1}",
                samples[n / 2] as f64 / 1e3,
                samples[n * 9 / 10] as f64 / 1e3,
                kernel_samples[n / 2] as f64 / 1e3,
                tile_samples[n / 2] as f64 / 1e3,
            );
            std::hint::black_box(bytes(&mut target));
        }
    }
}

#[test]
fn row_span_regions_equal_sequential_unions() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n) as i32
    };
    for case in 0..200 {
        let mut rows = Vec::new();
        let mut template: Vec<(i32, i32)> = Vec::new();
        for y in 0..64 {
            // Repeat the previous row often, so vertical merging is exercised.
            if next(3) != 0 || template.is_empty() {
                template = (0..next(4))
                    .map(|_| {
                        let left = next(80) - 8;
                        (left, left + 1 + next(40))
                    })
                    .collect();
            }
            if next(9) == 0 {
                rows.push((y, Vec::new()));
            } else {
                rows.push((y, template.clone()));
            }
        }
        let mut sequential = skia_safe::Region::new();
        for (y, spans) in &rows {
            for &(left, right) in spans {
                sequential.op_rect(
                    skia_safe::IRect::new(left, *y, right, y + 1),
                    skia_safe::region::RegionOp::Union,
                );
            }
        }
        let built = region_from_row_spans(rows.into_iter());
        assert!(built == sequential, "case {case}");
    }
}

#[test]
fn full_rect_scan_matches_per_pixel_scan() {
    fn per_pixel(pixels: &[u8]) -> (Vec<[u16; 4]>, [u16; 4]) {
        let mut rects: Vec<[u16; 4]> = Vec::new();
        let mut support = [TILE as u16, TILE as u16, 0, 0];
        for y in 0..TILE as usize {
            let mut x = 0;
            while x < TILE as usize {
                if pixels[y * TILE as usize + x] > 0 {
                    support[0] = support[0].min(x as u16);
                    support[1] = support[1].min(y as u16);
                    support[2] = support[2].max((x + 1) as u16);
                    support[3] = support[3].max((y + 1) as u16);
                }
                if pixels[y * TILE as usize + x] != 255 {
                    x += 1;
                    continue;
                }
                let left = x;
                while x < TILE as usize && pixels[y * TILE as usize + x] == 255 {
                    x += 1;
                }
                support[2] = support[2].max(x as u16);
                if let Some(last) = rects
                    .last_mut()
                    .filter(|r| r[0] == left as u16 && r[2] == x as u16 && r[3] == y as u16)
                {
                    last[3] = (y + 1) as u16;
                } else {
                    rects.push([left as u16, y as u16, x as u16, (y + 1) as u16]);
                }
            }
        }
        if support[2] == 0 {
            support = [0; 4];
        }
        (rects, support)
    }
    for (w, h, r, phase) in [
        (600.0, 400.0, 12.0, [0.0, 0.0]),
        (480.0, 40.0, 6.0, [0.25, 0.5]),
        (30.0, 300.0, 15.0, [0.75, 0.125]),
        (2.0, 2.0, 1.0, [0.5, 0.5]),
    ] {
        let kernel = kernel::Kernel::filled([w, h, r], [1.0, 0.0, 0.0, 1.0], phase);
        for origin in [(-1, -1), (-200, -1), (100, 150), (-128, 300), (5000, 5000)] {
            let mut pixels = vec![0; TILE_BYTES];
            kernel.fill(&mut pixels, origin, (TILE as usize, TILE as usize));
            assert_eq!(
                full_rects(&pixels),
                per_pixel(&pixels),
                "{w}x{h} r={r} {origin:?}"
            );
        }
    }
    // A non-convex row pattern keeps the same run order and merging.
    let mut pixels = vec![0; TILE_BYTES];
    for y in 10..20 {
        for x in (5..60).chain(100..130) {
            pixels[y * TILE as usize + x] = 255;
        }
        pixels[y * TILE as usize + 70] = 7;
    }
    assert_eq!(full_rects(&pixels), per_pixel(&pixels));
}

#[test]
fn word_byte_search_matches_bytewise_search() {
    let mut state = 0xD1B5_4A32_D192_ED03u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let classes = [Byte::Zero, Byte::NonZero, Byte::Full, Byte::NotFull];
    for case in 0..2000 {
        let len = (next() % 40) as usize + if case % 3 == 0 { 256 } else { 0 };
        let row: Vec<u8> = (0..len)
            .map(|_| match next() % 5 {
                0 => 0,
                1 => 255,
                2 => 1,
                3 => 254,
                _ => (next() % 256) as u8,
            })
            .collect();
        for class in classes {
            for from in 0..=len {
                let expected = (from..len).find(|&i| class.matches(row[i]));
                assert_eq!(class.find(&row, from), expected, "case={case} from={from}");
            }
            let expected = (0..len).rev().find(|&i| class.matches(row[i]));
            assert_eq!(class.rfind(&row), expected, "case={case} rfind");
        }
    }
}

/// A rounded clip that only borrows cached tiles is charged for what it keeps
/// alive — one shared buffer per partial tile — not a construction's worth
/// for every tile under it. The over-charge used to evict the tiles a frame
/// was drawing with, on every frame: a page of panels under a scroll clip
/// rebuilt its coverage each repaint.
#[test]
fn a_borrowing_clip_does_not_evict_the_tiles_the_frame_draws_with() {
    let mut target = skia_safe::surfaces::raster_n32_premul((2048, 2048)).unwrap();
    let mut cache = RoundedCoverage::new();
    let shapes = |cache: &mut RoundedCoverage, canvas: &Canvas| {
        for i in 0..100 {
            cache.draw(
                canvas,
                GeometryRect::new(20.0, 20.0, 40.0 + i as f32, 30.0),
                6.0,
                &material(),
                &Stroke::default(),
                (
                    &mut crate::GradientCache::new(4),
                    &mut crate::EffectCache::new(4),
                ),
            );
        }
    };
    shapes(&mut cache, target.canvas());
    let frame = |cache: &mut RoundedCoverage, target: &mut Surface| {
        let canvas = target.canvas();
        canvas.save();
        cache.clip(canvas, GeometryRect::new(16.0, 16.0, 2000.0, 1500.0), 12.0);
        let charged = cache.clip_bytes;
        shapes(cache, canvas);
        canvas.restore();
        cache.restore_clips(canvas.save_count());
        charged
    };
    // First frame: the clip's own edge tiles enter the cache.
    let charged = frame(&mut cache, &mut target);
    // 8 x 6 tiles under the clip, 24 of them on its outline, plus the
    // per-row metadata of its 6 tile rows.
    assert!(
        charged <= 24 * (TILE_BYTES + 256) + 6 * TILE as usize * 64 + TILE_BYTES + 8192,
        "the clip is charged per partial tile it retains: {charged}"
    );
    let warm = cache.misses;
    for _ in 0..3 {
        frame(&mut cache, &mut target);
    }
    assert_eq!(
        cache.misses, warm,
        "a steady frame under a rounded clip must not rebuild coverage"
    );
    assert_eq!(cache.clip_bytes, 0);
    assert!(cache.owned_bytes() <= cache.budget);
}

fn noise(width: i32, height: i32, mut seed: u32) -> skia_safe::Image {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let alpha = if index % 3 == 0 { 255 } else { seed >> 24 };
        for (channel, shift) in [0u32, 8, 16].into_iter().enumerate() {
            pixel[channel] = (((seed >> shift) & 255) * alpha / 255) as u8;
        }
        pixel[3] = alpha as u8;
    }
    let info = ImageInfo::new_n32_premul((width, height), None);
    skia_safe::images::raster_from_data(
        &info,
        skia_safe::Data::new_copy(&pixels),
        (width * 4) as usize,
    )
    .unwrap()
}
/// Tiles as the cache builds them for a mix of shapes: fills and strokes,
/// whole and fractional placement, small, tile-crossing and rotated.
fn sample_tiles() -> Vec<(TileKey, Vec<u8>)> {
    let mut tiles = Vec::new();
    let mut matrices = vec![
        Matrix::new_identity(),
        Matrix::scale((2.0, 2.0)),
        Matrix::translate((0.37, 0.61)),
        Matrix::rotate_deg(11.0),
    ];
    matrices[1].post_translate((0.25, 0.5));
    for matrix in matrices {
        for (w, h, radius) in [
            (340.0, 270.0, 29.0),
            (12.0, 110.0, 6.0),
            (499.0, 34.0, 3.5),
            (300.0, 300.0, 0.0),
            (90.0, 90.0, 45.0),
        ] {
            for stroke in [
                None,
                Some(Stroke::default().with_width(1.0)),
                Some(Stroke::default().with_width(7.5)),
            ] {
                let mut target = surface();
                target.canvas().set_matrix(&matrix.into());
                let Some(plan) = coverage_plan(
                    target.canvas(),
                    GeometryRect::new(31.0, 17.0, w, h),
                    radius,
                    stroke.as_ref(),
                ) else {
                    continue;
                };
                for iy in plan.first_y..plan.last_y {
                    for ix in plan.first_x..plan.last_x {
                        let mut pixels = vec![0u8; TILE_BYTES];
                        plan.kernel.fill(
                            &mut pixels,
                            (plan.left + ix * TILE, plan.top + iy * TILE),
                            (TILE as usize, TILE as usize),
                        );
                        tiles.push((
                            TileKey {
                                recipe: plan.recipe.clone(),
                                x: ix,
                                y: iy,
                            },
                            pixels,
                        ));
                    }
                }
            }
        }
    }
    assert!(tiles.len() > 100, "sample holds {} tiles", tiles.len());
    tiles
}
#[test]
fn a_compressed_tile_returns_every_byte_of_its_coverage() {
    let mut stored = 0;
    let mut tiles = sample_tiles();
    // Coverage with no repeated margin at all, and uniform coverage.
    let mut seed = 7u32;
    let dense: Vec<u8> = (0..TILE_BYTES)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    let key = tiles[0].0.clone();
    tiles.push((key.clone(), dense));
    tiles.push((key.clone(), vec![0; TILE_BYTES]));
    tiles.push((key, vec![255; TILE_BYTES]));
    for (key, pixels) in &tiles {
        let mask = TileMask::compress(pixels);
        stored += mask.bytes();
        let mut expanded = vec![1u8; TILE_BYTES];
        mask.expand(&mut expanded);
        assert!(&expanded == pixels, "expand differs for {key:?}");
        for (x, y) in [
            (0usize, 0usize),
            (255, 255),
            (0, 255),
            (255, 0),
            (17, 200),
            (128, 3),
        ] {
            assert_eq!(
                mask.sample(x, y),
                pixels[y * 256 + x],
                "sample {x},{y} {key:?}"
            );
        }
        for (y, from, len) in [
            (0usize, 0usize, 256usize),
            (255, 100, 156),
            (31, 250, 6),
            (90, 0, 1),
        ] {
            let mut row = vec![9u8; len];
            mask.copy_row(y, from, &mut row);
            assert!(
                row == pixels[y * 256 + from..y * 256 + from + len],
                "row {y} from {from} for {key:?}"
            );
        }
    }
    // The repeated margins are most of every axis-aligned tile.
    assert!(
        stored * 4 < tiles.len() * TILE_BYTES,
        "{stored} bytes stored for {} tiles",
        tiles.len()
    );
}
#[test]
fn a_compressed_tile_composites_like_the_whole_tile_image() {
    // The stored rectangle sampled with clamping against the whole tile
    // sampled with decal, as the coverage of a translucent draw clipped to
    // the tile, over a noisy destination.
    let background = noise(800, 600, 0x9e37_79b9);
    let info = ImageInfo::new(
        (TILE, TILE),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    let paint = skia_safe::Paint::new(skia_safe::Color4f::new(0.1, 0.6, 0.9, 0.7), None);
    let render = |shader: skia_safe::Shader, at: (i32, i32)| {
        let mut target = surface();
        let canvas = target.canvas();
        let mut source = skia_safe::Paint::default();
        source.set_blend_mode(skia_safe::BlendMode::Src);
        canvas.draw_image(&background, (0, 0), Some(&source));
        canvas.save();
        canvas.clip_irect(skia_safe::IRect::from_xywh(at.0, at.1, TILE, TILE), None);
        canvas.clip_shader(shader, Some(skia_safe::ClipOp::Intersect));
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 800.0, 600.0), &paint);
        canvas.restore();
        bytes(&mut target)
    };
    let mut checked = 0;
    for (index, (key, pixels)) in sample_tiles().into_iter().enumerate() {
        if index % 3 != 0 {
            continue;
        }
        let at = (37 + (index as i32 % 5) * 61, 23 + (index as i32 % 7) * 29);
        let whole =
            skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(&pixels), 256)
                .unwrap()
                .to_shader(
                    (skia_safe::TileMode::Decal, skia_safe::TileMode::Decal),
                    skia_safe::SamplingOptions::default(),
                    Some(&Matrix::translate((at.0 as f32, at.1 as f32))),
                )
                .unwrap();
        let mask = TileMask::compress(&pixels);
        assert!(
            render(mask.shader((at.0 as f32, at.1 as f32)), at) == render(whole, at),
            "compressed tile composites differently: {key:?}"
        );
        checked += 1;
    }
    assert!(checked > 40);
}
#[test]
fn stroke_pieces_hold_every_supported_pixel_and_draw_like_the_whole_tile() {
    let background = noise(800, 600, 0x51ed_270b);
    let info = ImageInfo::new(
        (TILE, TILE),
        skia_safe::ColorType::Alpha8,
        skia_safe::AlphaType::Premul,
        None,
    );
    let paint = skia_safe::Paint::new(skia_safe::Color4f::new(0.8, 0.2, 0.3, 0.6), None);
    let mut checked = 0;
    let mut stored = 0;
    for (index, (key, pixels)) in sample_tiles().into_iter().enumerate() {
        if key.recipe.kind != ShapeKind::StrokedRoundedRect {
            continue;
        }
        let spans: Vec<(i32, Vec<(i32, i32)>)> = pixels
            .chunks_exact(TILE as usize)
            .enumerate()
            .map(|(y, row)| {
                let spans = row_runs(row, Byte::NonZero, Byte::Zero)
                    .map(|(left, right)| {
                        (
                            (left as i32 - STROKE_RUN_GUARD).max(0),
                            (right as i32 + STROKE_RUN_GUARD).min(TILE),
                        )
                    })
                    .collect();
                (y as i32, spans)
            })
            .collect();
        let pieces = stroke_pieces(&pixels, &spans);
        // Every supported pixel is in exactly one piece, with its own byte.
        let mut rebuilt = vec![0u8; TILE_BYTES];
        let mut seen = vec![false; TILE_BYTES];
        for piece in &pieces {
            let (w, h) = (piece.image.width(), piece.image.height());
            stored += (w * h) as usize;
            let piece_info = ImageInfo::new(
                (w, h),
                skia_safe::ColorType::Alpha8,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut block = vec![0u8; (w * h) as usize];
            assert!(piece.image.read_pixels(
                &piece_info,
                &mut block,
                w as usize,
                (0, 0),
                skia_safe::image::CachingHint::Allow
            ));
            for y in 0..h {
                for x in 0..w {
                    let at = ((piece.y + y) * TILE + piece.x + x) as usize;
                    assert!(!seen[at], "pieces overlap for {key:?}");
                    seen[at] = true;
                    rebuilt[at] = block[(y * w + x) as usize];
                }
            }
        }
        for (y, row) in &spans {
            for &(left, right) in row {
                for x in left..right {
                    let at = (y * TILE + x) as usize;
                    assert!(seen[at], "supported pixel {x},{y} in no piece: {key:?}");
                }
            }
        }
        for at in 0..TILE_BYTES {
            if seen[at] {
                assert_eq!(rebuilt[at], pixels[at], "piece byte {at} differs: {key:?}");
            } else {
                assert_eq!(pixels[at], 0, "covered pixel {at} in no piece: {key:?}");
            }
        }
        // Drawn under the support, piece by piece or as one image: the same.
        let support = region_from_row_spans(spans.into_iter());
        let at = (41 + (index as i32 % 5) * 53, 19 + (index as i32 % 7) * 31);
        let render = |draw: &dyn Fn(&Canvas)| {
            let mut target = surface();
            let canvas = target.canvas();
            let mut source = skia_safe::Paint::default();
            source.set_blend_mode(skia_safe::BlendMode::Src);
            canvas.draw_image(&background, (0, 0), Some(&source));
            canvas.save();
            canvas.clip_region(&support.translated(at), Some(skia_safe::ClipOp::Intersect));
            draw(canvas);
            canvas.restore();
            bytes(&mut target)
        };
        let whole =
            skia_safe::images::raster_from_data(&info, skia_safe::Data::new_copy(&pixels), 256)
                .unwrap();
        let by_pieces = render(&|canvas| {
            for piece in &pieces {
                canvas.draw_image(
                    &piece.image,
                    ((at.0 + piece.x) as f32, (at.1 + piece.y) as f32),
                    Some(&paint),
                );
            }
        });
        let by_tile = render(&|canvas| {
            canvas.draw_image(&whole, (at.0 as f32, at.1 as f32), Some(&paint));
        });
        assert!(
            by_pieces == by_tile,
            "stroke pieces draw differently: {key:?}"
        );
        checked += 1;
    }
    assert!(checked > 40, "{checked} stroke tiles");
    assert!(
        stored * 3 < checked * TILE_BYTES,
        "{stored} bytes stored for {checked} stroke tiles"
    );
}
#[test]
fn many_bordered_boxes_fit_the_window_budget_without_rebuilding() {
    // A page of bordered rounded boxes at fractional offsets and two device
    // scales: far more distinct tiles than the budget held when every tile
    // kept all 65,536 bytes.
    let mut cache = RoundedCoverage::new();
    let mut target = skia_safe::surfaces::raster_n32_premul((2400, 1700)).unwrap();
    let mut frame = |cache: &mut RoundedCoverage| {
        let canvas = target.canvas();
        canvas.save();
        canvas.scale((2.0, 2.0));
        for i in 0..90 {
            let y = 3.0 + i as f32 * 9.137;
            let w = 380.0 + (i % 9) as f32 * 23.0;
            let rect = GeometryRect::new(
                7.3 + (i % 4) as f32 * 0.25,
                y,
                w,
                34.0 + (i % 5) as f32 * 31.0,
            );
            cache.draw_fill(
                canvas,
                rect,
                14.0,
                &Paint::Solid(Color::rgba(250, 250, 252, 255)),
                &mut crate::GradientCache::new(4),
                &mut crate::EffectCache::new(4),
            );
            cache.draw(
                canvas,
                rect,
                3.5,
                &material(),
                &Stroke::default().with_width(1.0),
                (
                    &mut crate::GradientCache::new(4),
                    &mut crate::EffectCache::new(4),
                ),
            );
        }
        canvas.restore();
    };
    frame(&mut cache);
    let tiles = cache.tiles.len();
    assert!(
        tiles * ENTRY_BYTES > BUDGET,
        "the page needs {tiles} tiles, more than dense tiles allow"
    );
    let misses = cache.misses;
    for _ in 0..3 {
        frame(&mut cache);
    }
    assert_eq!(cache.misses, misses, "a repeated frame rebuilds no tile");
    assert!(cache.owned_bytes() <= BUDGET);
    assert!(
        cache.tile_bytes * 10 < tiles * TILE_BYTES,
        "{} bytes charged for {tiles} tiles",
        cache.tile_bytes
    );
}
