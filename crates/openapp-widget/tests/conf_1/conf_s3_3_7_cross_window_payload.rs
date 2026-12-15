//! **§3.7 SPEC-CONFORMANCE — cross-window drag does NOT forward the
//! PAYLOAD across the window boundary; the destination window's `on_drop`
//! never receives the dropped value. Genuine behavioral RED.**
//!
//! DOC FEATURE (ARCHITECTURE.md §3.7 L944, "Runtime mechanics"):
//!   "Cross-window drag works identically — the framework forwards the
//!    PAYLOAD across window boundaries within the same app process."
//!   The topmost matching target during drop receives `on_drop` — including
//!   when the drag started in one window and is released over a target in a
//!   DIFFERENT window of the same app process.
//!
//! CODE GAP: the orchestrator-level seam
//!   `crates/openapp-widget/src/app.rs:1102 WidgetApp::dispatch_drag_event`
//!   forwards each `DragEvent` to `target_window`'s per-window `Runtime` and
//!   emits `drag::cross_window_forward` on a window-boundary crossing — but
//!   the active drag's typed payload is persisted on the SOURCE window's
//!   per-`Runtime` slot
//!   (`crates/openapp-widget/src/runtime.rs:728 active_drag_payload`,
//!   populated by the `DragEvent::Start` arm). `DragEvent::Over` / `Drop`
//!   carry NO payload (`crates/openapp-widget/src/drag.rs:288-301`), so when
//!   a `Drop` is forwarded to a DIFFERENT window's runtime, that runtime's
//!   `active_drag_payload` is `None` — its Drop arm
//!   (`runtime.rs:3139-3171`) takes an empty slot, emits `accepted=false`,
//!   and NEVER invokes the destination target's `on_drop`. The payload is
//!   not migrated to the destination runtime; only the trace event crosses
//!   the boundary.
//!
//! GREENS WHEN: `WidgetApp::dispatch_drag_event` migrates the in-flight
//!   typed payload to the destination window's runtime on a boundary
//!   crossing (so the destination Drop arm recovers it and invokes the
//!   matching `DropTarget::on_drop`). The witness below — a `DropTarget`
//!   installed in WINDOW B whose `on_drop` flips a cell — flips to `true`
//!   only when the cross-window payload-forward lands.
//!
//! ───────────────────────────────────────────────────────────────────
//! RED-FOR-THE-RIGHT-REASON — genuine behavioral assertion (NOT a
//! tautology, NOT a compile-absence snapshot):
//!
//! This drives the REAL production path end-to-end:
//!   1. Two registered runtimes (MAIN = window A, a fresh window B).
//!   2. A real `DropTarget<NoteId>` installed in window B's runtime via
//!      `insert_dyn` (firing the `register_drop_targets` lazy hook) +
//!      `set_root` + a `tick` so window B's `WidgetBounds` is populated and
//!      the Drop arm's hit-test resolves onto the zone.
//!   3. `Start` dispatched to window A — primes window A's payload slot.
//!   4. `Over` dispatched to window B — the boundary crossing
//!      (`drag::cross_window_forward` fires, proving the orchestrator KNOWS
//!      it crossed).
//!   5. `Drop` dispatched to window B — onto the laid-out zone.
//!
//! The assertion: window B's target received `on_drop` with the payload.
//! Today the payload never reached window B's runtime, so `on_drop` never
//! ran → the witness is `false` → RED. A SANITY check asserts the boundary
//! crossing DID fire (so the test is exercising the real cross-window path,
//! not silently degenerating to a same-window drop). No hardcoded constant,
//! no `#[should_panic]`, no source-text scan — the witness is the
//! destination handler's observable side effect, and the only way to flip
//! it is to actually forward the payload across the boundary.
//!
//! DO NOT `#[ignore]` this test or weaken it to a same-window drop to make
//! the workspace green — it is a TRACKED intentional RED.

#![forbid(unsafe_code)]
// Drop closure types are boxed `Rc<dyn Fn ...>` adapters; a type alias per
// site would not improve clarity (clippy 1.96 type_complexity).
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::drag::DragEvent;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

/// A `DropTarget<NoteId>` installed in WINDOW B. Fills its viewport so any
/// Drop cursor hit-tests onto it. Its registered `on_drop` records the
/// payload value it received — the cross-window forwarding witness.
struct CrossWindowZone {
    /// `Some(value)` iff `on_drop` ran with that payload. Stays `None` when
    /// the payload never crosses the boundary.
    received: Rc<Cell<Option<u64>>>,
}

