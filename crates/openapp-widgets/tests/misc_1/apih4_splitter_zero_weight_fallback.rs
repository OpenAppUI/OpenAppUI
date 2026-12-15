//! **public-widget-API airtight — Wave 4 MUTATION-KILL (`Splitter`
//! degenerate-weight equal-split fallback).**
//!
//! `Splitter::weights_clamped` ends with a `total <= 0.0 → vec![1.0; n]`
//! fallback: an all-zero (or empty / too-short) caller `sizes` signal — a
//! perfectly ordinary "not measured yet" default, e.g.
//! `Signal::new(vec![0.0; n])` or `Signal::new(Vec::new())` — is turned into
//! N EQUAL weights so the panes still lay out.
//!
//! That fallback was UNPINNED. Weakening it to `total < 0.0` (it can never
//! fire — every entry is already finitized + floored at `0.0`, so the sum is
//! never negative) left the whole `openapp-widgets` splitter suite green,
//! because the *pure layout* path is masked by a REDUNDANT second guard:
//! `solve_axis_extents`'s own `w_total <= 0.0 → equal slack split` produces
//! the same rects from an all-zero weight vector.
//!
//! The mask does NOT extend to the INTERACTION path. `current_weights()`
//! (the conserved-drag baseline, `splitter.rs`) is the second consumer of
//! `weights_clamped`: with the fallback dead, a seam drag captures an
//! all-zero baseline, `conserved_drag`'s `pair_w <= 0.0` arm then writes raw
//! PIXEL extents into the two adjacent weights, and every NON-adjacent pane
//! — whose weight is still `0.0` — COLLAPSES TO ZERO on the next solve. That
//! is exactly the `architectural_debt.md:1919` Entry 29 R4 class the
//! conserved drag exists to prevent, reachable from a plain
//! `.sizes(Signal::new(vec![0.0, 0.0, 0.0]))`.
//!
//! Observable (band-aid-immune): the production-stamped `WidgetBounds`
//! region rects read back through `bounds_for_test_support` after a drag
//! driven through the real `Runtime::dispatch_event` hit-test path — the
//! same observable `splitter_drag_conservation.rs` uses.
//!
//! AP#18: weakening / deleting the `total <= 0.0` equal-split fallback in
//! `Splitter::weights_clamped` re-REDs the drag cases here.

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

/// Layout-rect tolerance (Taffy rounds to whole pixels; a couple of
/// boundaries can each drift ~1px).
const EPS: f32 = 3.0;

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Mount a `Splitter` as the runtime root, lay out + paint once (so the
/// widget caches its painted bounds — the seam band the drag `handle`
/// reads). Mirrors `splitter_drag_conservation::mount_painted`.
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

/// The N production-stamped region rects (declaration order).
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

/// Drive a canonical seam drag through the PRODUCTION dispatch path.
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

/// Mount a 3-pane horizontal `Splitter` over the given (degenerate) weight
/// vector, drag gutter 0 by `delta` px, and return the `(before, after)`
/// region rects.
fn drag_gutter0_with_sizes(seed: u64, sizes: Vec<f32>, delta: f32) -> (Vec<Rect>, Vec<Rect>) {
    on_main(move || {
        let sizes: Signal<Vec<f32>> = Signal::new(sizes);
        let split = move || {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut runtime, root_id) = mount_painted(seed, split, viewport);
        let before = region_rects(&runtime, root_id);
        // Equal split of 900 over 3 panes → seams at x = 300 and x = 600.
        let seam = openapp_geo::space::Point::new(300.0, SURFACE_H * 0.5);
        drag_seam(
            &mut runtime,
            seam,
            openapp_geo::space::Point::new(delta, 0.0),
        );
        runtime.layout(viewport);
        let after = region_rects(&runtime, root_id);
        (before, after)
    })
}

/// **CONTROL (green on both trees).** An all-zero `sizes` vector still lays
/// out as an EQUAL split — the documented degenerate-vector contract. This
/// arm is masked by `solve_axis_extents`'s own zero-total guard, so it is
/// here to prove the setup is a real, laid-out Splitter (not a vacuous
/// zero-rect tree) rather than to discriminate.
#[test]
fn all_zero_sizes_still_lays_out_an_equal_split() {
    let rects = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![0.0, 0.0, 0.0]);
        let split = move || {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (runtime, root_id) = mount_painted(0x4a01, split, viewport);
        region_rects(&runtime, root_id)
    });
    assert_eq!(rects.len(), 3, "3 region rects");
    for (i, r) in rects.iter().enumerate() {
        assert!(
            (r.size.width - SURFACE_W / 3.0).abs() <= EPS,
            "pane {i} must take an equal third of {SURFACE_W} from an all-zero \
             sizes vector, got {r:?}"
        );
    }
}

/// **THE KILL.** With an all-zero `sizes` vector, a drag on gutter 0 must
/// stay CONSERVED + adjacent-only: pane 0 grows ~δ, pane 1 shrinks ~δ, and
/// the NON-adjacent pane 2 is byte-unchanged.
///
/// Without the `total <= 0.0 → equal weights` fallback the drag baseline is
/// all zeros, `conserved_drag` writes raw pixel extents into panes 0/1, and
/// pane 2 — still weight `0.0` — collapses to a zero-width rect.
#[test]
fn drag_from_all_zero_sizes_is_conserved_and_never_collapses_a_pane() {
    let (before, after) = drag_gutter0_with_sizes(0x4a02, vec![0.0, 0.0, 0.0], 90.0);
    assert_eq!(before.len(), 3);
    assert_eq!(after.len(), 3);

    assert!(
        (after[0].size.width - (before[0].size.width + 90.0)).abs() <= EPS + 2.0,
        "pane 0 must GROW by ~90px: before {}, after {} (AP#18: the \
         weights_clamped zero-total equal-split fallback was weakened)",
        before[0].size.width,
        after[0].size.width
    );
    assert!(
        (after[1].size.width - (before[1].size.width - 90.0)).abs() <= EPS + 2.0,
        "pane 1 must SHRINK by ~90px: before {}, after {}",
        before[1].size.width,
        after[1].size.width
    );
    assert_eq!(
        before[2], after[2],
        "pane 2 (NON-adjacent to the dragged gutter) must be BYTE-UNCHANGED; a \
         dead zero-total fallback makes its weight stay 0.0 and collapses it \
         (AP#18: weights_clamped `total <= 0.0` fallback)"
    );
    assert!(
        after[2].size.width > SURFACE_W / 6.0,
        "pane 2 must keep real width after the drag, got {:?}",
        after[2]
    );
}

/// Same class through the OTHER degenerate shape the reconciler heals: an
/// EMPTY `sizes` vector (right-padded to N zeros).
#[test]
fn drag_from_empty_sizes_vector_is_conserved_and_never_collapses_a_pane() {
    let (before, after) = drag_gutter0_with_sizes(0x4a03, Vec::new(), 90.0);
    assert_eq!(before.len(), 3);
    assert_eq!(after.len(), 3);
    assert!(
        (after[0].size.width - (before[0].size.width + 90.0)).abs() <= EPS + 2.0,
        "pane 0 must GROW by ~90px from an EMPTY sizes vector: before {}, after {}",
        before[0].size.width,
        after[0].size.width
    );
    assert_eq!(
        before[2], after[2],
        "pane 2 (NON-adjacent) must be BYTE-UNCHANGED for an EMPTY sizes vector"
    );
}
