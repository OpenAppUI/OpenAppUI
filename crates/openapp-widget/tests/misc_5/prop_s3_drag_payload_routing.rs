//! **§3.7 (Drag-and-drop) — TypeId payload-routing property coverage (GREEN).**
//!
//! ARCHITECTURE.md §3.7: payload pair-matching is gated by `TypeId` equality —
//! a `Start<A>` followed by a `Drop<B>` (A ≠ B) is rejected silently (the
//! persisted payload is dropped, no handler invoked, `accepted=false`); a
//! `Start<A>` + `Drop<A>` (matching) routes the payload through to the
//! registered handler iff `can_accept` returns true.
//!
//! The existing `drag_typed_payload_runtime.rs::cross_type_drop_is_rejected_silently`
//! pins ONE cross-type pair (TabId→NoteId). This file broadens it to a
//! PROPERTY over an arbitrary set of distinct `'static` payload types and
//! arbitrary same-type / cross-type pairings, plus the `can_accept`
//! value-gating dimension. Driven through the orchestrator-seam
//! `Runtime::dispatch_drag_event::<T>` (the typed Drop arm).

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::drag::DragEvent;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use proptest::prelude::*;

use openapp_test_worker::on_main;

// Three DISTINCT 'static payload types — distinct TypeIds at the gate.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct TabId(u64);
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct ColorId(u64);

/// A full-viewport drop zone for `NoteId`, recording on_drop + the value it
/// received. `accepts` gates `can_accept`.
struct NoteDropZone {
    accepts: bool,
    dropped: Rc<Cell<bool>>,
    last_value: Rc<Cell<u64>>,
}
impl Renderable for NoteDropZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NoteDropZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NoteDropZone"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let accepts = self.accepts;
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins TypeId routing, not position).
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(
            move |any: &dyn std::any::Any,
                  _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                any.downcast_ref::<NoteId>().is_some() && accepts
            },
        );
        let dropped = self.dropped.clone();
        let last = self.last_value.clone();
        mount.drop_target({
            let handler = Rc::new(
                move |p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    dropped.set(true);
                    last.set(p.0);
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

/// Build a runtime whose root is a full-viewport `NoteDropZone`, ticked once.
fn build_note_zone_runtime(
    window_raw: u64,
    accepts: bool,
    dropped: Rc<Cell<bool>>,
    last_value: Rc<Cell<u64>>,
) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let zone = NoteDropZone {
        accepts,
        dropped,
        last_value,
    };
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(zone));
    runtime.set_root(root_id);
    let mut painter = MockPainter::default();
    runtime.tick(&[], VIEWPORT, &mut painter);
    runtime
}

/// Which payload type a Start/Drop generic uses.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Ty {
    Note,
    Tab,
    Color,
}

