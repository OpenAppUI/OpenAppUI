//! **P4.7 / PLAN §8.5 #16 — cross-window forwarding witness.**
//!
//! Per Phase 4 INDEX § D7 BINDING + P4.7 card § Sub-deliverable G test
//! row "16": two-window cross-window same-process drag forwarding via
//! [`openapp_widget::WidgetApp::dispatch_drag_event`]. The
//! orchestrator-level seam tracks the prior-window cache; when the
//! next non-cancel drag event targets a DIFFERENT window, the
//! `drag::cross_window_forward` trace event fires exactly ONCE.
//!
//! The test:
//!
//! 1. Constructs a `WidgetApp` with TWO registered runtimes
//!    (`WindowId::MAIN` + a freshly-allocated second window via
//!    `WidgetApp::create_window`).
//! 2. Dispatches `DragEvent::Start` targeting MAIN.
//! 3. Dispatches `DragEvent::Over` targeting the second window — this
//!    crossing fires `drag::cross_window_forward` exactly once.
//! 4. Dispatches a second `DragEvent::Over` STILL targeting the
//!    second window — no additional `drag::cross_window_forward`
//!    fires (the prior-window cache is up to date).
//! 5. Dispatches `DragEvent::Drop` targeting the second window — no
//!    additional `drag::cross_window_forward` (still the same
//!    target).
//!
//! Assertion: `count_events_named("drag::cross_window_forward") == 1`.
//!
//! Per the original P4.7 card body (which references TabPanel
//! HISTORICALLY post-AMEND): "Test #16 greps the trace stream for the
//! named trace event; the count must be exactly 1 for the single A→B
//! crossing in the test. Reverse-direction (B→A) would fire a
//! second event; the test doesn't drive that path."

#![forbid(unsafe_code)]

use openapp_geo::{Point, WidgetId};
use openapp_platform::App;
use openapp_trace::TestSubscriber;
use openapp_widget::{drag::DragEvent, WidgetApp};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=WidgetApp::dispatch_drag_event emits drag::cross_window_forward exactly once per window-boundary crossing (PLAN §8.5 #16) — pins D7 cross-window forwarding seam
#[test]
fn cross_window_forward_trace_fires_once_per_boundary_crossing() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        // Minimal root body — we don't need a populated arena to
        // exercise the trace seam.
        let body = || {
            WidgetApp::root(openapp_widget::test_support::BadContainer::new(
                openapp_widget::test_support::BadContainer::new(noop_widget()),
            ))
        };
        let mut app = WidgetApp::new(body);
        // Allocate a second window via the App trait surface.
        let window_b = app.create_window(openapp_platform::WindowConfig::default());
        let window_a = openapp_platform::WindowId::MAIN;
        assert_ne!(window_a, window_b, "create_window must mint a fresh id");

        // Step 1: Start in window A.
        let source_id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
        app.dispatch_drag_event::<NoteId>(
            window_a,
            DragEvent::Start {
                source_id,
                payload: NoteId(99),
                cursor: Point::new(5.0, 5.0),
            },
        );

        // Step 2: Over in window B — boundary crossing! 1×
        // drag::cross_window_forward fires.
        app.dispatch_drag_event::<NoteId>(
            window_b,
            DragEvent::Over {
                cursor: Point::new(50.0, 50.0),
            },
        );

        // Step 3: Second Over still in window B — no additional
        // drag::cross_window_forward.
        app.dispatch_drag_event::<NoteId>(
            window_b,
            DragEvent::Over {
                cursor: Point::new(55.0, 55.0),
            },
        );

        // Step 4: Drop in window B — no additional cross-window-
        // forward (target unchanged).
        app.dispatch_drag_event::<NoteId>(
            window_b,
            DragEvent::Drop {
                cursor: Point::new(55.0, 55.0),
            },
        );

        // Assertion: exactly ONE cross-window-forward event.
        let crossings = subscriber.count_events_named("drag::cross_window_forward");
        assert_eq!(
            crossings,
            1,
            "expected exactly 1 drag::cross_window_forward for A→B crossing; \
             got {crossings}. Records: {:?}",
            subscriber.records()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Cancel clears the cross-window cache without emitting drag::cross_window_forward — pins the cancel-arm semantic on the orchestrator-level seam
#[test]
fn cancel_does_not_emit_cross_window_forward() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let body = || {
            WidgetApp::root(openapp_widget::test_support::BadContainer::new(
                noop_widget(),
            ))
        };
        let mut app = WidgetApp::new(body);
        let window_b = app.create_window(openapp_platform::WindowConfig::default());

        // Start, then cross to B, then Cancel.
        let source_id = WidgetId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        app.dispatch_drag_event::<NoteId>(
            openapp_platform::WindowId::MAIN,
            DragEvent::Start {
                source_id,
                payload: NoteId(1),
                cursor: Point::new(0.0, 0.0),
            },
        );
        app.dispatch_drag_event::<NoteId>(
            window_b,
            DragEvent::Over {
                cursor: Point::new(1.0, 1.0),
            },
        );
        let pre_cancel_crossings = subscriber.count_events_named("drag::cross_window_forward");
        assert_eq!(pre_cancel_crossings, 1, "first Over crosses A→B");

        // Cancel does NOT emit cross-window-forward (per the v0.1
        // contract; cancel is a terminal state, not a crossing).
        app.dispatch_drag_event::<NoteId>(openapp_platform::WindowId::MAIN, DragEvent::Cancel);

        let post_cancel_crossings = subscriber.count_events_named("drag::cross_window_forward");
        assert_eq!(
            post_cancel_crossings, pre_cancel_crossings,
            "Cancel must NOT increment drag::cross_window_forward; before={pre_cancel_crossings} after={post_cancel_crossings}"
        );
    });
}

/// Construct a trivial leaf Widget for arena population. Uses the
/// canonical `Spacer` shape via in-crate `test_support::BadContainer`'s
/// wrapper pattern — but since we don't have Spacer reachable from
/// the openapp-widget test crate boundary directly, we use the
/// canonical `test_support::BadContainer` recursively with a no-op
/// inner widget defined inline.
fn noop_widget() -> NoopLeaf {
    NoopLeaf
}

struct NoopLeaf;

impl openapp_widget::Renderable for NoopLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for NoopLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(openapp_geo::Size {
            width: 0.0,
            height: 0.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}
