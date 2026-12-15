//! Phase 5.4 (p5-4-01b) — BEHAVIORAL acceptance witness for the N-pane
//! `Splitter`'s CONSERVED find-seam drag — the explicit fix for Entry 29 R4
//! (`docs/architectural_debt.md:1919`).
//!
//! # The gap this witness drives
//!
//! `SplitView`'s binary one-fraction model *"re-scales the whole trailing column
//! when an OUTER nested divider is dragged"* (`architectural_debt.md:1919`). The
//! `Splitter`'s conserved drag MUST fix this: a grab on gutter `i` resizes ONLY
//! the two adjacent siblings — `sizes[i] += δ; sizes[i+1] −= δ`, one `.set(vec)`
//! → one re-solve — leaving EVERY non-adjacent pane byte-unchanged.
//!
//! # Why band-aid-immune (real observable — NOT a proxy)
//!
//! The observable is the **REAL re-solved region rectangles** read from the
//! connected per-window `WidgetBounds` (`bounds_for_test_support`) BEFORE and
//! AFTER a synthesized MouseDown→MouseMove→MouseUp drag driven through the
//! PRODUCTION `Runtime::dispatch_event` hit-test+dispatch path. The assertions
//! pin **(a)** pane `i` grew ~δ and pane `i+1` shrank ~δ along the split axis,
//! **(b)** every NON-ADJACENT pane's rect is **byte-unchanged** (the explicit
//! anti-rescale proof — SplitView's whole-trailing-column rescale would MOVE
//! them), **(c)** the total axis extent is conserved. It is NOT a return value,
//! NOT a "handle fired" trace, NOT a `NextWake` proxy. Driven on BOTH axes.
//!
//! # AP#18 revert-replay
//!
//! Reverting the conserved adjacent-only write (restoring a whole-trailing
//! rescale) re-REDs the **byte-unchanged** assertion (the non-adjacent panes
//! move). Reverting the `01a` `taffy_style_contribution` `sizes.get()` edge re-REDs the
//! "pane i grew" assertion (the `sizes.set` marks nothing dirty → the skip gate
//! re-publishes stale rects). DO NOT delete / `#[ignore]` / weaken this witness.
//! Registry: `docs/build/phase5.4-splitter/INDEX.md` (card `p5-4-01b`).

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

/// Surface large enough that each of N=4 panes gets a comfortable band and the
/// seam pixels sit well inside the frame.
const SURFACE_W: f32 = 1000.0;
const SURFACE_H: f32 = 400.0;

/// Layout-rect tolerance (Taffy rounds to whole pixels; a couple of boundaries
/// can each drift ~1px).
const EPS: f32 = 2.5;

/// Mount a `Splitter` as the runtime root, lay out + paint once (so the widget
/// caches its painted bounds — the seam-band the drag `handle` reads). Returns
/// the runtime + root id.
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

/// Read the N production-stamped region rects (declaration order) for the
/// Splitter root — the SAME `WidgetBounds` rects production paint walks.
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

/// Drive a canonical seam drag through the PRODUCTION dispatch path: hover the
/// seam, press, move by `delta` along the split axis, release.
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

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// **Horizontal N=4 — drag gutter 1 (between pane 1 and pane 2): ONLY panes 1
/// and 2 move, panes 0 and 3 are byte-unchanged, the total is conserved.**
#[test]
fn horizontal_drag_gutter_is_conserved_and_adjacent_only() {
    let (before, after) = on_main(|| {
        // Even split → each pane is 250px; seams at x = 250, 500, 750.
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0, 1.0]);
        let split = move || {
            Splitter::new(n_panes(4))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x541a, split, viewport);

        let before = region_rects(&runtime, root_id);

        // Gutter 1 sits at x = 500 (between pane 1 and pane 2). Drag it +120px
        // right → pane 1 grows ~120, pane 2 shrinks ~120, panes 0/3 untouched.
        let seam = openapp_geo::space::Point::new(500.0, SURFACE_H * 0.5);
        drag_seam(
            &mut runtime,
            seam,
            openapp_geo::space::Point::new(120.0, 0.0),
        );
        // Re-solve so the `sizes.set` subscription re-stamps the rects.
        runtime.layout(viewport);
        let after = region_rects(&runtime, root_id);
        (before, after)
    });

    assert_eq!(before.len(), 4, "4 region rects before the drag");
    assert_eq!(after.len(), 4, "4 region rects after the drag");

    let delta = 120.0_f32;

    // (a) adjacent panes moved by ~δ.
    assert!(
        (after[1].size.width - (before[1].size.width + delta)).abs() <= EPS + 2.0,
        "pane 1 (leading neighbor of the dragged gutter) must GROW by ~{delta}px: \
         before width {}, after {} (expected ~{})",
        before[1].size.width,
        after[1].size.width,
        before[1].size.width + delta
    );
    assert!(
        (after[2].size.width - (before[2].size.width - delta)).abs() <= EPS + 2.0,
        "pane 2 (trailing neighbor) must SHRINK by ~{delta}px: before {}, after {} \
         (expected ~{})",
        before[2].size.width,
        after[2].size.width,
        before[2].size.width - delta
    );

    // (b) THE BAND-AID-IMMUNE PROOF — every NON-ADJACENT pane rect is
    //     byte-unchanged (SplitView's whole-trailing-column rescale would MOVE
    //     pane 3).
    assert_eq!(
        before[0], after[0],
        "pane 0 (non-adjacent to gutter 1) must be BYTE-UNCHANGED by the drag — \
         a whole-column rescale (the architectural_debt.md:1919 defect) would move it"
    );
    assert_eq!(
        before[3], after[3],
        "pane 3 (non-adjacent to gutter 1) must be BYTE-UNCHANGED by the drag — \
         this is the explicit fix vs SplitView's whole-trailing-column rescale"
    );

    // (c) total axis extent conserved.
    let sum_before: f32 = before.iter().map(|r| r.size.width).sum();
    let sum_after: f32 = after.iter().map(|r| r.size.width).sum();
    assert!(
        (sum_before - sum_after).abs() <= EPS * 4.0,
        "the total split-axis extent must be conserved across the drag: \
         before {sum_before}, after {sum_after}"
    );
    // The shared pair extent (panes 1+2) is itself conserved.
    let pair_before = before[1].size.width + before[2].size.width;
    let pair_after = after[1].size.width + after[2].size.width;
    assert!(
        (pair_before - pair_after).abs() <= EPS,
        "the dragged pair's combined extent must be conserved: before {pair_before}, \
         after {pair_after}"
    );
}

