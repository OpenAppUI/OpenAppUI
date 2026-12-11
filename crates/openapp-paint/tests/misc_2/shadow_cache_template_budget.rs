//! **CPU shadow cache: rounded-rect entries do not grow with the box, and the
//! retained bytes stay under a budget with least-recently-used eviction.**
//!
//! The G73 cache stored the FULL shadow raster (interior included) of every
//! distinct box at device resolution and cleared wholesale at 32 entries, with
//! no byte bound: a window-sized container cost a window-sized bitmap, and a
//! resize sweep left up to 32 such bitmaps behind (and dropped the hot
//! entries with them at every clear).
//!
//! * A rounded-rect shadow is cached as a nine-slice TEMPLATE (corners plus
//!   one-pixel edge strips, sized by blur, radius, spread and offset), so a
//!   100×100 box and a 1000×1000 box cost the same bytes — and a resize sweep
//!   of one container leaves template-sized entries behind, not one
//!   window-sized raster per size.
//! * Across a sweep of 200 distinct general-path sizes (full rasters) the
//!   retained bytes never exceed [`ShadowCache::DEFAULT_BUDGET_BYTES`], and a
//!   shadow painted every iteration (the recently used one) survives the
//!   sweep: it is built exactly once.

#![forbid(unsafe_code)]

use openapp_paint::test_support::build_test_painter;
use openapp_paint::{Color, Painter, Path, PathBuilder, Shadow, ShadowCache};
use skia_safe::{surfaces, ImageInfo};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;

fn surface(w: i32, h: i32, scale: f32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    if scale != 1.0 {
        surface.canvas().scale((scale, scale));
    }
    surface
}

fn card_shadow() -> Shadow {
    Shadow::new(
        openapp_geo::Point::new(0.0, 4.0),
        8.0,
        Color::rgba(0x10, 0x18, 0x30, 0x66),
    )
    .with_spread(2.0)
}

/// Bytes the cache retains after one cold `draw_shadow` of a `side`² rounded
/// box at `scale`.
fn entry_bytes(side: f32, scale: f32) -> usize {
    let device = ((side + 80.0) * scale) as i32;
    let mut painter = build_test_painter(surface(device, device, scale));
    painter.draw_shadow(
        &Path::rounded_rect(Rect::new(30.0, 30.0, side, side), 12.0),
        &card_shadow(),
    );
    let cache = painter.shadow_cache();
    assert_eq!(
        (cache.blur_build_count(), cache.len()),
        (1, 1),
        "one cold draw builds one entry"
    );
    cache.bytes()
}

#[test]
fn rounded_rect_entry_bytes_do_not_grow_with_the_box() {
    for scale in [1.0, 2.0] {
        let small = entry_bytes(100.0, scale);
        let large = entry_bytes(1000.0, scale);
        assert_eq!(
            small, large,
            "at {scale}x a 1000x1000 rounded-rect shadow retains {large} bytes but a 100x100 one {small}: \
             the entry is a full-box raster, not a nine-slice template"
        );
    }
}

/// A resize sweep of one rounded container: whole-pixel sizes share ONE
/// template (it is exact for any box it stretches to); each distinct
/// sub-pixel width adds one more template-sized entry, never a box-sized one.
#[test]
fn rounded_rect_resize_sweep_retains_template_sized_entries() {
    let mut painter = build_test_painter(surface(900, 700, 1.0));
    let mut first = None;
    for i in 0..100 {
        let rect = Rect::new(30.0, 30.0, 200.0 + 6.0 * i as f32, 150.0 + 5.0 * i as f32);
        painter.draw_shadow(&Path::rounded_rect(rect, 12.0), &card_shadow());
        let cache = painter.shadow_cache();
        let per_entry = *first.get_or_insert(cache.bytes());
        assert_eq!(
            (cache.len(), cache.bytes(), cache.blur_build_count()),
            (1, per_entry, 1),
            "after {} whole-pixel sizes of one rounded container the cache holds {} entries / {} \
             bytes from {} builds; they must share one {per_entry}-byte template",
            i + 1,
            cache.len(),
            cache.bytes(),
            cache.blur_build_count()
        );
    }
    let per_entry = first.expect("swept");
    for (i, frac) in [0.25f32, 0.5, 0.75].into_iter().enumerate() {
        let rect = Rect::new(30.0, 30.0, 400.0 + frac, 300.0);
        painter.draw_shadow(&Path::rounded_rect(rect, 12.0), &card_shadow());
        let cache = painter.shadow_cache();
        // A fractional width can add one template column, never a box.
        assert!(
            cache.len() == i + 2 && cache.bytes() <= (i + 2) * per_entry * 11 / 10,
            "a sub-pixel width adds one template-sized entry: {} entries / {} bytes",
            cache.len(),
            cache.bytes()
        );
    }
}

/// A general (non-rectangular) casting path: a box with one chamfered corner,
/// `w × h` at `(x, y)`.
fn chamfered(x: f32, y: f32, w: f32, h: f32) -> Path {
    PathBuilder::new()
        .move_to(Point::new(x, y))
        .line_to(Point::new(x + w - 30.0, y))
        .line_to(Point::new(x + w, y + 30.0))
        .line_to(Point::new(x + w, y + h))
        .line_to(Point::new(x, y + h))
        .close()
        .build()
}

#[test]
fn resize_sweep_stays_under_the_byte_budget_and_keeps_the_hot_entry() {
    let budget = ShadowCache::DEFAULT_BUDGET_BYTES;
    let mut painter = build_test_painter(surface(1000, 800, 1.0));
    let hot = chamfered(20.0, 20.0, 120.0, 60.0);
    let shadow = Shadow::new(
        openapp_geo::Point::new(0.0, 2.0),
        8.0,
        Color::rgba(0, 0, 0, 0x55),
    );
    let mut peak = 0;
    for i in 0..200 {
        // The resizing container: 200 distinct sizes, up to ~880x660.
        let w = 480.0 + 2.0 * i as f32;
        let h = 260.0 + 2.0 * i as f32;
        painter.draw_shadow(&chamfered(60.0, 60.0, w, h), &shadow);
        // A static shadow painted every frame of the sweep.
        painter.draw_shadow(&hot, &shadow);
        let bytes = painter.shadow_cache().bytes();
        peak = peak.max(bytes);
        assert!(
            bytes <= budget,
            "after sweep step {i} the shadow cache holds {bytes} bytes, over the {budget}-byte budget"
        );
    }
    let builds = painter.shadow_cache().blur_build_count();
    assert_eq!(
        builds, 201,
        "200 distinct sizes plus one static shadow should build 201 rasters; {builds} means the \
         recently used static shadow was evicted and rebuilt (peak {peak} bytes)"
    );
}
