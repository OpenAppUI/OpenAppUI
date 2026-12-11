//! Phase 5.4 (p5-4-01a) — BEHAVIORAL acceptance witness for the N-pane
//! `Splitter`'s geometry core: N-child non-overlapping placement on BOTH axes,
//! driven through the CONNECTED PRODUCTION solve.
//!
//! # The gap this witness drives
//!
//! The NEW `Splitter` widget (`crates/openapp-widgets/src/splitter.rs`, card
//! `p5-4-01a`) must turn its `Signal<Vec<f32>>` of N weights into N distinct,
//! non-overlapping child regions along the split axis, each full-filling the
//! cross axis, separated by N−1 gutters — via the `compute_split_rects`-N solver
//! fed the SOLVED box by `structural_placement`, with `taffy_style_contribution` reading
//! `sizes.get()` so the placement re-solves.
//!
//! # Why RED before the card (band-aid-immune, real observable — NOT a proxy)
//!
//! The observable is the **REAL resolved region rectangles** the `Splitter`
//! produces for its N children — the per-region `Rect`s read from the connected
//! per-window `WidgetBounds` after `Runtime::layout` (the regions are placed by
//! the Splitter's `structural_placement` hook, then re-stamped Absolute by the
//! post-solve structural-placement pass and re-solved). It is NOT a
//! return-value, NOT a "the builder ran" trace, NOT a `NextWake` proxy: the
//! assertions pin (A) exactly N child rects, (B) the N rects are non-overlapping
//! along the split axis, (C) the axis-extents sum to the parent extent minus the
//! N−1 gutters (within epsilon), (D) each region full-fills the cross axis, and
//! (E) — the anti-cheat — each pane's axis-extent TRACKS its (NON-UNIFORM)
//! weight, so a maker who hard-codes an even split (ignoring `sizes`) FAILS.
//! Driving the FULL connected solve (not the `compute_split_rects` return in
//! isolation) means a maker who got `compute_split_rects` right but mis-wired
//! `structural_placement` / `taffy_style_contribution` produces correct return values but
//! wrong/stale arena rects — and this witness reads the arena.
//!
//! # De-risk-edge replay (the P4.15 trap, `architectural_debt.md:1919`)
//!
//! [`external_sizes_set_re_solves_arena_rects`] builds a `Splitter`, captures the
//! solved rects, then does an EXTERNAL `sizes.set(new_weights)` and re-solves —
//! asserting the arena rects CHANGE to track the new weights. Reverting ONLY the
//! `taffy_style_contribution` `self.sizes.get()` read (or the `Renderable::layout` swap)
//! makes the `sizes.set` mark nothing `layout_dirty`, the nothing-dirty skip
//! gate re-publishes stale rects, and this test goes RED — the exact failure
//! `architectural_debt.md:1919` names.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `structural_placement` N-push (or reverting
//! `compute_split_rects` to a binary `[Rect; 2]`) re-REDs the N-rect-count /
//! non-overlap / sum assertions here. DO NOT delete or `#[ignore]` this witness;
//! do not weaken the assertions. Registry:
//! `docs/build/phase5.4-splitter/INDEX.md` (card `p5-4-01a`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::Signal;
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Layout-rect tolerance. Taffy rounds to whole pixels by default; each split
/// boundary can drift up to ~1.0 px and the proportional product compounds at
/// most a couple of rounded boundaries across N panes, so a 2.5 px window covers
/// the placement assertions while staying tight enough to catch a genuinely
/// wrong (e.g. even-split) distribution.
const EPS: f32 = 2.5;

/// Resolve a `Splitter`'s N child region rects through the CONNECTED PRODUCTION
/// solve. Mirrors `tests/split_view_layout.rs::lay_out_split` /
/// `tests/common/mod.rs::lay_out_flex_via_production`: mounts the Splitter as a
/// `Runtime` root, runs the connected solve at viewport `c.max`, and reads each
/// declared child's resolved rect from `bounds_for_test_support`. Returns the
/// root size + the per-region rects in `Widget::children` (declaration) order.
fn lay_out_splitter(split: impl FnOnce() -> Splitter, c: BoxConstraints) -> (Size, Vec<Rect>) {
    use openapp_platform::WindowId;
    let mut runtime = openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let split = runtime.scope_run(split);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(split));
    runtime.set_root(root_id);
    runtime.layout(c.max);

    let bounds = runtime.bounds_for_test_support();
    let size = bounds.get(root_id).map(|r| r.size).unwrap_or_default();
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("Splitter root present")
        .children(&mut child_ids);
    let rects = child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect();
    (size, rects)
}

