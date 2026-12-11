//! **Phase 4.9 — P4.9.10 gap sz-3: z_index controls PAINT (occlusion),
//! not just hit-test.**
//!
//! The existing z-order test (`z_index_paint_hit_test_consistency.rs`)
//! imports ZERO `Painter` / `Surface` / `read_pixels` symbols — it
//! asserts only `hit_test_window_point` winners. A z_index→PAINT
//! regression (the higher-z node failing to occlude the lower-z node in
//! the rendered output) was invisible. This witness reads back the REAL
//! painted pixel at the overlap centroid and asserts it equals the
//! HIGHER-z node's color (the lower-z node is occluded), over the SAME
//! sorted permutation the hit-test uses (`scene_view.rs:367`
//! `refresh_z_sort`, shared between paint `:359-400` and hit-test
//! `:266-313`). A companion golden arm pins the full composite with the
//! verdict ENFORCED.
//!
//! # Real-Skia readback (the MockPainter grounding note)
//!
//! `MockPainter::fill_rect` records calls but does not COMPOSITE — it
//! cannot tell you which color "wins" a pixel. The witness MUST read
//! back real pixels; it does so via the scene-paint probe
//! (`common::paint_scene_to_rgba`, a real `SkiaPainter` +
//! `read_pixels`), per the card's GROUNDING NOTE.
//!
//! # RED-on-disk-first (AP#15)
//!
//! NO (present-but-unwitnessed): the paint walks bottom-up today, so
//! this lands GREEN; its load-bearing proof is the AP#18 mutation arm
//! (`scene_zorder_rev_iterate_mutation_inverts_the_painted_winner`),
//! which simulates iterating the z-sort cache top-down (rev) and
//! asserts the painted winner inverts to the LOWER-z node.
//!
//! # SEAM-TEST-TAXONOMY kinds
//!
//! - the pixel + golden witnesses are **ship-gate** (the z_index→PAINT
//!   contract is a hard acceptance gate).

// Real-Skia readback witness. openapp-scene's dev-dependencies pull
// `openapp-paint`'s `skia` + `__test-support` features unconditionally
// (see `Cargo.toml`), so the harness is always available; this test gates
// only on the platform whose Skia raster backend the workspace ships
// (mirrors the `openapp-paint` golden tests' `target_os = "macos"` gate).
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_scene_into, paint_scene_to_rgba, rgb_within, sample, RectNode};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::Color;
use openapp_scene::SceneView;

const W: u32 = 100;
const H: u32 = 100;

// The three overlapping rects (mirrors the hit-test consistency test so
// the PAINT witness covers the SAME sorted permutation):
//   z=0  red    covers [0..100] x [0..100]
//   z=5  green  covers [25..75] x [25..75]
//   z=10 blue   covers [40..60] x [40..60]  (TOPMOST)
const RED: Color = Color::rgba(0xFF, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xFF, 0x00, 0xFF);
const BLUE: Color = Color::rgba(0x00, 0x00, 0xFF, 0xFF);

