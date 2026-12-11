//! a11y live-smoke fix (2026-07-12) — AX bounds are WINDOW-MAPPED through
//! enclosing scroll offsets.
//!
//! # What this pins
//!
//! The committed rect is OFFSET-FREE (anchored at the enclosing scroll
//! viewport's top-left) while the widget's ink lands at `rect − off` — the
//! mapping paint's translate and the damage-skip filter both apply. The AX
//! publish path did NOT apply it, so the moment the page scrolled, every
//! node inside the viewport reported its unscrolled frame: VoiceOver's
//! cursor boxes (and its geometric hover hit-test) were off by exactly the
//! scroll offset — the owner's live-smoke finding ("scrolled ⇒ the
//! accessibility boxes get completely thrown off; at the top everything
//! lines up").
//!
//! Arms:
//!   (a) NON-VACUITY: the wheel scroll actually moved the viewport
//!       (`scroll_offset() > 0`);
//!   (b) the published AX frame of a widget inside the viewport shifts by
//!       EXACTLY `−off` between the unscrolled and scrolled publishes
//!       (same mapping as paint), on BOTH publish paths (activation
//!       snapshot + incremental).
//!
//! ## AP#18 revert-replay
//!
//! Dropping the `accumulated_scroll_offset_for` mirror in the runtime's
//! `bounds_of` closures re-REDs (b) (the frames stop moving — the exact
//! pre-fix behavior) while (a) stays green.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_widget::Runtime;
use openapp_widgets::{button, column, scroll_area, spacer_of};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// DFS for the deep button's id (the only Button in the tree) and the
/// viewport's accumulated scroll offset (the ancestor chain's sum of
/// `Widget::scroll_offset()` values — one viewport here).
fn find_button_and_offset(runtime: &Runtime, root: WidgetId) -> (WidgetId, Point) {
    let arena = runtime.arena();
    let mut button_id = None;
    let mut offset = openapp_geo::space::Point::new(0.0, 0.0);
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let _ = w;
        if let Some(off) = runtime.published_child_scroll_for_test(id) {
            offset = Point::new(offset.x + off.x, offset.y + off.y);
        }
        if w.type_name() == "Button" {
            button_id = Some(id);
        }
        w.children(&mut stack);
    }
    (button_id.expect("the deep button is mounted"), offset)
}

fn ax_frame(update: &accesskit::TreeUpdate, id: WidgetId) -> accesskit::Rect {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == accesskit::NodeId(id.raw().get()))
        .and_then(|(_, n)| n.bounds())
        .expect("the button publishes with bounds")
}

#[test]
fn scrolled_viewport_shifts_published_ax_frames_by_the_offset() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4701));
        let root = runtime
            .scope_run(|| scroll_area(column().child(spacer_of(800.0)).child(button("Deep"))));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 300.0,
            height: 200.0,
        });

        // Paint once — pointer hit-tests (incl. the Scroll routing) read
        // paint-cached geometry.
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        let (button_id, off0) = find_button_and_offset(&runtime, root_id);
        assert_eq!(off0.y, 0.0, "unscrolled baseline");
        let frame0 = ax_frame(&runtime.publish_full_ax_tree().into_accesskit(), button_id);

        // Wheel-scroll the viewport down.
        let _ = runtime.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: openapp_geo::space::Point::new(150.0, 100.0),
            delta_x: 0.0,
            delta_y: 120.0,
            modifiers: Modifiers::NONE,
        });
        // The geometry preparation publishes the moved translation (the
        // mapping paint and accessibility read).
        runtime.prepare_geometry();

        // (a) non-vacuity: the viewport actually moved.
        let (_, off1) = find_button_and_offset(&runtime, root_id);
        assert!(
            off1.y > 0.0,
            "NON-VACUITY: the wheel scroll must move the viewport (got {off1:?})"
        );

        // (b) the published frame shifts by EXACTLY −off (window mapping —
        // the same translate paint applies). scale == 1 in the harness.
        let frame1 = ax_frame(&runtime.publish_full_ax_tree().into_accesskit(), button_id);
        let expected_y0 = frame0.y0 - off1.y as f64;
        assert!(
            (frame1.y0 - expected_y0).abs() < 0.5,
            "the AX frame must be WINDOW-MAPPED through the scroll offset: \
             unscrolled y0={} off={} ⇒ expected y0≈{expected_y0}, got {} — \
             an unmapped frame is exactly the live-smoke breakage (VoiceOver \
             boxes thrown off the moment the page scrolls)",
            frame0.y0,
            off1.y,
            frame1.y0,
        );
        assert!(
            (frame1.x0 - frame0.x0).abs() < 0.5,
            "no horizontal scroll ⇒ x unchanged"
        );
    });
}

/// Round-2 live-smoke fix — the INCREMENTAL publish path (the per-frame
/// TreeUpdate VoiceOver actually consumes) re-emits a scrolled viewport's
/// published descendants with freshly-mapped frames. Pre-fix the offset's
/// PaintOnly write dirtied only the (non-publishing) viewport, so no node
/// re-emitted and VO kept the pre-scroll boxes ("the boxes stay fixed
/// while I scroll").
#[test]
fn scroll_republishes_descendants_on_the_incremental_path() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4702));
        let root = runtime
            .scope_run(|| scroll_area(column().child(spacer_of(800.0)).child(button("Deep"))));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
        runtime.set_root(root_id);
        runtime.layout(Size {
            width: 300.0,
            height: 200.0,
        });
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let (button_id, _off) = find_button_and_offset(&runtime, root_id);

        // Establish the published baseline, then drain: with nothing dirty
        // a further publish emits NOTHING for the button (control).
        runtime
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(button_id);
        let update0 = runtime.publish_ax().into_accesskit();
        assert!(
            update0
                .nodes
                .iter()
                .any(|(id, _)| *id == accesskit::NodeId(button_id.raw().get())),
            "baseline publish carries the button"
        );
        let idle = runtime.publish_ax().into_accesskit();
        assert!(
            !idle
                .nodes
                .iter()
                .any(|(id, _)| *id == accesskit::NodeId(button_id.raw().get())),
            "CONTROL: an idle publish re-emits nothing for the button"
        );

        // Scroll → the offset Signal's PaintOnly write must extend the
        // dirty set to the published descendants…
        let _ = runtime.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: openapp_geo::space::Point::new(150.0, 100.0),
            delta_x: 0.0,
            delta_y: 120.0,
            modifiers: Modifiers::NONE,
        });
        runtime.apply_pending_signal_dirty();
        let (_, off) = find_button_and_offset(&runtime, root_id);
        assert!(off.y > 0.0, "NON-VACUITY: the viewport moved");

        // …so the next incremental publish RE-EMITS the button with the
        // freshly window-mapped frame.
        let update1 = runtime.publish_ax().into_accesskit();
        let node = update1
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(button_id.raw().get()))
            .map(|(_, n)| n)
            .expect(
                "the scroll must re-emit the viewport's published \
                 descendants on the incremental path — otherwise VoiceOver \
                 keeps the pre-scroll boxes",
            );
        let frame0 = ax_frame(&update0, button_id);
        let frame1 = node.bounds().expect("re-emitted with bounds");
        assert!(
            (frame1.y0 - (frame0.y0 - off.y as f64)).abs() < 0.5,
            "the re-emitted frame is window-mapped through the new offset"
        );
    });
}
