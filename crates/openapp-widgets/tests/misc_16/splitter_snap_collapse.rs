//! Phase 5.4 (p5-4-01b) — BEHAVIORAL acceptance witness for the `Splitter`'s
//! **snap-to-min** and **collapse-to-zero / re-expand** (decision #2).
//!
//! # What this drives
//!
//! - **(a) snap-to-min** — dragging a gutter PAST an adjacent pane's `mins`
//!   floors that pane's SOLVED axis-extent at its min (never below).
//! - **(b) collapse-to-zero** — the `collapsible` double-click default gesture
//!   collapses the smaller adjacent neighbor's SOLVED axis-extent to exactly
//!   `0`.
//! - **(c) re-expand** — a second double-click restores the collapsed pane to a
//!   non-zero solved extent.
//!
//! # Why band-aid-immune (real observable — NOT a proxy)
//!
//! Every assertion reads the **REAL solved region rect axis-extent from the
//! connected arena** (`bounds_for_test_support`) after driving the gesture
//! through the production `Runtime::dispatch_event` path and re-solving — NOT a
//! `collapsed: bool` flag, NOT the paint band, NOT a return value. A "snap the
//! paint band only" cheat leaves the SOLVED extent sub-min → RED; a
//! "set a collapsed flag without folding the weight" cheat leaves the SOLVED
//! extent non-zero → RED.
//!
//! # AP#18 revert-replay
//!
//! Reverting the snap clamp on the `sizes.set` WRITE → (a) reads a sub-min
//! solved extent → RED. Reverting the collapse weight-fold → (b) reads a
//! non-zero solved extent → RED. Reverting the re-expand path → (c) stays at 0 →
//! RED. DO NOT delete / `#[ignore]` / weaken. Registry:
//! `docs/build/phase5.4-splitter/INDEX.md` (card `p5-4-01b`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const SURFACE_W: f32 = 900.0;
const SURFACE_H: f32 = 300.0;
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

fn region_rects(runtime: &Runtime, root_id: WidgetId) -> Vec<Rect> {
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

fn drag_seam(rt: &mut Runtime, seam: Point, delta: Point) {
    let moved = openapp_geo::space::Point::new(seam.x + delta.x, seam.y + delta.y);
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: seam,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: seam,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: moved,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: moved,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

/// A double-click on the seam = two MouseDown/MouseUp pairs back-to-back, the
/// second stamped `click_count: 2` as the platform's ClickCounter delivers it
/// (U6-16: the Splitter reads the count; it no longer self-detects). No
/// MouseMove between, so no drag is started.
fn double_click_seam(rt: &mut Runtime, seam: Point) {
    for click_count in 1..=2 {
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: seam,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: seam,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }
}

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// **(a) snap-to-min — a gutter dragged PAST an adjacent pane's `mins` floors
/// that pane's SOLVED axis-extent at its min, never below.**
#[test]
fn drag_past_min_floors_solved_extent_at_min() {
    let min_pane2 = 200.0_f32;
    let (before, after) = on_main(move || {
        // 3 panes, pane 2 has a 200px min. Grab the ACTUAL solved boundary
        // between pane 1 and pane 2 (read from the initial rects — the min shifts
        // the geometry away from an even 300/600 split) and drag it HARD RIGHT,
        // which tries to crush pane 2 below its 200px min → must floor at 200.
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0]);
        let split = move || {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
                .mins(vec![0.0, 0.0, min_pane2])
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x542a, split, viewport);
        let before = region_rects(&runtime, root_id);

        // Gutter 1 = the boundary at pane 1's right edge (the solved seam).
        let seam = openapp_geo::space::Point::new(
            before[1].origin.x + before[1].size.width,
            SURFACE_H * 0.5,
        );
        // Drag right by MORE than pane 2's whole extent so the raw target is far
        // below the min — the clamp must catch it.
        drag_seam(
            &mut runtime,
            seam,
            openapp_geo::space::Point::new(400.0, 0.0),
        );
        runtime.layout(viewport);
        (before, region_rects(&runtime, root_id))
    });

    assert_eq!(after.len(), 3);
    // Premise: the drag genuinely tried to shrink pane 2 (it ended smaller than
    // it started — the boundary really moved into it).
    assert!(
        after[2].size.width < before[2].size.width,
        "premise: dragging the seam right must shrink pane 2 toward its floor: \
         before {}, after {}",
        before[2].size.width,
        after[2].size.width
    );
    // The SOLVED extent of pane 2 must FLOOR at its min — never below — even
    // though the raw drag target was far past it. The arena rect (not the paint
    // band, not a flag) is the observable: a sub-min solved extent fails here.
    assert!(
        after[2].size.width >= min_pane2 - EPS,
        "snap-to-min: pane 2's SOLVED width must FLOOR at its min {min_pane2}, never \
         below; got {} — a drag that crushed it past the min would read sub-min here",
        after[2].size.width
    );
    // The other panes grew to absorb the freed space (the drag really moved the
    // boundary — pane 1, the dragged leading neighbor, is bigger than before).
    assert!(
        after[1].size.width > before[1].size.width,
        "the dragged leading neighbor (pane 1) must grow as pane 2 floors: \
         before {}, after {}",
        before[1].size.width,
        after[1].size.width
    );
}

