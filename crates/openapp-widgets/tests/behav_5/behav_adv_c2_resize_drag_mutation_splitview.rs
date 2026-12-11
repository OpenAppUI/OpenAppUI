//! Adversarial-conformance card **K** — C2 (mutation DURING interaction):
//! **resize-drag pane mutation on `SplitView`** (the binary predecessor of
//! `Splitter`).
//!
//! # The adversarial axis (census card K)
//!
//! Begin a divider drag, mutate the `fraction` `Signal<f32>` MID-DRAG (to a wild
//! value, to hostile `NaN`), then continue. The DOCUMENTED oracle
//! (`sidebar.rs` `SplitDragState` + `clamp_leading_extent` + `compute_split_rects`):
//!
//!  - the drag is a RELATIVE state machine off the PRESS-TIME `start_fraction`,
//!    so a concurrent external `fraction.set` is overwritten by the next
//!    `MouseMove` (clamp-the-write off the captured start);
//!  - the leading extent is clamped into `[min_leading, extent − min_trailing]`
//!    on EVERY write, and the two regions ABUT (finite, non-overlapping);
//!  - `compute_split_rects` stays FINITE even when the live signal holds a
//!    non-finite value.
//!
//! # Findings
//!
//! `K4a` (mid-drag mutation overwrite + clamp) is **GREEN**.
//! `K4b` (`fraction.set(NaN)` → finite geometry) is **RED_CODE**: unlike
//! `Splitter::weights_clamped` — which explicitly finitizes at the SSOT (its
//! rustdoc even documents closing the `+Inf → NaN escape`) — `SplitView`'s
//! `compute_split_rects` does `fraction.peek().clamp(0.0, 1.0)`, and
//! `NaN.clamp(0.0, 1.0) == NaN`, so a `NaN` fraction escapes as a `NaN` leading
//! width (non-finite geometry). The witness asserts the (correct) finite reading
//! and stays RED against the un-finitized code.
//!
//! # Why band-aid-immune (real observables — NOT proxies)
//!
//! `K4a` reads the REAL production-solved region rects (`bounds_for_test_support`
//! after `Runtime::dispatch_event` + `Runtime::layout`); `K4b` reads the same
//! production-solved region rects of a mounted split per fraction. Never a
//! bool / return value /
//! trace.
//!
//! Card K, condition C2. Scope: this worktree only; the wave integrator commits.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widget::Widget;
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const SURFACE_W: f32 = 1000.0;
const SURFACE_H: f32 = 400.0;
const MIN_LEADING: f32 = 200.0;
const MIN_TRAILING: f32 = 200.0;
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
        .expect("SplitView root present")
        .children(&mut child_ids);
    let bounds = runtime.bounds_for_test_support();
    child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect()
}

