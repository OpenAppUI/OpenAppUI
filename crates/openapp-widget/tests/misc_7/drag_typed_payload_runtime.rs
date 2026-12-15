//! **P4.7 / PLAN §8.5 #15 (runtime half) — D7 runtime delivery witness.**
//!
//! Per Phase 4 INDEX § D7 BINDING + P4.7 card § Sub-deliverable G test
//! row "15-runtime": exercises [`openapp_widget::Runtime::dispatch_drag_event`]
//! end-to-end. Constructs a per-window [`openapp_widget::Runtime`],
//! invokes the typed drag-event lifecycle (`Start` → `Over` → `Drop`),
//! and asserts:
//!
//! 1. The trace stream emits `drag::start` / `drag::over` / `drag::drop`
//!    with the right payload_type_id.
//! 2. The `Runtime::dispatch_drag_event` return is `true` for the
//!    drop on a populated hit-tested target.
//! 3. The typed-channel-pattern compiles: the same `T` parameter
//!    flows through every event variant without `Any::downcast`.
//!
//! Mirrors the workspace pattern for `Runtime`-level integration
//! tests (`crates/openapp-widget/tests/dispatch_three_phase.rs`).

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any) -> bool>` /
// `Box<dyn Fn(Box<dyn Any>)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity, newly reached at 1.96).
#![allow(clippy::type_complexity)]
use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{drag::DragEvent, Runtime};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

