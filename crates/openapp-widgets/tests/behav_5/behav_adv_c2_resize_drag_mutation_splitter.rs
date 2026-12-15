//! Adversarial-conformance card **K** — C2 (mutation DURING interaction):
//! **resize-drag pane mutation on `Splitter`.**
//!
//! # The adversarial axis (census card K)
//!
//! Begin a divider drag, mutate the `sizes` `Signal<Vec<f32>>` MID-DRAG (to a
//! wild vector, to hostile non-finite / negative / wrong-length values), then
//! continue the drag. The DOCUMENTED oracle (`splitter.rs` `SplitDragState` +
//! `conserved_drag` + `compute_split_rects`):
//!
//!  - the drag is CONSERVED off the PRESS-TIME baseline (`start_sizes` captured
//!    at `MouseDown`), so a concurrent external `sizes.set` is overwritten by the
//!    next `MouseMove` — the drag's adjacent-only write off the baseline wins and
//!    EVERY non-adjacent pane returns to its baseline value;
//!  - per-pane `mins` clamps hold on the SOLVED extents;
//!  - with `collapsible`, the drag floor drops to `0` and the collapse threshold
//!    still holds under the mutation;
//!  - `compute_split_rects` stays FINITE and MONOTONE (head-to-tail,
//!    non-overlapping) even when the live signal holds `NaN` / `+Inf` / negative
//!    / wrong-length garbage (`weights_clamped` finitizes at the SSOT).
//!
//! # Why band-aid-immune (real observables — NOT proxies)
//!
//! Every assertion reads either the REAL production-solved region rects from the
//! connected arena (`bounds_for_test_support`, driven through
//! `Runtime::dispatch_event`) or the geometry SSOT `Splitter::compute_split_rects`
//! directly — never a `bool`, a return value, or a "handle fired" trace. A drag
//! that re-read the LIVE (mutated) signal instead of the captured baseline would
//! move the non-adjacent panes → RED. A missing finitize would surface a `NaN`
//! rect coordinate → RED.
//!
//! Card K, condition C2. Scope: this worktree only; the wave integrator commits.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::build_arena::detached_build;
use openapp_widget::Runtime;
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box, TestBox};

const SURFACE_W: f32 = 1000.0;
const SURFACE_H: f32 = 400.0;
/// Taffy rounds boundaries to whole pixels; a couple can each drift ~1px.
const EPS: f32 = 2.5;

fn mount_painted(
    seed: u64,
    split: impl FnOnce() -> Splitter,
    viewport: Size,
) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let split = runtime.scope_run(split);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(split));
    runtime.set_root(root_id);
    runtime.layout(viewport);
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    (runtime, root_id)
}

fn region_rects(
    runtime: &Runtime,
    root_id: WidgetId,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("Splitter root present")
        .children(&mut child_ids);
    let bounds = runtime.bounds_for_test_support();
    child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect()
}

fn n_panes(n: usize) -> Vec<TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Assert a solved region-rect vector is FINITE and MONOTONE head-to-tail
/// (each region starts at/after the previous region's end along the split
/// axis, non-negative extents). The C2 finiteness/monotonicity oracle.
fn assert_finite_monotone<S>(rects: &[openapp_geo::space::Rect<S>], horizontal: bool, label: &str) {
    let mut prev_end = f32::NEG_INFINITY;
    for (i, r) in rects.iter().enumerate() {
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "{label}: region {i} must be FINITE, got {r:?}"
        );
        assert!(
            r.size.width >= -EPS && r.size.height >= -EPS,
            "{label}: region {i} must have non-negative extent, got {r:?}"
        );
        let (start, end) = if horizontal {
            (r.origin.x, r.origin.x + r.size.width)
        } else {
            (r.origin.y, r.origin.y + r.size.height)
        };
        assert!(
            start >= prev_end - EPS,
            "{label}: region {i} must start at/after the previous region end \
             (monotone head-to-tail, no overlap): start {start} < prev_end {prev_end}"
        );
        prev_end = end;
    }
}