/// **K4a — the RELATIVE drag off the PRESS-TIME `start_fraction` WINS over a
/// concurrent external `fraction.set`, and the leading clamp holds.**
///
/// Grab the seam at fraction 0.5 (x=500). AFTER `MouseDown` captures
/// `start_fraction = 0.5`, an external actor slams `fraction` to `0.99` (which
/// would render an ~800px leading region after the min-trailing clamp). The next
/// `MouseMove` to x=100 (Δ = −400 → raw fraction 0.1 → 100px, BELOW `min_leading`)
/// recomputes clamp-the-write off the captured start, so the leading region
/// floors at `min_leading = 200` — NOT the `0.99` mutation.
#[test]
fn relative_drag_off_start_fraction_wins_and_clamps_min_leading() {
    let (before, after) = on_main(|| {
        let fraction: Signal<Vec<f32>> = Signal::new(vec![0.5, 1.0 - (0.5)]);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let fraction_build = fraction.clone();
        let split = move || {
            Splitter::new_boxed(vec![
                (test_box(50.0, 50.0)).into_boxed_widget(),
                (test_box(50.0, 50.0)).into_boxed_widget(),
            ])
            .orientation(Orientation::Horizontal)
            .sizes(fraction_build.clone())
            .mins(vec![MIN_LEADING, MIN_TRAILING])
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(0x4b04, split, viewport);
        let before = region_rects(&runtime, root_id);

        let seam = openapp_geo::space::Point::new(500.0, SURFACE_H * 0.5);
        let moved = openapp_geo::space::Point::new(100.0, SURFACE_H * 0.5); // Δ = −400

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
        fraction.set(vec![0.99, 1.0 - (0.99)]);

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

    assert_eq!(before.len(), 2);
    assert_eq!(after.len(), 2);
    let (lead, trail) = (after[0], after[1]);
    for r in [&lead, &trail] {
        assert!(
            r.origin.x.is_finite() && r.size.width.is_finite() && r.size.width >= -EPS,
            "K4a: region must be finite non-negative, got {r:?}"
        );
    }
    // The leading region floors at min_leading (off the captured start, past the
    // clamp) — NOT the mid-drag 0.99 mutation (which would render ~800px).
    assert!(
        (lead.size.width - MIN_LEADING).abs() <= EPS,
        "K4a: leading region must floor at min_leading {MIN_LEADING} off the captured \
         start_fraction, NOT the mid-drag fraction.set(0.99) (~800px); got {}",
        lead.size.width
    );
    // The two regions abut (monotone, no overlap): trailing starts at the
    // leading edge and fills the rest.
    assert!(
        (trail.origin.x - lead.size.width).abs() <= EPS,
        "K4a: trailing region must ABUT the leading region (monotone): trailing.x {} vs \
         leading.width {}",
        trail.origin.x,
        lead.size.width
    );
    assert!(
        (lead.size.width + trail.size.width - SURFACE_W).abs() <= EPS + 2.0,
        "K4a: the two regions must tile the parent width (conserved): {} + {} vs {SURFACE_W}",
        lead.size.width,
        trail.size.width
    );
}

/// **K4b — `SplitView::compute_split_rects` must stay FINITE when the `fraction`
/// signal holds `NaN`.** RED_CODE: `fraction.peek().clamp(0.0, 1.0)` returns
/// `NaN` for a `NaN` fraction (Rust `f32::clamp` returns `self` when `self` is
/// `NaN`), so the leading width solves to `NaN` — non-finite geometry escapes the
/// clamp. `Splitter::weights_clamped` finitizes at the SSOT; `SplitView` does
/// not. This witness asserts the correct finite reading and stays RED.
///
/// `+Inf` and negative fractions are ALSO exercised and are GREEN (the `.clamp`
/// bounds them to `1.0` / `0.0`) — isolating `NaN` as the sole escape.
#[test]
fn compute_split_rects_finite_under_hostile_fraction_signal() {
    on_main(|| {
        // Helper: mount a SplitView at a given fraction and read its two
        // production-solved region rects.
        let solve = |frac: f32| -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
            let fraction: Signal<Vec<f32>> = Signal::new(vec![frac, 1.0 - (frac)]);
            let (runtime, root_id) = mount_painted(
                0xC2_4B,
                || {
                    Splitter::new_boxed(vec![
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                    ])
                    .orientation(Orientation::Horizontal)
                    .sizes(fraction)
                    .mins(vec![MIN_LEADING, MIN_TRAILING])
                },
                Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            );
            region_rects(&runtime, root_id)
        };

        // GREEN control: +Inf clamps to 1.0 (leading = extent − min_trailing).
        let inf_rects = solve(f32::INFINITY);
        assert!(
            inf_rects[0].size.width.is_finite() && inf_rects[1].size.width.is_finite(),
            "K4b control: +Inf fraction must clamp to a FINITE split, got {inf_rects:?}"
        );
        // GREEN control: a large negative clamps to 0.0 (leading = min_leading).
        let neg_rects = solve(-42.0);
        assert!(
            neg_rects[0].size.width.is_finite() && neg_rects[1].size.width.is_finite(),
            "K4b control: negative fraction must clamp to a FINITE split, got {neg_rects:?}"
        );

        // THE FINDING: a NaN fraction must NOT escape as a NaN leading width.
        let nan_rects = solve(f32::NAN);
        assert!(
            nan_rects[0].size.width.is_finite()
                && nan_rects[0].origin.x.is_finite()
                && nan_rects[1].size.width.is_finite()
                && nan_rects[1].origin.x.is_finite(),
            "K4b RED_CODE: a NaN `fraction` must not produce non-finite geometry — \
             SplitView::compute_split_rects should finitize the fraction at the SSOT \
             (as Splitter::weights_clamped does), but `fraction.peek().clamp(0.0,1.0)` \
             returns NaN for NaN. Got leading {:?}, trailing {:?}",
            nan_rects[0],
            nan_rects[1]
        );
    });
}
