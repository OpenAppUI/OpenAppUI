use super::*;

fn edge(bounds: skia_safe::IRect, alpha: Vec<u8>) -> EdgeTile {
    EdgeTile {
        bounds,
        mask: TileMask::compress(&alpha),
    }
}
fn inside(rect: skia_safe::IRect, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}
#[test]
fn tile_composition_matches_independent_dense_alpha_with_crops_and_parents() {
    let tile = skia_safe::IRect::new(-73, 41, -73 + TILE, 41 + TILE);
    let mut seed = 0x12345678_u64;
    for i in 0..128 {
        let mut pixels: Vec<u8> = (0..TILE_BYTES)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let n = seed as u8;
                match n % 4 {
                    0 => 0,
                    1 => 255,
                    _ => n,
                }
            })
            .collect();
        if i % 17 == 0 {
            pixels.fill(0);
        }
        if i % 29 == 0 {
            pixels.fill(255);
        }
        let bounds = if i % 19 == 0 {
            skia_safe::IRect::new(400, 400, 420, 420)
        } else if i % 23 == 0 {
            skia_safe::IRect::new(
                tile.left - 20,
                tile.top - 20,
                tile.right + 20,
                tile.bottom + 20,
            )
        } else {
            let x = tile.left + i % 43 - 20;
            let y = tile.top + i % 31 - 15;
            skia_safe::IRect::new(x, y, x + 1 + (i * 17) % 300, y + 1 + (i * 23) % 300)
        };
        let parent_bounds = if i % 31 == 0 {
            skia_safe::IRect::new(300, 300, 500, 500)
        } else if i % 2 == 0 {
            tile
        } else {
            skia_safe::IRect::new(
                tile.left + 13,
                tile.top + 7,
                tile.right - 11,
                tile.bottom - 3,
            )
        };
        let first =
            skia_safe::IRect::new(tile.left + 5, tile.top + 10, tile.left + 115, tile.top + 80);
        let second = skia_safe::IRect::new(
            tile.left + 150,
            tile.top + 2,
            tile.left + 240,
            tile.top + 246,
        );
        let parent_alpha: Vec<_> = (0..TILE_BYTES)
            .map(|at| {
                ((31 * (at % TILE as usize) + 17 * (at / TILE as usize) + i as usize) % 256) as u8
            })
            .collect();
        let mut full = skia_safe::Region::new();
        if i % 3 == 1 {
            full.op_rect(tile, skia_safe::region::RegionOp::Union);
        } else {
            full.op_rect(first, skia_safe::region::RegionOp::Union);
            full.op_rect(second, skia_safe::region::RegionOp::Union);
        }
        let parent = Clip {
            bounds: parent_bounds,
            edges: vec![edge(tile, parent_alpha.clone())],
            full,
            bytes: 0,
        };
        let mut expected = pixels.clone();
        for (at, value) in expected.iter_mut().enumerate() {
            let x = tile.left + (at % TILE as usize) as i32;
            let y = tile.top + (at / TILE as usize) as i32;
            let alpha = if !inside(bounds, x, y) {
                0
            } else if i % 3 == 0 {
                255
            } else if !inside(parent_bounds, x, y) {
                0
            } else if i % 3 == 1 || inside(first, x, y) || inside(second, x, y) {
                255
            } else {
                u32::from(parent_alpha[at])
            };
            *value = ((u32::from(*value) * alpha + 127) / 255) as u8;
        }
        let partial = expected.iter().any(|&v| v > 0 && v < 255);
        pixels.extend_from_slice(&[0xa5; 17]);
        assert_eq!(
            combine_tile(&mut pixels, tile, bounds, (i % 3 != 0).then_some(&parent)),
            partial,
            "case {i}"
        );
        assert_eq!(&pixels[..TILE_BYTES], expected.as_slice(), "case {i}");
        assert_eq!(&pixels[TILE_BYTES..], &[0xa5; 17]);
    }
}
#[test]
fn tile_composition_preserves_every_integer_alpha_product_and_rounding() {
    let tile = skia_safe::IRect::new(0, 0, TILE, TILE);
    let alpha: Vec<_> = (0..TILE_BYTES).map(|i| (i / TILE as usize) as u8).collect();
    let parent = Clip {
        bounds: tile,
        edges: vec![edge(tile, alpha)],
        full: skia_safe::Region::new(),
        bytes: 0,
    };
    let mut source: Vec<_> = (0..TILE_BYTES).map(|i| (i % TILE as usize) as u8).collect();
    let expected: Vec<_> = (0..TILE_BYTES)
        .map(|i| (((i % 256) as u32 * (i / 256) as u32 + 127) / 255) as u8)
        .collect();
    assert!(combine_tile(&mut source, tile, tile, Some(&parent)));
    assert_eq!(source, expected);
}
#[test]
fn row_sampling_matches_point_sampling_on_nested_masks() {
    let mut target = skia_safe::surfaces::raster_n32_premul((900, 700)).unwrap();
    let canvas = target.canvas();
    for (outer, inner, matrix) in [
        (
            (20.25, 20.5, 600.0, 400.0, 24.0),
            (24.0, 14.0, 592.0, 412.0, 12.0),
            Matrix::new_identity(),
        ),
        (
            (10.0, 10.0, 300.0, 200.0, 30.0),
            (40.5, 0.25, 200.0, 260.0, 18.0),
            Matrix::scale((2.0, 2.0)),
        ),
        (
            (30.0, 30.0, 500.0, 300.0, 40.0),
            (60.0, 50.0, 300.0, 200.0, 50.0),
            Matrix::new_all(1.0, 0.125, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0),
        ),
    ] {
        let depth = canvas.save();
        canvas.set_matrix(&matrix.into());
        let mut cache = RoundedCoverage::new();
        let rect = |(x, y, w, h, _): (f32, f32, f32, f32, f32)| {
            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(x, y, w, h)
        };
        cache.clip(canvas, rect(outer), outer.4);
        canvas.save();
        cache.clip(canvas, rect(inner), inner.4);
        for saved in &cache.clips {
            let mask = &saved.mask;
            assert!(!mask.edges.is_empty());
            let left = mask.bounds.left - 3;
            let mut row = vec![0xA5; (mask.bounds.width() + 6) as usize];
            for y in mask.bounds.top - 2..mask.bounds.bottom + 2 {
                mask.sample_row(y, left, &mut row);
                for (i, &value) in row.iter().enumerate() {
                    let x = left + i as i32;
                    assert_eq!(value, mask.sample(x, y), "x={x} y={y}");
                }
            }
        }
        canvas.restore_to_count(depth);
        cache.restore_clips(canvas.save_count());
    }
}