/// **K1 — the conserved drag off the PRESS-TIME baseline WINS over a concurrent
/// external `sizes.set` mutating even the non-adjacent panes.**
///
/// 4 even panes (250px each), grab gutter 1 (x=500). AFTER `MouseDown` captures
/// the baseline `[1,1,1,1]`, an external actor slams `sizes` to a wild vector
/// that would MASSIVELY resize the non-adjacent panes 0 and 3. The next
/// `MouseMove` recomputes the conserved adjacent-only write off the baseline, so
/// panes 0 and 3 return BYTE-UNCHANGED and only the dragged pair moves.
///
/// This is the C2 mid-interaction contract: the drag owns the weight vector for
/// its duration; the last writer of every frame is the move-off-baseline, not the
/// external mutation. (NO_SPEC — the rustdoc pins the conserved-off-baseline
/// model but does not spell out the concurrent-external-write case; this asserts
/// the most defensible coherent behavior. See the module header verdict.)
#[test]
fn conserved_drag_off_baseline_wins_over_mid_drag_external_mutation() {
    let (before, after) = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0, 1.0]);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let sizes_build = sizes.clone();
        let split = move || {
            Splitter::new(n_panes(4))
                .orientation(Orientation::Horizontal)
                .sizes(sizes_build.clone())
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x4b01, split, viewport);
        let before = region_rects(&runtime, root_id);

        // Gutter 1 sits at x=500 (between pane 1 and pane 2).
        let seam = openapp_geo::space::Point::new(500.0, SURFACE_H * 0.5);
        let moved = openapp_geo::space::Point::new(620.0, SURFACE_H * 0.5); // +120px

        // Hover, then press — MouseDown captures the baseline [1,1,1,1].
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: seam,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: seam,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // ── MID-DRAG ADVERSARIAL MUTATION ──
        // Slam the live signal to a wild vector that would blow up the
        // non-adjacent panes 0 and 3 if the drag re-read the live value.
        sizes.set(vec![50.0, 0.01, 0.01, 50.0]);

        // Continue the drag: the next MouseMove recomputes conserved off baseline.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.layout(viewport);
        (before, region_rects(&runtime, root_id))
    });

    assert_eq!(before.len(), 4);
    assert_eq!(after.len(), 4);
    assert_finite_monotone(&after, true, "K1 after mid-drag mutation");

    let delta = 120.0_f32;
    // The dragged pair moved by ~delta off the BASELINE (not off the wild
    // mid-drag values, which would have made pane 1 ≈ 0.01-weight ≈ tiny).
    assert!(
        (after[1].size.width - (before[1].size.width + delta)).abs() <= EPS + 2.0,
        "K1: pane 1 must GROW ~{delta}px off the PRESS-TIME baseline, not off the \
         mid-drag wild vector: before {}, after {}",
        before[1].size.width,
        after[1].size.width
    );
    assert!(
        (after[2].size.width - (before[2].size.width - delta)).abs() <= EPS + 2.0,
        "K1: pane 2 must SHRINK ~{delta}px off the baseline: before {}, after {}",
        before[2].size.width,
        after[2].size.width
    );

    // THE BAND-AID-IMMUNE PROOF: the non-adjacent panes 0 and 3 are
    // BYTE-UNCHANGED — the mid-drag external mutation that tried to give them
    // weight 50 was overwritten by the conserved write off the baseline.
    assert_eq!(
        before[0], after[0],
        "K1: pane 0 (non-adjacent) must be BYTE-UNCHANGED — the mid-drag external \
         sizes.set(weight=50) must be overwritten by the conserved-off-baseline move"
    );
    assert_eq!(
        before[3], after[3],
        "K1: pane 3 (non-adjacent) must be BYTE-UNCHANGED — the conserved drag reverts \
         the concurrent external write on every move"
    );
}

