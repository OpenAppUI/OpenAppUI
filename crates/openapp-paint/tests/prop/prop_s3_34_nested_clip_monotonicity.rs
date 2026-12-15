//! §3.4 Painter trait — clip-stack MONOTONICITY over random rect
//! sequences (STAGE-2 robustness). Behavioral / pixel-based.
//!
//! ## What this asserts
//!
//! ARCH §3.4 / `src/painter.rs:95-99`: `clip_rect`/`clip_rrect`
//! *intersect* the current clip. Intersection is monotone non-growing:
//! after each successive clip, the set of pixels that a subsequent
//! whole-surface fill can touch is a SUBSET of the set reachable before
//! that clip. This file pins the property behaviorally — it counts
//! painted (non-background) pixels after a full-surface fill and asserts
//! the count is monotone non-increasing as more clips are pushed, over
//! randomly generated rect sequences driving a real `SkiaPainter`.
//!
//! Pixel-level (not matrix-hook) because the Painter trait deliberately
//! exposes NO clip-bounds readback — the only sanctioned observation of
//! the clip is the rendered result. That also makes this robust to the
//! clip representation (rect vs rrect vs damage-path).
//!
//! Complements `seam_temporal_clip_stack_stability` (cross-frame
//! identity of the begin-frame baseline clip) — this is within-frame
//! intersection monotonicity over random ops.
//!
//! All tests GREEN by design.

#![forbid(unsafe_code)]

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, SkiaPainter};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

const W: u32 = 48;
const H: u32 = 48;

fn make_painter() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((W as i32, H as i32), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface");
    build_test_painter(surface)
}

/// Fill the whole surface with an opaque foreground, then drain + count
/// pixels whose value is non-zero. With the test painter's transparent-
/// black default, "painted" == "non-zero alpha or color".
fn paint_full_and_count(mut p: SkiaPainter<'static>) -> usize {
    p.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgba(0xFF, 0x00, 0x00, 0xFF)),
    );
    let mut surface = drain_test_painter(p).expect("surface back");
    let snap = surface.image_snapshot();
    let info = ImageInfo::new_n32_premul((snap.width(), snap.height()), None);
    let mut buf = vec![0u8; (snap.width() * snap.height() * 4) as usize];
    let ok = snap.read_pixels(
        &info,
        &mut buf,
        (snap.width() * 4) as usize,
        (0, 0),
        skia_safe::image::CachingHint::Disallow,
    );
    assert!(ok, "readback should succeed");
    buf.chunks_exact(4)
        .filter(|c| c.iter().any(|&b| b != 0))
        .count()
}

/// A clip rect strategy biased to overlap the surface so the sequence is
/// non-vacuous most of the time, but allowed to wander partly off-canvas.
fn clip_rect_strategy() -> impl Strategy<Value = Rect> {
    (
        -8.0f32..(W as f32),
        -8.0f32..(H as f32),
        1.0f32..(W as f32 + 8.0),
        1.0f32..(H as f32 + 8.0),
    )
        .prop_map(|(x, y, w, h)| openapp_geo::space::Rect::new(x, y, w, h))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Painted-pixel count after a full fill is MONOTONE NON-INCREASING
    /// as successive `clip_rect`s are pushed. Mutating `clip_rect`'s
    /// `ClipOp` away from intersect (e.g. to replace) would let a later
    /// clip GROW the region, breaking monotonicity.
    #[test]
    fn prop_successive_clip_rects_are_monotone_non_growing(
        clips in prop::collection::vec(clip_rect_strategy(), 1..6)
    ) {
        let mut prev_count: Option<usize> = None;
        // Re-run from scratch for each prefix length so each measurement
        // is an independent full-fill under prefix[..k] clips. (We cannot
        // read pixels mid-painter without draining, which consumes it.)
        for k in 0..=clips.len() {
            let mut p = make_painter();
            for c in &clips[..k] {
                p.clip_rect(*c);
            }
            let count = paint_full_and_count(p);
            if let Some(prev) = prev_count {
                prop_assert!(
                    count <= prev,
                    "adding clip #{k} grew the painted region ({prev} -> {count}); \
                     clip_rect must intersect (monotone non-growing)"
                );
            }
            prev_count = Some(count);
        }
    }

    /// Mixing `clip_rect` and `clip_rrect` is also monotone non-growing:
    /// a rounded clip can only carve away pixels, never add them.
    #[test]
    fn prop_mixed_rect_and_rrect_clips_are_monotone_non_growing(
        clips in prop::collection::vec(
            (clip_rect_strategy(), any::<bool>(), 0.0f32..16.0),
            1..5,
        )
    ) {
        let mut prev_count: Option<usize> = None;
        for k in 0..=clips.len() {
            let mut p = make_painter();
            for (rect, rounded, radius) in &clips[..k] {
                if *rounded {
                    p.clip_rrect(*rect, *radius);
                } else {
                    p.clip_rect(*rect);
                }
            }
            let count = paint_full_and_count(p);
            if let Some(prev) = prev_count {
                prop_assert!(
                    count <= prev,
                    "adding clip #{k} grew the painted region ({prev} -> {count})"
                );
            }
            prev_count = Some(count);
        }
    }
}

/// Non-vacuity: an unclipped full fill paints (close to) the entire
/// surface, and a small clip paints strictly fewer pixels. Without this,
/// the monotonicity property could pass trivially if clipping never did
/// anything.
#[test]
fn prop_clip_actually_shrinks_painted_region() {
    let unclipped = paint_full_and_count(make_painter());
    assert!(
        unclipped >= (W * H) as usize - (W * H) as usize / 100,
        "unclipped full fill should cover ~all {} pixels, got {}",
        W * H,
        unclipped
    );

    let mut p = make_painter();
    p.clip_rect(openapp_geo::space::Rect::new(4.0, 4.0, 10.0, 10.0));
    let clipped = paint_full_and_count(p);
    assert!(
        clipped < unclipped,
        "a 10x10 clip must paint strictly fewer pixels ({clipped}) than unclipped ({unclipped})"
    );
    // And roughly the clipped area (100 px), within AA tolerance.
    assert!(
        (90..=130).contains(&clipped),
        "clipped fill should cover ~100 px (the 10x10 clip), got {clipped}"
    );
}

/// Two disjoint clips intersect to EMPTY: nothing is painted. Edge case
/// the monotonicity property's tail (count -> 0) implies but is worth a
/// crisp witness.
#[test]
fn prop_disjoint_clips_intersect_to_empty() {
    let mut p = make_painter();
    p.clip_rect(openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0));
    p.clip_rect(openapp_geo::space::Rect::new(30.0, 30.0, 10.0, 10.0)); // disjoint from the first
    let count = paint_full_and_count(p);
    assert_eq!(
        count, 0,
        "two disjoint intersecting clips leave an empty region; a full fill paints nothing"
    );
}

/// A save/restore pair scopes the clip: a clip applied inside the scope
/// does NOT survive the restore. After restore, a full fill paints the
/// whole surface again. Pins the clip half of the save/restore contract.
#[test]
fn prop_clip_is_scoped_by_save_restore() {
    let mut p = make_painter();
    p.save();
    p.clip_rect(openapp_geo::space::Rect::new(4.0, 4.0, 8.0, 8.0));
    p.restore();
    let count = paint_full_and_count(p);
    assert!(
        count >= (W * H) as usize - (W * H) as usize / 100,
        "clip applied inside a save scope must not survive restore; \
         expected ~full coverage, got {count}"
    );
}
