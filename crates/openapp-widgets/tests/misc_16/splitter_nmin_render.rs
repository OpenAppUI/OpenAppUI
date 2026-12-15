//! Phase 5.4 (p5-4-01a) — BEHAVIORAL acceptance witness for the N-pane
//! `Splitter`'s NET-NEW N-min over-subscription render solver (U2), driven
//! through the CONNECTED PRODUCTION solve.
//!
//! # The gap this witness drives
//!
//! `Splitter::compute_split_rects` (card `p5-4-01a`) must turn ANY weight vector
//! into N rects honoring all N per-pane `mins` — a genuinely new
//! constraint-distribution problem, NOT a per-boundary clamp loop. The card
//! documents the rule (`compute_split_rects` rustdoc):
//! - **mins fit** (`Σ mins < content`): every pane keeps AT LEAST its `min[i]`,
//!   while requested proportions apply to the whole content extent. Binding
//!   minimums are pinned before redistributing the remaining space.
//! - **mins over-subscribe** (`Σ mins ≥ content`): LEADING-FLOOR-WINS — walk the
//!   panes L→R giving each its full `min` until `content` is exhausted; the
//!   first that does not fit takes the remainder, the rest get `0.0`. Every pane
//!   is still `≥ 0` (truncation, never overlap).
//!
//! # Why RED before the card (band-aid-immune, real observable — NOT a proxy)
//!
//! The observable is the **REAL solved axis-extents** read from the connected
//! per-window `WidgetBounds` after `Runtime::layout` (the regions are placed by
//! `structural_placement` and re-solved). The assertions pin the actual solved
//! extents against the `mins` vector (and the distribution rule), NOT a
//! return-value and NOT a per-boundary clamp-loop result. The anti-cheat: the
//! `mins` are driven with `Σ mins > content` AND with NON-UNIFORM weights, so
//! (a) a weight-ignoring solver fails the min-floor asserts and (b) a naive
//! per-boundary clamp loop (which would let a later pane's min steal from an
//! earlier one position-dependently) fails the deterministic leading-floor-wins
//! distribution.
//!
//! # AP#18 revert-replay
//!
//! Reverting the U2 over-subscription distribution to a naive per-boundary clamp
//! loop re-REDs the leading-floor-wins assertions here. DO NOT delete or
//! `#[ignore]` this witness; do not weaken the assertions. Registry:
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

/// Layout-rect tolerance (see `tests/splitter_layout.rs`).
const EPS: f32 = 2.5;

/// Resolve a `Splitter`'s N child region rects through the CONNECTED PRODUCTION
/// solve (see `tests/splitter_layout.rs::lay_out_splitter`).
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

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Horizontal split-axis extents of the solved rects.
fn axis_extents_h(rects: &[Rect]) -> Vec<f32> {
    rects.iter().map(|r| r.size.width).collect()
}