/// Build N `TestBox` leaves of identical intrinsic size (the panes' content is
/// irrelevant to the split geometry — the Splitter overrides each child's rect
/// from `compute_split_rects`).
fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// (A)+(B)+(C)+(D)+(E) — a Horizontal N=4 Splitter with NON-UNIFORM weights
/// lays out exactly 4 regions that are non-overlapping along x, full-fill the
/// cross axis (y), sum to the parent width, and each pane's WIDTH tracks its
/// weight (the anti-even-split cheat).
#[test]
fn horizontal_n4_non_overlapping_regions_track_weights() {
    let parent_w = 1000.0_f32;
    let parent_h = 400.0_f32;
    // Non-uniform weights — an even split would FAIL the per-pane-extent check.
    let weights = vec![1.0_f32, 2.0, 3.0, 4.0];
    let w_total: f32 = weights.iter().sum();

    let (_size, rects) = on_main({
        let weights = weights.clone();
        move || {
            let split = move || {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(Signal::new(weights))
            };
            lay_out_splitter(
                split,
                BoxConstraints {
                    min: Size::default(),
                    max: Size {
                        width: parent_w,
                        height: parent_h,
                    },
                },
            )
        }
    });

    // (A) exactly N=4 child rects.
    assert_eq!(
        rects.len(),
        4,
        "a Splitter over 4 panes lays out exactly 4 regions; got {}",
        rects.len()
    );

    // (B) non-overlapping along the split axis (x): each region's right edge
    // <= the next region's left edge (within EPS), AND strictly head-to-tail
    // (origins strictly increasing).
    for i in 0..rects.len() - 1 {
        let right = rects[i].origin.x + rects[i].size.width;
        assert!(
            right <= rects[i + 1].origin.x + EPS,
            "Horizontal Splitter regions must NOT overlap on x: region {i} right \
             = {right} must be <= region {} left = {} (EPS {EPS})",
            i + 1,
            rects[i + 1].origin.x
        );
        assert!(
            rects[i + 1].origin.x > rects[i].origin.x,
            "region {} must start AFTER region {i} (distinct origins)",
            i + 1
        );
    }

    // (D) cross-axis full-fill: every region spans the full parent HEIGHT and
    // sits at cross-origin 0.
    for (i, r) in rects.iter().enumerate() {
        assert!(
            (r.origin.y - 0.0).abs() <= EPS && (r.size.height - parent_h).abs() <= EPS,
            "region {i} must full-fill the cross axis (y 0..{parent_h}); got \
             origin.y={} height={}",
            r.origin.y,
            r.size.height
        );
    }

    // (C) the axis-extents sum to the parent width (no gutter configured ⇒ the
    // panes fill the whole width with no gap).
    let sum_w: f32 = rects.iter().map(|r| r.size.width).sum();
    assert!(
        (sum_w - parent_w).abs() <= EPS * rects.len() as f32,
        "the 4 region widths must sum to the parent width {parent_w} (no \
         gutters); got {sum_w}"
    );

    // (E) ANTI-CHEAT — each pane's WIDTH tracks its weight (an even split, which
    // a `sizes`-ignoring solver would produce, FAILS this).
    for (i, r) in rects.iter().enumerate() {
        let expected = parent_w * weights[i] / w_total;
        assert!(
            (r.size.width - expected).abs() <= EPS,
            "region {i}'s width must track its weight {} (≈ {expected}); got {} \
             — a weight-ignoring even split would put {} here",
            weights[i],
            r.size.width,
            parent_w / 4.0
        );
    }
}

