//! **§3.7 (Drag-and-drop) — invalid-sequence robustness coverage (GREEN).**
//!
//! The typed orchestrator-seam `Runtime::dispatch_drag_event::<T>` trusts the
//! orchestrator for in-flight-drag invariance, but must still be TOTAL — no
//! input ordering may panic or mis-route a payload. This file pins the
//! degenerate orderings the lifecycle tests never reach:
//!   - Cancel before any Start
//!   - Drop before any Start (empty payload slot ⇒ accepted=false)
//!   - Over before any Start
//!   - two Starts without an intervening Cancel/Drop (second overwrites)
//!   - Drop twice without an intervening Start (second finds empty slot)
//!   - Cancel after a completed Drop (idempotent)
//!
//! Each asserts the OBSERVABLE behavior (return value + trace `accepted`) and
//! that no on_drop is mis-invoked. These complement the property file's random
//! sequences with named, assertion-bearing degenerate cases.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::drag::DragEvent;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

/// Full-viewport accepting drop zone, recording how many times on_drop ran.
struct CountingZone {
    drop_count: Rc<Cell<u32>>,
}
impl Renderable for CountingZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CountingZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CountingZone"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins no-panic under invalid sequences).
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
        let c = self.drop_count.clone();
        mount.drop_target({
            let handler = Rc::new(
                move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    c.set(c.get() + 1)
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
    width: 100.0,
    height: 100.0,
};
const CURSOR: Point = openapp_geo::space::Point::new(50.0, 50.0);

fn build_zone_runtime(window_raw: u64, drop_count: Rc<Cell<u32>>) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let zone = CountingZone { drop_count };
    let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(zone));
    rt.set_root(root_id);
    let mut painter = MockPainter::default();
    rt.tick(&[], VIEWPORT, &mut painter);
    rt
}

fn src_id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(7).unwrap())
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Cancel before any Start returns false, emits drag::cancel, fires no on_drop — pins the cancel-empty-slot arm is total
#[test]
fn cancel_before_start_is_a_safe_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let count = Rc::new(Cell::new(0));
            let mut rt = build_zone_runtime(820, count.clone());

            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Cancel);
            assert!(!r, "Cancel before Start returns false");
            assert_eq!(subscriber.count_events_named("drag::cancel"), 1);
            assert_eq!(count.get(), 0, "no on_drop may run");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Drop before any Start finds an empty payload slot → accepted=false, no on_drop — pins the Drop-without-Start no-op arm
#[test]
fn drop_before_start_returns_false_and_fires_nothing() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let count = Rc::new(Cell::new(0));
            let mut rt = build_zone_runtime(821, count.clone());

            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });
            assert!(!r, "Drop with no prior Start (empty slot) returns false");
            assert_eq!(count.get(), 0, "no on_drop on an empty-slot Drop");
            assert_eq!(
                subscriber.count_events_named("drag::drop"),
                1,
                "drop trace still fires"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Over before any Start emits drag::over but fires no on_drop and does not panic — pins the Over-without-Start arm
#[test]
fn over_before_start_is_safe() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let count = Rc::new(Cell::new(0));
            let mut rt = build_zone_runtime(822, count.clone());

            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Over { cursor: CURSOR });
            assert!(
                r,
                "Over emit returns true (it always reports the hit-test ran)"
            );
            assert!(subscriber.count_events_named("drag::over") >= 1);
            assert_eq!(count.get(), 0, "Over never fires on_drop");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=two Starts without an intervening terminal → the second overwrites the slot; a following Drop delivers the SECOND payload exactly once — pins the "overwrite-not-stack" in-flight arm
#[test]
fn double_start_overwrites_and_drops_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count = Rc::new(Cell::new(0));
            let last = Rc::new(Cell::new(u64::MAX));
            // Custom zone capturing the delivered value.
            struct CapZone {
                count: Rc<Cell<u32>>,
                last: Rc<Cell<u64>>,
            }
            impl Renderable for CapZone {
                fn paint(&self, _c: &mut PaintCtx<'_>, _b: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
            }
            impl Widget for CapZone {
                fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                    Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
                }
                fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                    None
                }

                fn type_name(&self) -> &'static str {
                    "CapZone"
                }
                fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
                    // DD-2 (§3.7): the mirror closures take a target-LOCAL
                    // `Point` (ignored here — this file pins no-panic).
                    let can_accept: Rc<dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool> =
                        Rc::new(|any: &dyn std::any::Any, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                            any.downcast_ref::<NoteId>().is_some()
                        });
                    let c = self.count.clone();
                    let l = self.last.clone();
                    mount.drop_target({ let handler=Rc::new(move |p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                            c.set(c.get() + 1);
                            l.set(p.0);
                        }); let accept=can_accept; openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value,pos)).resolve(move |value, pos| accept(value as &dyn std::any::Any,pos).then_some(openapp_widget::DropPlacement::Accept)) });
                }
            }

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(823).unwrap()));
            let zone = CapZone {
                count: count.clone(),
                last: last.clone(),
            };
            let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(zone));
            rt.set_root(root_id);
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter);

            rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id: rt.root().unwrap_or_else(src_id),
                payload: NoteId(111),
                cursor: CURSOR,
            });
            rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id: rt.root().unwrap_or_else(src_id),
                payload: NoteId(222),
                cursor: CURSOR,
            });
            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });

            assert!(
                r,
                "the Drop after a double-Start must succeed on the accepting zone"
            );
            assert_eq!(
                count.get(),
                1,
                "exactly one on_drop fires (slot was overwritten, not stacked)"
            );
            assert_eq!(
                last.get(),
                222,
                "the SECOND Start's payload is delivered (overwrite-wins)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Drop twice without an intervening Start → first delivers, second finds an empty slot (accepted=false) → on_drop fires exactly once total — pins the slot-cleared-on-drop invariant
#[test]
fn double_drop_delivers_at_most_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count = Rc::new(Cell::new(0));
            let mut rt = build_zone_runtime(824, count.clone());

            rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id: rt.root().unwrap_or_else(src_id),
                payload: NoteId(5),
                cursor: CURSOR,
            });
            let first = rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });
            let second = rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });

            assert!(first, "first Drop succeeds");
            assert!(!second, "second Drop finds an empty slot → accepted=false");
            assert_eq!(
                count.get(),
                1,
                "on_drop fires exactly once (the slot was cleared by the first Drop)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Cancel after a completed Drop is idempotent (empty slot) — pins terminal-after-terminal safety
#[test]
fn cancel_after_drop_is_idempotent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let count = Rc::new(Cell::new(0));
            let mut rt = build_zone_runtime(825, count.clone());

            rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id: rt.root().unwrap_or_else(src_id),
                payload: NoteId(5),
                cursor: CURSOR,
            });
            rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });
            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Cancel);

            assert!(!r, "Cancel after Drop returns false");
            assert_eq!(count.get(), 1, "the Cancel must not re-fire on_drop");
            assert_eq!(subscriber.count_events_named("drag::cancel"), 1);
            assert_eq!(subscriber.count_events_named("drag::drop"), 1);
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=a Drop on a runtime with NO widget tree (root=None) returns false without panic — pins the empty-tree hit-test path
#[test]
fn drop_on_empty_tree_is_safe() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // No root installed.
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(826).unwrap()));
            let started = rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id: rt.root().unwrap_or_else(src_id),
                payload: NoteId(5),
                cursor: CURSOR,
            });
            assert!(!started, "a fabricated source cannot own a drag");
            let r = rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });
            assert!(
                !r,
                "Drop with no widget tree (root=None) returns false, no panic"
            );
        });
    });
}