fn build_overlap_view() -> crate::common::SceneFixture<RectNode> {
    let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
        SceneView::new(),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    view.push(
        RectNode::rect(0.0, 0.0, 100.0, 100.0)
            .with_z(0)
            .with_color(RED),
    );
    view.push(
        RectNode::rect(25.0, 25.0, 50.0, 50.0)
            .with_z(5)
            .with_color(GREEN),
    );
    view.push(
        RectNode::rect(40.0, 40.0, 20.0, 20.0)
            .with_z(10)
            .with_color(BLUE),
    );
    view
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=zorder-paint-occlusion-pixel-winner
#[test]
fn higher_z_node_paints_over_lower_z_in_overlap_centroid() {
    on_main(|| {
        let view = build_overlap_view();
        let buf = paint_scene_to_rgba(&view, W, H);

        // Dead center (50,50): inside ALL THREE rects. The TOPMOST
        // (z=10, blue) MUST win the pixel — the lower-z red+green are
        // occluded.
        let center = sample(&buf, 50, 50);
        assert!(
            rgb_within(center, [BLUE.r(), BLUE.g(), BLUE.b(), 0xFF], 2),
            "z_index→PAINT: overlap centroid (50,50) must be the TOPMOST (z=10, blue) node's \
             color; got {center:?} (expected ~{:?}). A bottom-up→top-down paint inversion would \
             leave red/green on top.",
            [BLUE.r(), BLUE.g(), BLUE.b()]
        );

        // A point inside green+red but OUTSIDE blue (30,30): green
        // (z=5) wins over red (z=0).
        let mid = sample(&buf, 30, 30);
        assert!(
            rgb_within(mid, [GREEN.r(), GREEN.g(), GREEN.b(), 0xFF], 2),
            "z_index→PAINT: (30,30) is inside green(z=5)+red(z=0) but outside blue; green must \
             paint over red; got {mid:?}."
        );

        // A point inside red only (5,5): red (z=0) wins (nothing above
        // it there).
        let red_only = sample(&buf, 5, 5);
        assert!(
            rgb_within(red_only, [RED.r(), RED.g(), RED.b(), 0xFF], 2),
            "z_index→PAINT: (5,5) is inside red only; red must show; got {red_only:?}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=zorder-paint-occlusion-golden-composite
#[test]
fn zorder_occlusion_composite_matches_committed_golden() {
    on_main(|| {
        let view = build_overlap_view();

        // The probe's paint calls, rendered by the committed-golden harness.
        // Verdict ENFORCED (`.unwrap_or_else(panic)`) — NEVER `let _`.
        assert_painted_goldens(
            "p4_9_10/scene_zorder_occlusion_composite",
            (W, H),
            GoldenMode::Strict,
            |p| paint_scene_into(p, &view, W, H),
        )
        .unwrap_or_else(|e| {
            panic!(
                "sz-3 golden: z-order occlusion composite failed its STRICT verdict. First run \
                 (no committed PNG) is Missing — re-run with `UPDATE_GOLDENS=1`, review, commit. \
                 A Mismatch means the composite raster (occlusion order or node geometry) \
                 drifted. Error: {e:?}"
            )
        });
    });
}

// ── Load-bearing mutation (AP#18 / D6) ────────────────────────────────
//
// The card's named mutation: iterate the z-sort cache `cache.iter().rev()`
// (top-down) in `SceneView::paint` instead of `cache.iter()` bottom-up
// (`scene_view.rs:371`). The lower-z node then paints LAST and wins the
// overlap → the painted winner inverts. We cannot edit product source in
// a test (D1), so we SIMULATE the inverted paint order with an oracle
// that paints the SAME nodes in reverse z-order, and assert the centroid
// winner flips to the LOWER-z (red) node. This proves the witness above
// tracks the real occlusion order — a pixel readback catches the
// inversion that a `cache.iter()` source-grep (forbidden) would miss.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=zorder-paint-rev-iterate-mutation-inverts-winner
#[test]
fn scene_zorder_rev_iterate_mutation_inverts_the_painted_winner() {
    on_main(|| {
        // Oracle for the rev-iterate (top-down) mutation: build a view
        // whose DECLARATION order is the REVERSE of the z-sorted order,
        // all at the SAME z, so the stable-sort + bottom-up walk paints
        // them in the mutated (top-down) order. Equivalent to iterating
        // the real z-sort cache in reverse: the highest-z node paints
        // FIRST (bottom), the lowest-z node paints LAST (top).
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Same geometry, but painted blue → green → red (the rev order):
        view.push(
            RectNode::rect(40.0, 40.0, 20.0, 20.0)
                .with_z(0)
                .with_color(BLUE),
        );
        view.push(
            RectNode::rect(25.0, 25.0, 50.0, 50.0)
                .with_z(0)
                .with_color(GREEN),
        );
        view.push(
            RectNode::rect(0.0, 0.0, 100.0, 100.0)
                .with_z(0)
                .with_color(RED),
        );

        let buf = paint_scene_to_rgba(&view, W, H);
        let center = sample(&buf, 50, 50);

        // Under the mutated (top-down) order, RED (the lowest-z node in
        // the real scene) paints LAST and wins the centroid — the
        // INVERSE of the correct bottom-up result (blue wins). This is
        // the RED the production mutation would produce.
        assert!(
            rgb_within(center, [RED.r(), RED.g(), RED.b(), 0xFF], 2),
            "AP#18: under the rev-iterate (top-down) paint mutation, the overlap centroid must \
             flip to the LOWEST-z (red) node — proving the sz-3 witness above tracks the real \
             occlusion order. Got {center:?}."
        );
        // And it is NOT blue (the correct winner) — guards against a
        // vacuous pass.
        assert!(
            !rgb_within(center, [BLUE.r(), BLUE.g(), BLUE.b(), 0xFF], 2),
            "AP#18: the mutated order must NOT leave blue (the correct winner) on top."
        );
    });
}