/// **Vertical N=4 symmetric — drag gutter 1 on the y axis: ONLY panes 1 and 2
/// move, panes 0 and 3 byte-unchanged, total conserved.**
#[test]
fn vertical_drag_gutter_is_conserved_and_adjacent_only() {
    let parent_w = 400.0_f32;
    let parent_h = 1000.0_f32;
    let (before, after) = on_main(move || {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0, 1.0]);
        let split = move || {
            Splitter::new(n_panes(4))
                .orientation(Orientation::Vertical)
                .sizes(sizes)
        };
        let viewport = Size {
            width: parent_w,
            height: parent_h,
        };
        let (mut runtime, root_id) = mount_painted(0x541b, split, viewport);

        let before = region_rects(&runtime, root_id);

        // Gutter 1 at y = 500 (between pane 1 and pane 2). Drag −90px UP → pane 1
        // shrinks ~90, pane 2 grows ~90.
        let seam = openapp_geo::space::Point::new(parent_w * 0.5, 500.0);
        drag_seam(
            &mut runtime,
            seam,
            openapp_geo::space::Point::new(0.0, -90.0),
        );
        runtime.layout(viewport);
        let after = region_rects(&runtime, root_id);
        (before, after)
    });

    let delta = -90.0_f32;
    assert!(
        (after[1].size.height - (before[1].size.height + delta)).abs() <= EPS + 2.0,
        "pane 1 must shrink by ~{delta}px on y: before {}, after {}",
        before[1].size.height,
        after[1].size.height
    );
    assert!(
        (after[2].size.height - (before[2].size.height - delta)).abs() <= EPS + 2.0,
        "pane 2 must grow by ~{}px on y: before {}, after {}",
        -delta,
        before[2].size.height,
        after[2].size.height
    );

    // Non-adjacent byte-unchanged (the anti-rescale proof, vertical axis).
    assert_eq!(
        before[0], after[0],
        "pane 0 must be BYTE-UNCHANGED by a vertical gutter-1 drag"
    );
    assert_eq!(
        before[3], after[3],
        "pane 3 must be BYTE-UNCHANGED by a vertical gutter-1 drag"
    );

    let sum_before: f32 = before.iter().map(|r| r.size.height).sum();
    let sum_after: f32 = after.iter().map(|r| r.size.height).sum();
    assert!(
        (sum_before - sum_after).abs() <= EPS * 4.0,
        "the total y extent must be conserved: before {sum_before}, after {sum_after}"
    );
}

fn specialized_wave_drag_with_minimums(vertical: bool) {
    on_main(move || {
        let axis = if vertical {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        };
        let viewport = if vertical {
            Size {
                width: 400.0,
                height: 1000.0,
            }
        } else {
            Size {
                width: 1000.0,
                height: 400.0,
            }
        };
        let (mut rt, root) = mount_painted(
            0x26a,
            move || {
                Splitter::new(n_panes(3))
                    .orientation(axis)
                    .sizes(Signal::new(vec![1.0; 3]))
                    .mins(vec![100.0, 200.0, 50.0])
            },
            viewport,
        );
        let before = region_rects(&rt, root);
        let seam = if vertical {
            openapp_geo::space::Point::new(200.0, before[0].origin.y + before[0].size.height)
        } else {
            openapp_geo::space::Point::new(before[0].origin.x + before[0].size.width, 200.0)
        };
        drag_seam(
            &mut rt,
            seam,
            if vertical {
                openapp_geo::space::Point::new(0.0, 30.0)
            } else {
                openapp_geo::space::Point::new(30.0, 0.0)
            },
        );
        rt.layout(viewport);
        let after = region_rects(&rt, root);
        let length = |r: Rect| {
            if vertical {
                r.size.height
            } else {
                r.size.width
            }
        };
        assert!(
            (length(after[0]) - length(before[0]) - 30.0).abs() < EPS,
            "drag write-back must invert the sizing solver; before={before:?}, after={after:?}"
        );
        assert!((length(after[1]) - length(before[1]) + 30.0).abs() < EPS);
        assert_eq!(after[2], before[2], "unrelated pane must stay fixed");
    });
}
#[test]
fn specialized_wave_horizontal_drag_with_minimums_is_pixel_exact() {
    specialized_wave_drag_with_minimums(false);
}
#[test]
fn specialized_wave_vertical_drag_with_minimums_is_pixel_exact() {
    specialized_wave_drag_with_minimums(true);
}