/// **K2a — `compute_split_rects` is finite + monotone + honors mins under a
/// HOSTILE `sizes` signal (NaN / +Inf / negative / wrong-length).**
///
/// Direct on the geometry SSOT (`compute_split_rects` is `pub`): the renderer
/// reads `sizes.peek()` through `weights_clamped`, which finitizes at the SSOT
/// (the documented `+Inf → NaN escape` closure). A pane can NEVER solve to a
/// non-finite extent regardless of what the user-owned signal holds.
#[test]
fn compute_split_rects_finite_under_hostile_sizes_signal() {
    on_main(|| {
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let mins = vec![100.0_f32, 100.0, 100.0, 100.0]; // sum 400 < content 1000

        // Case 1: every weight non-finite / negative / zero → equal-split
        // fallback atop the mins (each pane ≥ its 100px min).
        {
            let sizes: Signal<Vec<f32>> = Signal::new(vec![f32::NAN, f32::INFINITY, -5.0, 0.0]);
            let mins_c = mins.clone();
            let split = detached_build(|| {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(sizes)
                    .mins(mins_c)
            });
            let rects = split.compute_split_rects(viewport);
            assert_eq!(rects.len(), 4);
            assert_finite_monotone(&rects, true, "K2a all-hostile weights");
            for (i, r) in rects.iter().enumerate() {
                assert!(
                    r.size.width >= mins[i] - EPS,
                    "K2a: pane {i} solved width {} must honor its min {}",
                    r.size.width,
                    mins[i]
                );
            }
        }

        // Case 2: partial hostile (NaN / +Inf finitize to 0, the two finite
        // weights carry the split) — still finite, monotone, mins honored.
        {
            let sizes: Signal<Vec<f32>> = Signal::new(vec![f32::NAN, 2.0, 1.0, f32::INFINITY]);
            let mins_c = mins.clone();
            let split = detached_build(|| {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(sizes)
                    .mins(mins_c)
            });
            let rects = split.compute_split_rects(viewport);
            assert_finite_monotone(&rects, true, "K2a partial-hostile weights");
            for (i, r) in rects.iter().enumerate() {
                assert!(
                    r.size.width >= mins[i] - EPS,
                    "K2a: pane {i} solved width {} must honor its min {}",
                    r.size.width,
                    mins[i]
                );
            }
            // The finite-weighted panes (1 with weight 2, 2 with weight 1) get
            // the slack; the finitized-to-0 panes floor at their min.
            assert!(
                (rects[0].size.width - 100.0).abs() <= EPS,
                "K2a: NaN-weight pane 0 floors at its 100px min, got {}",
                rects[0].size.width
            );
            assert!(
                (rects[3].size.width - 100.0).abs() <= EPS,
                "K2a: +Inf-weight pane 3 floors at its 100px min (finitized to 0 \
                 weight — NOT a surviving +Inf that would make the extent NaN), got {}",
                rects[3].size.width
            );
        }

        // Case 3: wrong-length signal (shorter + longer than N) — reconciled to
        // N non-negative weights; finite + monotone.
        for hostile in [vec![3.0_f32], vec![1.0, 1.0, 1.0, 1.0, 9.0, 9.0]] {
            let sizes: Signal<Vec<f32>> = Signal::new(hostile);
            let mins_c = mins.clone();
            let split = detached_build(|| {
                Splitter::new(n_panes(4))
                    .orientation(Orientation::Horizontal)
                    .sizes(sizes)
                    .mins(mins_c)
            });
            let rects = split.compute_split_rects(viewport);
            assert_eq!(
                rects.len(),
                4,
                "K2a: wrong-length signal still yields N=4 rects"
            );
            assert_finite_monotone(&rects, true, "K2a wrong-length weights");
        }
    });
}