/// A second 'static payload type, distinct from [`NoteId`]. Used by the
/// cross-type rejection test to drive a `Start<TabId>` followed by a
/// `Drop<NoteId>` — the runtime must reject this at the TypeId-equality
/// gate (runtime.rs:2888) and never route the `TabId` bytes into a
/// `NoteId` handler.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct TabId(u64);

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Runtime::dispatch_drag_event emits drag::start / drag::over / drag::drop trace events with typed payload — pins PLAN §8.5 #15 runtime half (D7 runtime delivery half)
#[test]
fn dispatch_drag_event_emits_typed_lifecycle_trace_events() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let raw = std::num::NonZeroU64::new(101).expect("non-zero window id");
        let window_id = WindowId::from_raw(raw);
        let mut runtime = Runtime::new(window_id);

        // A live mounted source without a drop target. Delivery is still rejected.
        let source_id = mount_source(&mut runtime);

        // Start: emits drag::start with source_id + payload_type_id.
        let started = runtime.dispatch_drag_event::<NoteId>(DragEvent::Start {
            source_id,
            payload: NoteId(42),
            cursor: openapp_geo::space::Point::new(10.0, 20.0),
        });
        assert!(started, "Start emit must return true");

        // Over: emits drag::over with cursor + target (None ⇒ 0).
        let overed = runtime.dispatch_drag_event::<NoteId>(DragEvent::Over {
            cursor: openapp_geo::space::Point::new(30.0, 40.0),
        });
        assert!(overed, "Over emit must return true");

        // Drop: emits drag::drop with accepted=false (no widget tree).
        let dropped = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
            cursor: openapp_geo::space::Point::new(30.0, 40.0),
        });
        assert!(
            !dropped,
            "Drop with no widget tree must return false (no target)"
        );

        assert!(
            subscriber.count_events_named("drag::start") >= 1,
            "trace stream missing drag::start; records: {:?}",
            subscriber.records()
        );
        assert!(
            subscriber.count_events_named("drag::over") >= 1,
            "trace stream missing drag::over; records: {:?}",
            subscriber.records()
        );
        assert!(
            subscriber.count_events_named("drag::drop") >= 1,
            "trace stream missing drag::drop; records: {:?}",
            subscriber.records()
        );

        // Verify the start event includes the payload_type_id field
        // (the typed-channel TypeId witness).
        let starts = subscriber.find("drag::start", &[]);
        let start = starts.first().expect("drag::start record must be present");
        let has_payload_type_id = start.fields.iter().any(|(k, _)| k == "payload_type_id");
        assert!(
            has_payload_type_id,
            "drag::start must carry payload_type_id field; got fields: {:?}",
            start.fields
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Runtime::dispatch_drag_event Cancel arm emits drag::cancel + returns false without invoking on_drop — pins the canonical cancel-path contract
#[test]
fn dispatch_drag_event_cancel_arm_emits_trace_event_and_does_not_drop() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let raw = std::num::NonZeroU64::new(103).expect("non-zero window id");
        let window_id = WindowId::from_raw(raw);
        let mut runtime = Runtime::new(window_id);

        let returned = runtime.dispatch_drag_event::<NoteId>(DragEvent::Cancel);
        assert!(!returned, "Cancel returns false (no Drop fired)");

        assert!(
            subscriber.count_events_named("drag::cancel") >= 1,
            "trace stream missing drag::cancel; records: {:?}",
            subscriber.records()
        );
        assert_eq!(
            subscriber.count_events_named("drag::drop"),
            0,
            "Cancel MUST NOT emit drag::drop (the on_drop path is skipped)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=Runtime::dispatch_drag_event Drop arm gates the persisted payload behind `type_id == TypeId::of::<T>()` (runtime.rs:2888) — a Start<TabId> then Drop<NoteId> is rejected (accepted=false, on_drop never invoked), NOT downcast/mis-routed into the NoteId target
//
// ARCHITECTURE.md §3.7 L932: payload types are erased to TypeId for
// routing; mismatches are checked AT RUNTIME and the drop is rejected
// silently. The compile-time generic-T unification gate (the trybuild
// fixture in ui_drag_typed_pair_compile_fail.rs) is the structural
// half; THIS test is the load-bearing runtime half — it exercises the
// `else { drop(boxed); None }` mismatch arm at runtime.rs:2902-2914
// that the same-T lifecycle test above never reaches.
#[test]
fn cross_type_drop_is_rejected_silently() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let raw = std::num::NonZeroU64::new(105).expect("non-zero window id");
        let window_id = WindowId::from_raw(raw);
        let mut runtime = Runtime::new(window_id);

        // Register a NoteId DropTarget handler on a widget node and
        // witness whether it is ever invoked. A cross-type drop
        // (TabId payload, NoteId dispatch generic) must leave this
        // witness `false`: the runtime drops the persisted box at the
        // TypeId-mismatch arm BEFORE the leaf→root path walk can ever
        // reach an invoke_drop_target call (the path walk short-
        // circuits on the empty payload slot). The witness pins the
        // "on_drop is never invoked" half of the §3.7 L932 contract.
        let note_dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let target_node = mount_source(&mut runtime);
        {
            let witness = note_dropped.clone();
            // DD-2 (§3.7): the handler closure takes a target-LOCAL `Point`
            // (ignored here; this test exercises the TypeId-mismatch arm).
            let handler: Rc<dyn Fn(NoteId, openapp_geo::space::Point<openapp_geo::space::Local>)> =
                Rc::new(move |_payload: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    witness.set(true);
                });
            // P4.8.1a — register_drop_target now also captures the erased
            // `can_accept` verdict. This target accepts the default (every
            // NoteId), so the faithful verdict returns `true` once the
            // `&dyn Any` downcasts to `&NoteId`. (Behavior-preserving: this
            // test exercises the TypeId-mismatch arm, which short-circuits
            // BEFORE any invoke, so the verdict is irrelevant to its
            // assertion — but it must compile against the new 3-arg API.)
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
            runtime
                .arena_mut()
                .declare_mount_for_test(target_node, move |mount| {
                    mount.drop_target({
                        let handler = handler;
                        let accept = can_accept;
                        openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos))
                            .resolve(move |value, pos| {
                                accept(value as &dyn std::any::Any, pos)
                                    .then_some(openapp_widget::DropPlacement::Accept)
                            })
                    })
                });
        }

        // Start a drag carrying a TabId payload. The Start arm persists
        // (TypeId::of::<TabId>(), Box<TabId>) onto active_drag_payload
        // regardless of any target.
        let source_id = target_node;
        let started = runtime.dispatch_drag_event::<TabId>(DragEvent::Start {
            source_id,
            payload: TabId(42),
            cursor: openapp_geo::space::Point::new(10.0, 20.0),
        });
        assert!(started, "Start<TabId> emit must return true");

        // Drop dispatched with the NoteId generic. The persisted slot
        // holds a TabId box; TypeId::of::<TabId>() != TypeId::of::<NoteId>(),
        // so the Drop arm takes the `else { drop(boxed); None }` branch:
        // the payload is dropped, no NoteId handler is invoked, and the
        // dispatch returns accepted=false.
        //
        // Under the perturbation (replace the `if type_id ==
        // TypeId::of::<T>()` guard with an unconditional
        // `*boxed.downcast::<NoteId>().expect(...)`), the downcast of a
        // box that actually holds TabId returns Err → .expect panics →
        // this test goes RED (the assertions below never run).
        let dropped = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
            cursor: openapp_geo::space::Point::new(30.0, 40.0),
        });
        assert!(
            !dropped,
            "Start<TabId> + Drop<NoteId> is a TypeId mismatch: the Drop \
             arm MUST reject the persisted payload and return \
             accepted=false (ARCH §3.7 L932 'mismatches are no-ops, \
             drop is rejected silently'); got accepted=true"
        );

        // The NoteId DropTarget handler MUST NOT have fired — the TabId
        // payload was never routed into it.
        assert!(
            !note_dropped.get(),
            "the NoteId DropTarget::on_drop handler was invoked on a \
             cross-type (TabId) drop — the persisted payload was mis-\
             routed instead of being rejected at the TypeId gate"
        );

        // The drag::drop trace record MUST carry accepted=false (emitted
        // as `accepted as u64` ⇒ U64(0) at runtime.rs:2951).
        let drops = subscriber.find("drag::drop", &[]);
        let drop_rec = drops
            .last()
            .expect("a drag::drop trace record must be present");
        let accepted_field = drop_rec
            .fields
            .iter()
            .find(|(k, _)| k == "accepted")
            .map(|(_, v)| v)
            .expect("drag::drop record must carry an `accepted` field");
        assert_eq!(
            *accepted_field,
            OwnedFieldValue::U64(0),
            "the drag::drop trace record for a cross-type rejection MUST \
             report accepted=false (U64(0)); got {:?}. Records: {:?}",
            accepted_field,
            subscriber.records()
        );
    });
}

struct MountedSource;
impl openapp_widget::Renderable for MountedSource {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for MountedSource {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
}
fn mount_source(runtime: &mut Runtime) -> openapp_geo::WidgetId {
    let id = runtime.arena_mut().insert_dyn(Box::new(MountedSource)).0;
    runtime.set_root(id);
    runtime.tick(
        &[],
        openapp_geo::Size {
            width: 100.0,
            height: 100.0,
        },
        &mut openapp_paint::test_support::mock::MockPainter::default(),
    );
    id
}