/// **(b)+(c) collapse-to-zero then re-expand — the `collapsible` double-click
/// default gesture (decision #2).** First double-click collapses the smaller
/// neighbor's SOLVED extent to 0; a second restores it non-zero.
#[test]
fn double_click_collapses_smaller_neighbor_to_zero_then_re_expands() {
    let (initial, collapsed, re_expanded) = on_main(|| {
        // Pane 0 is SMALL (weight 1), pane 1 is LARGE (weight 4); seam 0 at
        // x = 900 * 1/5 = 180. A `collapsible` double-click on seam 0 collapses
        // the SMALLER neighbor (pane 0) to a solved width of 0.
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 4.0]);
        let split = move || {
            Splitter::new(n_panes(2))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
                .collapsible(true)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x542b, split, viewport);

        let initial = region_rects(&runtime, root_id);

        // Seam 0 sits at x = 900/5 = 180 (the boundary between the 1/5 and 4/5
        // panes). Double-click it → collapse the smaller (pane 0).
        let seam = openapp_geo::space::Point::new(
            initial[0].size.width, // exactly the boundary
            SURFACE_H * 0.5,
        );
        double_click_seam(&mut runtime, seam);
        runtime.layout(viewport);
        let collapsed = region_rects(&runtime, root_id);

        // The collapsed seam is now at x ~= 0 (pane 0 has zero width). Re-expand
        // with a second double-click on the seam at the collapsed boundary.
        let seam2 = openapp_geo::space::Point::new(
            collapsed[0].size.width, // ~0
            SURFACE_H * 0.5,
        );
        double_click_seam(&mut runtime, seam2);
        runtime.layout(viewport);
        let re_expanded = region_rects(&runtime, root_id);

        (initial, collapsed, re_expanded)
    });

    // Sanity: initially pane 0 is the smaller (~180px), pane 1 the larger.
    assert!(
        initial[0].size.width < initial[1].size.width,
        "premise: pane 0 ({}) must start smaller than pane 1 ({})",
        initial[0].size.width,
        initial[1].size.width
    );

    // (b) collapse — pane 0's SOLVED width is exactly 0 (the rendered/solved
    // zero, not a flag).
    assert!(
        collapsed[0].size.width <= EPS,
        "collapse-to-zero: after the double-click, the SMALLER neighbor (pane 0)'s \
         SOLVED width must be ~0; got {} (a `collapsed: bool` flag without folding \
         the weight would leave it non-zero)",
        collapsed[0].size.width
    );
    // The surviving neighbor absorbed the space (conserved).
    assert!(
        (collapsed[1].size.width - SURFACE_W).abs() <= EPS + 2.0,
        "the surviving neighbor (pane 1) must absorb the collapsed pane's space \
         (~full width {SURFACE_W}); got {}",
        collapsed[1].size.width
    );

    // (c) re-expand — pane 0's SOLVED width is non-zero again.
    assert!(
        re_expanded[0].size.width > EPS + 10.0,
        "re-expand: a second double-click must restore the collapsed pane (pane 0) \
         to a NON-ZERO solved width; got {} (still collapsed)",
        re_expanded[0].size.width
    );
}

#[test]
fn specialized_wave_collapse_releases_minimum_and_restores_proportion() {
    on_main(|| {
        let viewport = Size {
            width: 900.0,
            height: 300.0,
        };
        let (mut runtime, root) = mount_painted(
            0x542e,
            || {
                Splitter::new(n_panes(3))
                    .sizes(Signal::new(vec![1.0, 3.0, 2.0]))
                    .mins(vec![200.0, 100.0, 100.0])
                    .collapsible(true)
            },
            viewport,
        );
        let before = region_rects(&runtime, root);
        double_click_seam(
            &mut runtime,
            openapp_geo::space::Point::new(before[0].size.width, 100.0),
        );
        runtime.layout(viewport);
        let collapsed = region_rects(&runtime, root);
        assert!(
            collapsed[0].size.width < 1.0,
            "minimum must be released: {collapsed:?}"
        );
        assert!(
            (collapsed[2].origin.x - before[2].origin.x).abs() < 1.0,
            "unrelated pane moved"
        );
        double_click_seam(&mut runtime, openapp_geo::space::Point::new(0.0, 100.0));
        runtime.layout(viewport);
        let restored = region_rects(&runtime, root);
        for (a, b) in before.iter().zip(restored) {
            assert!(
                (a.size.width - b.size.width).abs() < 1.0,
                "restore must retain the previous proportion: {before:?} vs {b:?}"
            );
        }
    });
}
