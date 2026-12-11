//! **public-widget-API airtight — Wave 3 COVERAGE (splitter distribution,
//! broadened).**
//!
//! `apih_slider_splitter_finiteness` already pins that
//! [`Splitter::compute_split_rects`] returns FINITE, non-negative extents
//! that sum to the content for arbitrary (incl NaN / ±Inf / negative)
//! weights. This file BROADENS the distribution contract to the invariants
//! that finiteness alone does not catch — the properties an app relies on
//! for a splitter to behave like a splitter and that a future re-write of
//! `solve_axis_extents` / `compute_split_rects` could silently break while
//! staying finite:
//!
//! - **Sum-with-gutters.** With N−1 gutters of width `g`, the pane extents
//!   sum to `content = extent − (N−1)·g` (NOT the full parent) — a gutter
//!   regression that double-counted or dropped the carve would still be
//!   finite but would over/under-fill.
//! - **In-parent containment + non-overlap + gap-exactness.** Every region
//!   sits inside `[0, parent_extent]`, regions are laid head-to-tail with
//!   EXACTLY one `g`-wide gutter between adjacent panes, and the last region
//!   ends at the parent edge (gap-free tiling). Holds even at EXTREME
//!   proportions (a `1e30 : 1` weight ratio) where fp division is hostile.
//! - **Weight monotonicity.** For equal (zero) mins and no gutter, a pane
//!   with a `≥` weight gets a `≥` extent (order-preservation), and RAISING
//!   one pane's weight never SHRINKS that pane's extent (weak monotone) —
//!   the core "drag makes this side bigger" guarantee.
//!
//! Every observable is the PUBLIC `compute_split_rects` op-stream geometry
//! (parent-local `Rect`s), never a source string. The extents are read off
//! the split axis (`width` for Horizontal), so the same solver is exercised
//! for both orientations.
//!
//! Pure-compute over `f32` geometry (no skia / objc2) — the property bodies
//! are miri-viable in isolation; the `Signal`/build-arena scaffolding around
//! them is not, so they run under the normal test harness.
#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::HairlineStyle;
use openapp_widgets::{Orientation, Splitter};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box, TestBox};

fn n_panes(n: usize) -> Vec<TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Build a `Splitter` (under the ambient build arena the panes need to adopt
/// their children) and solve its parent-local region rects through the PUBLIC
/// `compute_split_rects`.
fn solve(
    weights: Vec<f32>,
    mins: Vec<f32>,
    gutter: f32,
    orientation: Orientation,
    parent: Size,
) -> Vec<Rect> {
    let n = weights.len();
    let split = openapp_widget::build_arena::paint_build(|| {
        Splitter::new(n_panes(n))
            .orientation(orientation)
            .sizes(Signal::new(weights))
            .mins(mins)
            .divider_style(HairlineStyle::new().thickness(gutter))
    });
    split.compute_split_rects(parent)
}

/// The along-split-axis `(origin, extent)` of a region rect.
fn along(orientation: Orientation, r: &Rect) -> (f32, f32) {
    match orientation {
        Orientation::Horizontal => (r.origin.x, r.size.width),
        Orientation::Vertical => (r.origin.y, r.size.height),
    }
}

fn parent_extent(orientation: Orientation, p: Size) -> f32 {
    match orientation {
        Orientation::Horizontal => p.width,
        Orientation::Vertical => p.height,
    }
}

// ── Sum-with-gutters (the gutter carve is honored, not dropped/doubled) ──

#[test]
fn splitter_extents_sum_to_content_after_gutter_carve() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let parent = Size {
                width: 1000.0,
                height: 300.0,
            };
            let gutter = 8.0;
            let n = 4;
            let rects = solve(
                vec![1.0, 2.0, 3.0, 4.0],
                vec![0.0; n],
                gutter,
                Orientation::Horizontal,
                parent,
            );
            assert_eq!(rects.len(), n);
            let content = parent.width - gutter * (n as f32 - 1.0);
            let sum: f32 = rects.iter().map(|r| r.size.width).sum();
            assert!(
                (sum - content).abs() <= 1.0,
                "extents sum {sum} must equal content {content} (parent \
                 {} − {} gutters of {gutter}); a dropped/doubled gutter carve \
                 would diverge",
                parent.width,
                n - 1,
            );
        });
    });
}

// ── In-parent containment + non-overlap + exactly-one-gutter tiling ─────

fn assert_tiled(rects: &[Rect], orientation: Orientation, parent: Size, gutter: f32, note: &str) {
    let pe = parent_extent(orientation, parent);
    let n = rects.len();
    let mut prev_end: Option<f32> = None;
    for (i, r) in rects.iter().enumerate() {
        let (o, e) = along(orientation, r);
        assert!(e >= -0.01, "{note}: pane {i} negative extent {e}");
        assert!(
            o >= -0.01 && o + e <= pe + 0.5,
            "{note}: pane {i} region [{o}, {}] escapes parent [0, {pe}]",
            o + e,
        );
        if let Some(pe_end) = prev_end {
            // Adjacent regions are separated by EXACTLY one gutter band: the
            // next origin equals the previous end + the effective gutter.
            let gap = o - pe_end;
            assert!(
                gap >= -0.01,
                "{note}: pane {i} OVERLAPS its predecessor (gap {gap} < 0)"
            );
            assert!(
                (gap - gutter).abs() <= 1.0,
                "{note}: pane {i} gap {gap} != one gutter {gutter} \
                 (regions must be head-to-tail with a single gutter band)"
            );
        }
        prev_end = Some(o + e);
    }
    // The final region ends at the parent edge — gap-free tiling.
    if let Some(end) = prev_end {
        assert!(
            (end - pe).abs() <= 1.0,
            "{note}: last region ends at {end}, not the parent edge {pe} \
             (tiling left a gap or overflowed)"
        );
    }
    assert_eq!(n, rects.len());
}