/// **K2b — a LIVE drag survives a hostile mid-drag `sizes` mutation.**
///
/// Grab a gutter, press, slam the live signal to `[NaN, NaN, NaN, NaN]` while the
/// drag is in flight, then re-solve (WITHOUT a following move — the worst case,
/// where the renderer reads the hostile signal directly). The production-solved
/// rects stay finite + monotone + min-honoring; then a following move writes a
/// clean conserved vector off the (finite) baseline.
#[test]
fn live_drag_survives_hostile_mid_drag_sizes_mutation() {
    let (mid, after) = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0, 1.0]);
        let mins = vec![80.0_f32, 80.0, 80.0, 80.0];
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let sizes_build = sizes.clone();
        let split = move || {
            Splitter::new(n_panes(4))
                .orientation(Orientation::Horizontal)
                .sizes(sizes_build.clone())
                .mins(mins)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x4b02, split, viewport);

        let seam = openapp_geo::space::Point::new(500.0, SURFACE_H * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: seam,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: seam,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // Hostile mid-drag mutation, then re-solve with the drag STILL active and
        // NO intervening move — the renderer must read the hostile signal and
        // finitize it at the SSOT.
        sizes.set(vec![f32::NAN, f32::NAN, f32::NAN, f32::NAN]);
        runtime.layout(viewport);
        let mid = region_rects(&runtime, root_id);

        // Now a real move: writes conserved off the finite baseline → clean.
        let moved = openapp_geo::space::Point::new(560.0, SURFACE_H * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.layout(viewport);
        (mid, region_rects(&runtime, root_id))
    });

    assert_finite_monotone(&mid, true, "K2b mid-drag hostile-signal solve");
    assert_finite_monotone(&after, true, "K2b post-move solve");
    // The hostile all-NaN signal finitized to an equal split (fallback) — every
    // pane finite and non-trivial.
    for (i, r) in mid.iter().enumerate() {
        assert!(
            r.size.width > EPS,
            "K2b: pane {i} must have a real finite width under the all-NaN signal \
             (equal-split fallback), got {}",
            r.size.width
        );
    }
}

/// **K3 — the `collapsible` collapse threshold (floor drops to 0) holds under a
/// mid-drag `sizes` mutation.**
///
/// 3 collapsible panes (no mins, matching the demonstrated collapse contract).
/// Grab gutter 0, press (baseline `[1,1,1]`), slam the live signal mid-drag, then
/// drag HARD LEFT past the collapse threshold. The dragged pane 0 floors at `0`
/// (the collapsible drop-to-zero), pane 1 absorbs, and the non-adjacent pane 2 is
/// byte-unchanged — all off the captured baseline, ignoring the mutation.
#[test]
fn collapse_threshold_holds_under_mid_drag_mutation() {
    let parent_w = 900.0_f32;
    let (before, after) = on_main(move || {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0]);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let sizes_build = sizes.clone();
        let split = move || {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(sizes_build.clone())
                .collapsible(true)
        };
        let viewport = Size {
            width: parent_w,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x4b03, split, viewport);
        let before = region_rects(&runtime, root_id);

        // Gutter 0 sits at x=300 (even 3-way split of 900).
        let seam = openapp_geo::space::Point::new(300.0, SURFACE_H * 0.5);
        // Drag far LEFT (delta -400) so pane 0's raw extent goes well below 0 →
        // clamps to the collapsible 0 floor.
        let moved = openapp_geo::space::Point::new(-100.0, SURFACE_H * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: seam,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: seam,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // ── MID-DRAG ADVERSARIAL MUTATION ──
        sizes.set(vec![7.0, 0.5, 7.0]);

        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.layout(viewport);
        (before, region_rects(&runtime, root_id))
    });

    assert_eq!(after.len(), 3);
    assert_finite_monotone(&after, true, "K3 after collapse-drag + mutation");

    // Collapse threshold: pane 0's SOLVED width floors at ~0 (collapsible), NOT
    // at some value implied by the mid-drag mutation.
    assert!(
        after[0].size.width <= EPS,
        "K3: pane 0 must collapse to ~0 under a hard-left drag with collapsible=true, \
         off the captured baseline (not the mid-drag mutation); got {}",
        after[0].size.width
    );
    // The adjacent neighbor (pane 1) absorbed the freed space.
    assert!(
        after[1].size.width > before[1].size.width,
        "K3: pane 1 (adjacent) must grow as pane 0 collapses: before {}, after {}",
        before[1].size.width,
        after[1].size.width
    );
    // The non-adjacent pane 2 is byte-unchanged — the mid-drag mutation that
    // tried to give it weight 7 was overwritten by the conserved-off-baseline
    // move.
    assert_eq!(
        before[2], after[2],
        "K3: pane 2 (non-adjacent to gutter 0) must be BYTE-UNCHANGED — the collapse \
         drag is conserved off the baseline and reverts the concurrent external write"
    );
}