/// (A)+(B)+(C)+(D)+(E) — the Vertical N=4 symmetric: 4 regions stacked on y,
/// non-overlapping, full-filling the cross axis (x), summing to the parent
/// height, each pane's HEIGHT tracking its weight.
#[test]
fn vertical_n4_non_overlapping_regions_track_weights() {
    let parent_w = 400.0_f32;
    let parent_h = 1000.0_f32;
    let weights = vec![4.0_f32, 1.0, 3.0, 2.0];
    let w_total: f32 = weights.iter().sum();

    let (_size, rects) = on_main({
        let weights = weights.clone();
        move || {
            let split = move || {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Vertical)
                    .sizes(Signal::new(weights))
            };
            lay_out_splitter(
                split,
                BoxConstraints {
                    min: Size::default(),
                    max: Size {
                        width: parent_w,
                        height: parent_h,
                    },
                },
            )
        }
    });

    assert_eq!(
        rects.len(),
        4,
        "Vertical Splitter over 4 panes lays out 4 regions"
    );

    // (B) non-overlapping along y + strictly head-to-tail.
    for i in 0..rects.len() - 1 {
        let bottom = rects[i].origin.y + rects[i].size.height;
        assert!(
            bottom <= rects[i + 1].origin.y + EPS,
            "Vertical Splitter regions must NOT overlap on y: region {i} bottom \
             = {bottom} must be <= region {} top = {} (EPS {EPS})",
            i + 1,
            rects[i + 1].origin.y
        );
        assert!(
            rects[i + 1].origin.y > rects[i].origin.y,
            "region {} must start BELOW region {i}",
            i + 1
        );
    }

    // (D) cross-axis full-fill: every region spans the full parent WIDTH.
    for (i, r) in rects.iter().enumerate() {
        assert!(
            (r.origin.x - 0.0).abs() <= EPS && (r.size.width - parent_w).abs() <= EPS,
            "region {i} must full-fill the cross axis (x 0..{parent_w}); got \
             origin.x={} width={}",
            r.origin.x,
            r.size.width
        );
    }

    // (C) the heights sum to the parent height.
    let sum_h: f32 = rects.iter().map(|r| r.size.height).sum();
    assert!(
        (sum_h - parent_h).abs() <= EPS * rects.len() as f32,
        "the 4 region heights must sum to the parent height {parent_h}; got {sum_h}"
    );

    // (E) ANTI-CHEAT — each pane's HEIGHT tracks its weight.
    for (i, r) in rects.iter().enumerate() {
        let expected = parent_h * weights[i] / w_total;
        assert!(
            (r.size.height - expected).abs() <= EPS,
            "region {i}'s height must track its weight {} (≈ {expected}); got {}",
            weights[i],
            r.size.height
        );
    }
}

/// (C) with gutters — a configured `divider.width` carves N−1 gutters, so the
/// axis-extents sum to the parent extent MINUS the (N−1)·gutter band, and the
/// regions are separated by exactly the gutter width.
#[test]
fn horizontal_n3_gutters_carve_n_minus_one_bands() {
    use openapp_widget::HairlineStyle;
    let parent_w = 900.0_f32;
    let parent_h = 300.0_f32;
    let gutter = 10.0_f32;

    let (_size, rects) = on_main(move || {
        let split = move || {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                // uniform weights — this test is about the gutter carve, not ratios.
                .sizes(Signal::new(vec![1.0, 1.0, 1.0]))
                .divider_style(HairlineStyle::new().thickness(gutter))
        };
        lay_out_splitter(
            split,
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: parent_w,
                    height: parent_h,
                },
            },
        )
    });

    assert_eq!(rects.len(), 3);

    // The 3 pane widths sum to parent_w MINUS the 2 gutters.
    let sum_w: f32 = rects.iter().map(|r| r.size.width).sum();
    let expected_content = parent_w - 2.0 * gutter;
    assert!(
        (sum_w - expected_content).abs() <= EPS * rects.len() as f32,
        "with a {gutter}px gutter the 3 pane widths must sum to parent_w − 2·\
         gutter = {expected_content}; got {sum_w}"
    );

    // Each inter-region gap is exactly the gutter width (region i right edge to
    // region i+1 left edge).
    for i in 0..rects.len() - 1 {
        let gap = rects[i + 1].origin.x - (rects[i].origin.x + rects[i].size.width);
        assert!(
            (gap - gutter).abs() <= EPS,
            "the gap between region {i} and {} must be the gutter width {gutter}; \
             got {gap}",
            i + 1
        );
    }
}