#[test]
fn splitter_extreme_ratio_stays_in_parent_and_tiles_gapfree() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let parent = Size {
                width: 900.0,
                height: 240.0,
            };
            let gutter = 6.0;
            // 1e30 : 1 : 1e-3 — a hostile ratio where naive fp division can
            // round the tiny panes to 0 and drift the tiling.
            let rects = solve(
                vec![1e30, 1.0, 1e-3],
                vec![0.0; 3],
                gutter,
                Orientation::Horizontal,
                parent,
            );
            assert_tiled(
                &rects,
                Orientation::Horizontal,
                parent,
                gutter,
                "extreme ratio H",
            );
        });
    });
}

#[test]
fn splitter_vertical_tiles_gapfree() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let parent = Size {
                width: 200.0,
                height: 1000.0,
            };
            let gutter = 4.0;
            let rects = solve(
                vec![3.0, 1.0, 2.0],
                vec![0.0; 3],
                gutter,
                Orientation::Vertical,
                parent,
            );
            assert_tiled(
                &rects,
                Orientation::Vertical,
                parent,
                gutter,
                "vertical tiling",
            );
        });
    });
}

// ── Weight order-preservation (bigger weight ⇒ bigger extent) ───────────

#[test]
fn splitter_bigger_weight_gets_bigger_extent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let parent = Size {
                width: 1000.0,
                height: 100.0,
            };
            // Ascending weights, zero mins, no gutter ⇒ ascending extents.
            let rects = solve(
                vec![1.0, 2.0, 3.0, 5.0],
                vec![0.0; 4],
                0.0,
                Orientation::Horizontal,
                parent,
            );
            let ext: Vec<f32> = rects.iter().map(|r| r.size.width).collect();
            for w in ext.windows(2) {
                assert!(
                    w[0] <= w[1] + 0.5,
                    "ascending weights must yield ascending extents; got {ext:?}"
                );
            }
        });
    });
}

// ── Weak monotonicity: raising ONE pane's weight never shrinks it ───────

#[test]
fn splitter_raising_weight_never_shrinks_that_pane() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let parent = Size {
                width: 1000.0,
                height: 100.0,
            };
            let before = solve(
                vec![1.0, 1.0, 1.0],
                vec![0.0; 3],
                0.0,
                Orientation::Horizontal,
                parent,
            );
            let after = solve(
                vec![1.0, 4.0, 1.0], // pane 1 weight raised 1 → 4
                vec![0.0; 3],
                0.0,
                Orientation::Horizontal,
                parent,
            );
            assert!(
                after[1].size.width >= before[1].size.width - 0.5,
                "raising pane 1's weight shrank its extent ({} → {})",
                before[1].size.width,
                after[1].size.width,
            );
            // ...and it must ACTUALLY grow (sanity: the solver responds to
            // weight, it is not a fixed even split).
            assert!(
                after[1].size.width > before[1].size.width + 1.0,
                "raising pane 1's weight did not grow its extent ({} → {})",
                before[1].size.width,
                after[1].size.width,
            );
        });
    });
}

// ── Proptest: order-preservation over arbitrary finite non-negative
//    weights (zero mins, no gutter). The pane with the larger weight must
//    receive the ≥ extent — an invariant a finiteness-only property misses. ─

fn nonneg_weight() -> impl Strategy<Value = f32> {
    prop_oneof![Just(0.0f32), 1e-3f32..1e6, Just(1e30f32),]
}

#[test]
fn prop_splitter_extent_order_matches_weight_order() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(nonneg_weight(), nonneg_weight(), 100.0f32..4000.0),
                |(wa, wb, parent_w)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let parent = Size {
                            width: parent_w,
                            height: 100.0,
                        };
                        let rects = solve(
                            vec![wa, wb],
                            vec![0.0, 0.0],
                            0.0,
                            Orientation::Horizontal,
                            parent,
                        );
                        prop_assert_eq!(rects.len(), 2);
                        let ea = rects[0].size.width;
                        let eb = rects[1].size.width;
                        // Both finite, both in-parent, sum to the parent.
                        prop_assert!(ea.is_finite() && eb.is_finite());
                        prop_assert!(
                            ((ea + eb) - parent_w).abs() <= 1.0,
                            "extents {}+{} != parent {}",
                            ea,
                            eb,
                            parent_w
                        );
                        // Order-preservation with a tolerance that absorbs fp
                        // rounding at extreme ratios.
                        let tol = (parent_w * 1e-3).max(0.5);
                        if wa > wb {
                            prop_assert!(
                                ea + tol >= eb,
                                "weight {} > {} but extent {} < {}",
                                wa,
                                wb,
                                ea,
                                eb
                            );
                        } else if wb > wa {
                            prop_assert!(
                                eb + tol >= ea,
                                "weight {} > {} but extent {} < {}",
                                wb,
                                wa,
                                eb,
                                ea
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("splitter weight-order property holds");
    });
}
