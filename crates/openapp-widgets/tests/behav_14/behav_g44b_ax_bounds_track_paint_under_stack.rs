//! **G44b — a published control's AX bounds must track its PAINTED bounds
//! under a `Stack` (z-layered overlay) composition.**
//!
//! # The consumer field report (CoWriter chrome)
//!
//! Wrapping a `Row` in a `Stack`-style overlay container — to float a
//! [`notification_banner`] ABOVE it — silently DISPLACED the published a11y
//! `bounds` of a sibling [`segmented_control`]. Layout + paint were CORRECT
//! (the control drew where it should, the indicator slid to the right band),
//! but VoiceOver's cursor box for the control landed off the real ink: the
//! published AX frame no longer matched where the widget painted.
//!
//! # What this witness pins
//!
//! The SSOT contract (`docs/ARCH` a11y): a published node's `bounds` is the
//! widget's committed rect mapped to window space by the SAME fold paint uses
//! (`runtime::ax_window_rect`), scaled into physical px. So the published
//! `TabList` container frame of a segmented control MUST equal the control's
//! REAL PAINTED bounds — recovered here from the paint-driven indicator band
//! (`indicator_rect_for_test`), which is the selected segment's band the paint
//! pass actually drew (`rects[selected_idx]`, tiling the paint `bounds`
//! exactly). We compare the AX frame against PAINTED geometry — NOT against
//! another AX value — so a displacement between the AX map and the paint map
//! is caught.
//!
//! Two arms:
//!   * **WRAPPED** (the consumer's repro): the control lives inside
//!     `stack { row [segmented_control], notification_banner }`. Its published
//!     `TabList` frame must equal its painted bounds.
//!   * **UNWRAPPED** (control): the same `row [segmented_control]` mounted
//!     WITHOUT the `Stack`. Passes trivially — isolating the `Stack`
//!     composition as the sole variable.
//!
//! The painted-bounds ground truth is INDEPENDENT of the AX publish path: it
//! is recovered from the INK `SegmentedControl::paint` actually emitted (the
//! indicator pill `fill_rrect` the `MockPainter` recorded), so if
//! `ax_window_rect` (the AX map) drifted from the paint rect under the
//! `Stack`, this witness would go RED — the exact consumer breakage.
//!
//! Re-pointed (S1, main-green R4 §8) per `docs/geometry-ownership.md:130`
//! ("Header/close, option or segment regions are preparation outputs. …
//! Segment indicator retargeting happens during preparation rather than
//! painting.") and `docs/selection-controls-inventory.md:41` (dispatch
//! "compared those coordinates directly with local prepared segment
//! rectangles … now translates by its committed origin"): since b46801d00 the
//! prepared band the `indicator_handle_for_test` exposes is widget-LOCAL
//! (origin zero), and `paint` offsets it by the committed origin. The old
//! oracle read that handle as if it were window-space, so under a `Stack`
//! that centres the row it reported `painted x=0` against a correct AX frame.
//! The band now supplies only the pill's SIZE (to identify its ink); the
//! painted ORIGIN comes from where the pill was actually drawn.
//!
//! ## AP#18
//!
//! If a fix lands, reverting it must re-RED the WRAPPED arm while the
//! UNWRAPPED control stays green. DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{notification_banner, row, segmented_control, stack};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// The control's published `TabList` (segmented-control container) frame.
fn ax_tablist_frame(update: &accesskit::TreeUpdate, id: WidgetId) -> accesskit::Rect {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == accesskit::NodeId(id.raw().get()))
        .map(|(_, n)| {
            assert_eq!(
                n.role(),
                accesskit::Role::TabList,
                "the segmented control publishes its structural TabList node"
            );
            n.bounds()
                .expect("the published container node carries on-screen bounds")
        })
        .expect("the segmented control's node is in the published tree")
}

/// Mount `root` under a fresh runtime, lay out + paint once (so the paint
/// pass fills the indicator band + committed bounds), and return the root id
/// plus the recorded ink.
fn mount_and_paint(
    runtime: &mut Runtime,
    root: Box<dyn openapp_widget::Widget>,
) -> (WidgetId, MockPainter) {
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    (root_id, painter)
}

/// The indicator pill's inset from its band on every side
/// (`SegmentedControl::paint` step 4: "Slight inset so the indicator doesn't
/// touch the container's outer edge").
const PILL_INSET: f32 = 2.0;

/// Reconstruct the control's PAINTED bounds from the INK: the indicator pill
/// is the recorded `fill_rrect` whose size is the prepared band inset by
/// [`PILL_INSET`] on every side. `band` is the widget-LOCAL selected-segment
/// rect (`indicator_handle_for_test`; origin zero for the default index 0), so
/// `pill.origin - PILL_INSET - band.origin` IS the origin `paint` was handed.
/// With equal widths (default) the bands tile the paint box, so the full paint
/// width is `cell * count`. The pill must be the UNIQUE fill of that size —
/// a zero or ambiguous match is a fixture error, never a pass.
fn painted_bounds_from_ink(
    painter: &MockPainter,
    band: openapp_geo::space::Rect<openapp_geo::space::Visual>,
    count: usize,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let pill_w = (band.size.width - 2.0 * PILL_INSET).max(0.0);
    let pill_h = (band.size.height - 2.0 * PILL_INSET).max(0.0);
    let pills: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = painter
        .rect_fill_calls()
        .map(|(r, _)| r)
        .filter(|r| close(r.size.width, pill_w) && close(r.size.height, pill_h))
        .collect();
    assert_eq!(
        pills.len(),
        1,
        "fixture: exactly one recorded fill has the indicator pill's size \
         {pill_w}x{pill_h} (the band {band:?} inset by {PILL_INSET}); got {pills:?}"
    );
    let pill = pills[0];
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            pill.origin.x - PILL_INSET - band.origin.x,
            pill.origin.y - PILL_INSET - band.origin.y,
        ),
        size: Size {
            width: band.size.width * count as f32,
            height: band.size.height,
        },
    }
}