fn ty_strategy() -> impl Strategy<Value = Ty> {
    prop_oneof![Just(Ty::Note), Just(Ty::Tab), Just(Ty::Color)]
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=Start<A> then Drop<B> via the typed dispatch_drag_event seam is accepted IFF A==B==Note (the NoteId target's type) AND can_accept; any cross-type pair is rejected silently with accepted=false and on_drop never invoked — pins the §3.7 L932 TypeId-equality gate over arbitrary type pairs
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn typed_dispatch_routes_only_matching_typeid_pairs(
        start_ty in ty_strategy(),
        drop_ty in ty_strategy(),
        payload_val in 0u64..1000,
        accepts in any::<bool>(),
    ) {
        let (accepted, fired, last_val, drop_accepted_field) = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let guard = TestSubscriber::install();
                let subscriber = guard.subscriber();
                let dropped = Rc::new(Cell::new(false));
                let last = Rc::new(Cell::new(u64::MAX));
                let mut rt = build_note_zone_runtime(710, accepts, dropped.clone(), last.clone());

                let source_id = rt.root().expect("the mounted root is the live drag source");
                // Start with the start_ty payload.
                match start_ty {
                    Ty::Note => { rt.dispatch_drag_event::<NoteId>(DragEvent::Start { source_id, payload: NoteId(payload_val), cursor: CURSOR }); }
                    Ty::Tab => { rt.dispatch_drag_event::<TabId>(DragEvent::Start { source_id, payload: TabId(payload_val), cursor: CURSOR }); }
                    Ty::Color => { rt.dispatch_drag_event::<ColorId>(DragEvent::Start { source_id, payload: ColorId(payload_val), cursor: CURSOR }); }
                }
                // Drop dispatched with the drop_ty generic.
                let accepted = match drop_ty {
                    Ty::Note => rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR }),
                    Ty::Tab => rt.dispatch_drag_event::<TabId>(DragEvent::Drop { cursor: CURSOR }),
                    Ty::Color => rt.dispatch_drag_event::<ColorId>(DragEvent::Drop { cursor: CURSOR }),
                };
                let drops = subscriber.find("drag::drop", &[]);
                let field = drops.last().and_then(|r| {
                    r.fields.iter().find(|(k, _)| k == "accepted").map(|(_, v)| v.clone())
                });
                (accepted, dropped.get(), last.get(), field)
            })
        });

        // The ONLY route that fires on_drop: Start<Note> + Drop<Note> on an
        // ACCEPTING target. The zone only registers a NoteId handler, so:
        //   - any non-Note Drop generic → has_drop_target::<DropTy> is false
        //     → no invoke (accepted=false).
        //   - Start<non-Note> + Drop<Note> → the persisted slot's TypeId !=
        //     TypeId::of::<NoteId>() → cross-T mismatch arm drops payload
        //     (accepted=false).
        //   - Start<Note> + Drop<Note> + accepts=false → can_accept refuses.
        let should_fire = start_ty == Ty::Note && drop_ty == Ty::Note && accepts;
        prop_assert_eq!(
            accepted, should_fire,
            "start={:?} drop={:?} accepts={} → expected accepted={}, got {}",
            start_ty, drop_ty, accepts, should_fire, accepted
        );
        prop_assert_eq!(
            fired, should_fire,
            "on_drop fired={} but should_fire={} for start={:?} drop={:?} accepts={}",
            fired, should_fire, start_ty, drop_ty, accepts
        );
        // The trace `accepted` field MUST mirror the return value (U64(1)/U64(0)).
        prop_assert_eq!(
            drop_accepted_field,
            Some(OwnedFieldValue::U64(should_fire as u64)),
            "drag::drop trace `accepted` field must mirror the routing verdict"
        );
        // When (and only when) it fired, the handler received the EXACT value.
        if should_fire {
            prop_assert_eq!(last_val, payload_val, "routed payload value mismatch");
        } else {
            prop_assert_eq!(last_val, u64::MAX, "handler ran on a route that should be rejected");
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=can_accept value-dependent gating — a NoteId zone that accepts only even values fires on_drop iff the dropped value is even — pins that the verdict reads the payload VALUE not just the TYPE
proptest! {
    #![proptest_config(ProptestConfig::with_cases(80))]

    #[test]
    fn can_accept_gates_on_payload_value_not_just_type(value in 0u64..1000) {
        let fired = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let dropped = Rc::new(Cell::new(false));
                let last = Rc::new(Cell::new(u64::MAX));
                // Zone whose can_accept accepts only EVEN NoteId values.
                struct EvenOnlyZone {
                    dropped: Rc<Cell<bool>>,
                }
                impl Renderable for EvenOnlyZone {
                    fn paint(&self, _c: &mut PaintCtx<'_>, _b: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
                }
                impl Widget for EvenOnlyZone {
                    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
                    }
                    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                        None
                    }

                    fn type_name(&self) -> &'static str { "EvenOnlyZone" }
                    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {

                        // can_accept reads the VALUE: only even NoteIds accepted.
                        let can_accept: Rc<dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool> =
                            Rc::new(|any: &dyn std::any::Any, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                                any.downcast_ref::<NoteId>().map(|n| n.0 % 2 == 0).unwrap_or(false)
                            });
                        let d = self.dropped.clone();
                        mount.drop_target({ let handler=Rc::new(move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| d.set(true)); let accept=can_accept; openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value,pos)).resolve(move |value, pos| accept(value as &dyn std::any::Any,pos).then_some(openapp_widget::DropPlacement::Accept)) });

                        }
                }

                let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(711).unwrap()));
                let zone = EvenOnlyZone { dropped: dropped.clone() };
                let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(zone));
                rt.set_root(root_id);
                let mut painter = MockPainter::default();
                rt.tick(&[], VIEWPORT, &mut painter);
                let _ = last;

                let source_id = rt.root().expect("the mounted root is the live drag source");
                rt.dispatch_drag_event::<NoteId>(DragEvent::Start { source_id, payload: NoteId(value), cursor: CURSOR });
                rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR });
                dropped.get()
            })
        });
        prop_assert_eq!(
            fired, value % 2 == 0,
            "EvenOnlyZone fired on_drop={} for value={} — can_accept must gate on the VALUE (even ⇒ accept)",
            fired, value
        );
    }
}