impl Renderable for CrossWindowZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CrossWindowZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CrossWindowZone"
    }

    /// Canonical `DropTarget<T>` registration body — register the `on_drop`
    /// handler (records the payload) + an accept-all `can_accept` verdict.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let received = self.received.clone();
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins cross-window payload delivery).
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(
            |any: &dyn std::any::Any,
             _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                any.downcast_ref::<NoteId>().is_some()
            },
        );
        mount.drop_target({
            let handler = Rc::new(
                move |p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    received.set(Some(p.0));
                },
            );
            let accept = can_accept;
            openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos)).resolve(
                move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                },
            )
        });
    }
}

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};
const DROP_CURSOR: Point = openapp_geo::space::Point::new(80.0, 80.0);
const PAYLOAD_VALUE: u64 = 99;

// INTENTIONAL RED — §3.7 L944: cross-window drag must forward the PAYLOAD
// to the destination window so the destination target's on_drop receives
// it. Today the payload stays on the source runtime's slot; the
// destination runtime drops an empty slot → on_drop never runs.
#[test]
fn cross_window_drop_delivers_payload_to_destination_on_drop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let received: Rc<Cell<Option<u64>>> = Rc::new(Cell::new(None));

            // Minimal root for window A (MAIN); we never drop here.
            let body =
                || WidgetApp::root(openapp_widget::test_support::BadContainer::new(NoopLeaf));
            let mut app = WidgetApp::new(body);
            let window_a = WindowId::MAIN;

            // Window B: a fresh window with a real DropTarget<NoteId> zone.
            let window_b = app.create_window(WindowConfig::default());
            assert_ne!(window_a, window_b, "create_window must mint a fresh id");

            {
                let rt_b = app
                    .runtime_mut(window_b)
                    .expect("window B runtime must be registered");
                let zone = CrossWindowZone {
                    received: received.clone(),
                };
                // insert_dyn fires the register_drop_targets lazy hook so
                // the on_drop closure lands in window B's drop-target
                // registry under (id, TypeId::of::<NoteId>()).
                let (zone_id, _h) = rt_b.arena_mut().insert_dyn(Box::new(zone));
                rt_b.set_root(zone_id);
                // Tick window B so its layout pass populates WidgetBounds —
                // the Drop arm hit-tests against it.
                let mut painter = MockPainter::default();
                rt_b.tick(&[], VIEWPORT, &mut painter);
            }

            // Step 1: Start the drag in WINDOW A — primes window A's
            // active_drag_payload slot with NoteId(99).
            let source_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            app.dispatch_drag_event::<NoteId>(
                window_a,
                DragEvent::Start {
                    source_id,
                    payload: NoteId(PAYLOAD_VALUE),
                    cursor: openapp_geo::space::Point::new(5.0, 5.0),
                },
            );

            // Step 2: Over into WINDOW B — the boundary crossing. The
            // orchestrator fires drag::cross_window_forward (proving it
            // KNOWS the drag crossed A→B).
            app.dispatch_drag_event::<NoteId>(
                window_b,
                DragEvent::Over {
                    cursor: DROP_CURSOR,
                },
            );

            // Step 3: Drop in WINDOW B — onto the laid-out zone. A
            // conformant orchestrator has migrated the payload to window B's
            // runtime, so window B's Drop arm recovers NoteId(99) and invokes
            // the zone's on_drop.
            app.dispatch_drag_event::<NoteId>(
                window_b,
                DragEvent::Drop {
                    cursor: DROP_CURSOR,
                },
            );

            // SANITY: the test really exercised the cross-window path (the
            // boundary crossing fired), not a degenerate same-window drop.
            let crossings = subscriber.count_events_named("drag::cross_window_forward");
            assert_eq!(
                crossings,
                1,
                "scaffold: the A→B boundary crossing must fire exactly once \
                 (proves this test drives the real cross-window path); got \
                 {crossings}. Records: {:?}",
                subscriber.records()
            );

            // CANONICAL ASSERTION (§3.7 L944): window B's DropTarget must
            // have received the payload forwarded across the boundary.
            assert_eq!(
                received.get(),
                Some(PAYLOAD_VALUE),
                "INTENTIONAL RED (§3.7 L944): a drag started in window A and \
                 dropped on a DropTarget<NoteId> in window B must deliver the \
                 PAYLOAD (NoteId({PAYLOAD_VALUE})) to that target's on_drop. \
                 The payload was persisted on window A's runtime \
                 (active_drag_payload); WidgetApp::dispatch_drag_event \
                 (app.rs:1102) forwards Over/Drop — which carry no payload — \
                 to window B's runtime without migrating the in-flight payload \
                 across the boundary, so window B's Drop arm \
                 (runtime.rs:3139) takes an EMPTY slot and never invokes \
                 on_drop. Got received={:?}. Greens when the orchestrator \
                 migrates the typed payload to the destination window's \
                 runtime on a boundary crossing.",
                received.get()
            );
        });
    });
}

/// Trivial leaf widget for window A's root body.
struct NoopLeaf;

impl Renderable for NoopLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for NoopLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 0.0,
            height: 0.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