fn assert_ax_frame_matches_paint(frame: accesskit::Rect, painted: Rect, scale: f64, ctx: &str) {
    // Harness scale is 1.0; the publisher scales logical → physical px.
    let expected = accesskit::Rect {
        x0: painted.origin.x as f64 * scale,
        y0: painted.origin.y as f64 * scale,
        x1: (painted.origin.x + painted.size.width) as f64 * scale,
        y1: (painted.origin.y + painted.size.height) as f64 * scale,
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1.0;
    assert!(
        close(frame.x0, expected.x0)
            && close(frame.y0, expected.y0)
            && close(frame.x1, expected.x1)
            && close(frame.y1, expected.y1),
        "{ctx}: the published TabList frame {frame:?} must equal the control's \
         PAINTED bounds {painted:?} (× scale {scale} ⇒ {expected:?}). A drift \
         here is the consumer breakage: the Stack wrapper displaces the AX box \
         off the real ink while paint stays correct."
    );
}

/// WRAPPED — the consumer repro: `stack { row [segmented_control],
/// notification_banner }`. The AX frame of the control must equal its painted
/// bounds.
#[test]
fn ax_bounds_track_paint_under_stack_overlay() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4451));
        let (root, indicator) = runtime.scope_run(|| {
            let selected: Signal<u8> = Signal::new(0u8);
            let ctrl = segmented_control(selected)
                .segment(0u8, "One")
                .segment(1u8, "Two")
                .segment(2u8, "Three");
            let indicator = ctrl.indicator_handle_for_test();
            let root: Box<dyn openapp_widget::Widget> = Box::new(
                stack()
                    .child(row().child(ctrl))
                    .child(notification_banner("Heads up")),
            );
            (root, indicator)
        });

        let (root_id, painter) = mount_and_paint(&mut runtime, root);
        let seg_id = {
            runtime
                .find(
                    openapp_platform::query::Query::type_name("SegmentedControl")
                        .in_subtree(root_id),
                )
                .first()
                .copied()
                .expect("find_segmented_control: declared query target is present")
        };
        let scale = runtime.scale_factor() as f64;

        // Painted ground truth — the pill ink the paint pass drew for the
        // prepared (widget-local) indicator band.
        let ind = indicator
            .borrow()
            .as_ref()
            .map(|a| a.value_signal().peek())
            .expect("the paint pass constructed + snapped the indicator");
        assert!(
            ind.size.width > 0.0 && ind.size.height > 0.0,
            "precondition: the control painted to a non-empty band (got {ind:?})"
        );
        let painted = painted_bounds_from_ink(&painter, ind, 3);
        // The Stack centres the row: the control genuinely sits AWAY from the
        // window origin, so a local-vs-window confusion cannot pass by luck.
        assert!(
            painted.origin.x > 1.0,
            "precondition: under the Stack the control paints inset from the \
             window origin (got {painted:?})"
        );

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let frame = ax_tablist_frame(&update, seg_id);
        assert_ax_frame_matches_paint(frame, painted, scale, "WRAPPED (stack overlay)");
    });
}

/// UNWRAPPED control — the SAME `row [segmented_control]` with NO `Stack`
/// wrapper. Passes trivially; isolates the `Stack` composition as the only
/// variable between the two arms.
#[test]
fn ax_bounds_track_paint_without_stack_wrapper_control() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4452));
        let (root, indicator) = runtime.scope_run(|| {
            let selected: Signal<u8> = Signal::new(0u8);
            let ctrl = segmented_control(selected)
                .segment(0u8, "One")
                .segment(1u8, "Two")
                .segment(2u8, "Three");
            let indicator = ctrl.indicator_handle_for_test();
            let root: Box<dyn openapp_widget::Widget> = Box::new(row().child(ctrl));
            (root, indicator)
        });

        let (root_id, painter) = mount_and_paint(&mut runtime, root);
        let seg_id = {
            runtime
                .find(
                    openapp_platform::query::Query::type_name("SegmentedControl")
                        .in_subtree(root_id),
                )
                .first()
                .copied()
                .expect("find_segmented_control: declared query target is present")
        };
        let scale = runtime.scale_factor() as f64;

        let ind = indicator
            .borrow()
            .as_ref()
            .map(|a| a.value_signal().peek())
            .expect("the paint pass constructed + snapped the indicator");
        let painted = painted_bounds_from_ink(&painter, ind, 3);

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let frame = ax_tablist_frame(&update, seg_id);
        assert_ax_frame_matches_paint(frame, painted, scale, "UNWRAPPED (no stack)");
    });
}