/// De-risk-edge replay (`architectural_debt.md:1919`, the P4.15 trap): an
/// EXTERNAL `sizes.set` AFTER a `layout` + `paint` cycle must re-solve the
/// arena rects.
///
/// **Why the paint() is load-bearing (and band-aid-immune).** The runtime's
/// nothing-dirty skip gate (`runtime.rs:6042`) re-publishes the prior bounds
/// verbatim when NO widget is `layout_dirty` AND the viewport is unchanged AND
/// a prior-frame bounds map exists. The per-widget dirty bits are cleared at
/// END OF `paint()` (`runtime.rs:7095`), NOT in `layout()`. So this test:
///   1. `layout()` (solve — every widget is dirty from `insert_dyn`),
///   2. `paint()` (clears the dirty bits → the skip gate is now ARMED),
///   3. `sizes.set([3,1])` (an EXTERNAL write at the SAME viewport),
///   4. `layout()`.
/// Step 4 re-solves ONLY if the `sizes.set` re-flipped a `layout_dirty` bit —
/// which happens ONLY if the Splitter SUBSCRIBED to `sizes` via `.get()` under
/// the per-widget tracking guard (`taffy_style_contribution` / `Renderable::layout`).
/// Reverting BOTH `sizes.get()` reads to `.peek()` removes the subscription:
/// `sizes.set` marks nothing dirty, the armed skip gate fires, the stale rects
/// are re-published, and the "pane 0 GREW" assertion goes RED — the exact
/// `architectural_debt.md:1919` failure. (Verified during authoring: with the
/// `paint()` step, peeking both edges makes this test RED; with `.get()` it is
/// GREEN. Without the `paint()` step the skip gate is never armed and the test
/// cannot distinguish the two — that was the band-aid trap this test closes.)
#[test]
fn external_sizes_set_after_paint_re_solves_arena_rects() {
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_platform::WindowId;
    let parent_w = 800.0_f32;
    let parent_h = 200.0_f32;

    let (before, after) = on_main(move || {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0]);
        let value = sizes.clone();
        let split = move || {
            Splitter::new(n_panes(2))
                .orientation(Orientation::Horizontal)
                .sizes(value.clone())
        };

        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let split = runtime.scope_run(split);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(split));
        runtime.set_root(root_id);

        let viewport = Size {
            width: parent_w,
            height: parent_h,
        };

        let read_pane0 = |runtime: &openapp_widget::Runtime| -> Rect {
            let bounds = runtime.bounds_for_test_support();
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            bounds.get(child_ids[0]).unwrap_or_default()
        };

        // (1) solve at 1:1, (2) paint to clear the dirty bits → ARM the skip
        // gate.
        runtime.layout(viewport);
        let mut mock = MockPainter::new();
        runtime.paint(&mut mock);
        let before = read_pane0(&runtime);

        // (3) EXTERNAL set: grow pane 0 to a 3:1 share. This re-solves ONLY via
        // the `sizes.get()` LayoutAffecting subscription. (4) re-layout.
        sizes.set(vec![3.0, 1.0]);
        runtime.layout(viewport);
        let after = read_pane0(&runtime);

        (before, after)
    });

    // Pane 0 was 1/2 (≈400) at 1:1; after the 3:1 set it must be 3/4 (≈600).
    assert!(
        after.size.width - before.size.width > 100.0,
        "an external `sizes.set([3,1])` (after a paint that armed the skip gate) \
         must re-solve the arena rects: pane 0 width must GROW from ≈{} (1:1) \
         toward ≈600 (3:1), but it is {} — the `sizes.get()` LayoutAffecting \
         subscription is missing, so the nothing-dirty skip gate re-published \
         the stale rects (the architectural_debt.md:1919 failure)",
        before.size.width,
        after.size.width
    );
    assert!(
        (after.size.width - parent_w * 0.75).abs() <= EPS + 2.0,
        "after `sizes.set([3,1])` pane 0 must be ≈ 3/4 of the parent width \
         ({}); got {}",
        parent_w * 0.75,
        after.size.width
    );
}