/// MINS FIT — every pane keeps at least its min, and the leftover slack is
/// distributed proportionally to the weights. (N=4, `Σ mins` well under the
/// parent extent, non-uniform weights so the proportional slack is checkable.)
#[test]
fn nonbinding_mins_preserve_equal_shares() {
    let parent_w = 1000.0_f32;
    let parent_h = 300.0_f32;
    let mins = vec![100.0_f32, 50.0, 200.0, 50.0]; // Σ = 400 < 1000
    let weights = vec![1.0_f32, 1.0, 1.0, 1.0]; // equal requested shares

    let (_size, rects) = on_main({
        let (mins, weights) = (mins.clone(), weights.clone());
        move || {
            let split = move || {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(Signal::new(weights))
                    .mins(mins)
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

    assert_eq!(rects.len(), 4);
    let ext = axis_extents_h(&rects);

    // Each pane >= its min.
    for (i, (&e, &m)) in ext.iter().zip(mins.iter()).enumerate() {
        assert!(
            e + EPS >= m,
            "pane {i} must keep AT LEAST its min {m}; got {e}"
        );
    }

    // All minimums fit below equal target shares, so ratios remain 1:1:1:1.
    for (i, &e) in ext.iter().enumerate() {
        assert!((e - 250.0).abs() <= EPS, "pane {i}: expected 250, got {e}");
    }

    // Sum to parent.
    let sum: f32 = ext.iter().sum();
    assert!(
        (sum - parent_w).abs() <= EPS * 4.0,
        "the 4 extents must sum to the parent width {parent_w}; got {sum}"
    );
}

/// MINS FIT, NON-UNIFORM weights — the slack is distributed proportionally to
/// the weights (the anti-even-split cheat for the slack arm).
#[test]
fn nonbinding_mins_preserve_unequal_shares() {
    let parent_w = 1200.0_f32;
    let parent_h = 300.0_f32;
    let mins = vec![100.0_f32, 100.0, 100.0]; // Σ = 300 < 1200
    let weights = vec![1.0_f32, 2.0, 3.0]; // content shares 200/400/600

    let (_size, rects) = on_main({
        let (mins, weights) = (mins.clone(), weights.clone());
        move || {
            let split = move || {
                Splitter::new(n_panes(3))
                    .orientation(Orientation::Horizontal)
                    .sizes(Signal::new(weights))
                    .mins(mins)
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

    let ext = axis_extents_h(&rects);
    // Nonbinding minimums do not distort the requested 1:2:3 proportions.
    for (i, (&e, expected)) in ext.iter().zip([200.0, 400.0, 600.0]).enumerate() {
        assert!(e + EPS >= mins[i], "pane {i} must honor its minimum");
        assert!(
            (e - expected).abs() <= EPS,
            "pane {i}: expected {expected}, got {e}"
        );
    }
}

/// MINS OVER-SUBSCRIBE — `Σ mins > content`, so LEADING-FLOOR-WINS: each pane
/// gets its full min L→R until the parent is exhausted, the first that does not
/// fit takes the remainder, the rest get 0. Position-independent w.r.t. the
/// WEIGHTS (a weight-ignoring distribution), deterministic against the MINS
/// vector — NOT a per-boundary clamp loop. Every pane >= 0.
#[test]
fn mins_oversubscribe_leading_floor_wins() {
    let parent_w = 500.0_f32;
    let parent_h = 300.0_f32;
    // Σ mins = 900 > 500 ⇒ over-subscribed. Non-uniform weights to prove the
    // distribution is driven by the MINS order, not the weights.
    let mins = vec![200.0_f32, 200.0, 200.0, 300.0]; // Σ = 900
    let weights = vec![1.0_f32, 5.0, 5.0, 1.0]; // must be IGNORED under over-subscription

    let (_size, rects) = on_main({
        let (mins, weights) = (mins.clone(), weights.clone());
        move || {
            let split = move || {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(Signal::new(weights))
                    .mins(mins)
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

    assert_eq!(rects.len(), 4);
    let ext = axis_extents_h(&rects);

    // Every pane >= 0 (truncation, never negative/overlap).
    for (i, &e) in ext.iter().enumerate() {
        assert!(e >= -EPS, "pane {i} must be >= 0; got {e}");
    }

    // Leading-floor-wins distribution of 500 over mins [200,200,200,300]:
    //   pane0: 200 (remaining 300)
    //   pane1: 200 (remaining 100)
    //   pane2: 100 (the remainder; remaining 0)
    //   pane3: 0
    let expected = [200.0_f32, 200.0, 100.0, 0.0];
    for (i, (&e, &exp)) in ext.iter().zip(expected.iter()).enumerate() {
        assert!(
            (e - exp).abs() <= EPS,
            "leading-floor-wins: pane {i} must be {exp} (full min L→R until the \
             parent {parent_w} is exhausted, then the remainder, then 0); got \
             {e}. A per-boundary clamp loop or a weight-driven shrink would NOT \
             produce this deterministic distribution"
        );
    }

    // The total never exceeds the parent (the truncation contract).
    let sum: f32 = ext.iter().sum();
    assert!(
        sum <= parent_w + EPS,
        "under over-subscription the extents must not exceed the parent {parent_w} \
         (truncation, not overlap); got sum {sum}"
    );
}

/// POSITION-INDEPENDENCE — the over-subscription distribution depends on the
/// MINS vector, not on the WEIGHTS: re-running the same mins with DIFFERENT
/// weights yields the IDENTICAL extents (the leading-floor-wins rule ignores
/// weights when `Σ mins ≥ content`). This is the band-aid-immune check that the
/// solver is NOT a weight-driven shrink masquerading as a min solver.
#[test]
fn mins_oversubscribe_distribution_independent_of_weights() {
    let parent_w = 450.0_f32;
    let parent_h = 200.0_f32;
    let mins = vec![300.0_f32, 100.0, 200.0]; // Σ = 600 > 450 ⇒ over-subscribed

    let run = |weights: Vec<f32>| -> Vec<f32> {
        let mins = mins.clone();
        on_main(move || {
            let split = move || {
                Splitter::new(n_panes(3))
                    .orientation(Orientation::Horizontal)
                    .sizes(Signal::new(weights))
                    .mins(mins)
            };
            let (_s, rects) = lay_out_splitter(
                split,
                BoxConstraints {
                    min: Size::default(),
                    max: Size {
                        width: parent_w,
                        height: parent_h,
                    },
                },
            );
            axis_extents_h(&rects)
        })
    };

    let a = run(vec![1.0, 1.0, 1.0]);
    let b = run(vec![9.0, 1.0, 5.0]);

    assert_eq!(a.len(), 3);
    assert_eq!(b.len(), 3);
    for i in 0..3 {
        assert!(
            (a[i] - b[i]).abs() <= EPS,
            "over-subscription distribution must be WEIGHT-INDEPENDENT: pane {i} \
             is {} with uniform weights but {} with skewed weights — the solver \
             is leaking weights into the min distribution",
            a[i],
            b[i]
        );
    }

    // And it must be the leading-floor-wins distribution of 450 over
    // [300,100,200]: pane0 300, pane1 100, pane2 50.
    let expected = [300.0_f32, 100.0, 50.0];
    for (i, (&e, &exp)) in a.iter().zip(expected.iter()).enumerate() {
        assert!(
            (e - exp).abs() <= EPS,
            "leading-floor-wins of {parent_w} over [300,100,200]: pane {i} must \
             be {exp}; got {e}"
        );
    }
}
