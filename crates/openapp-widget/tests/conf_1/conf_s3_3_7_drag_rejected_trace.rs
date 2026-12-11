//! **§3.7 DEFENSIVE-CODE conformance — a TypeId-mismatch drop stays a
//! SILENT no-op, but MUST emit a `drag::rejected` trace event (quiet ≠
//! undebuggable). Genuine behavioral RED.**
//!
//! DOC FEATURE (ARCHITECTURE.md §3.7, "Type matching"):
//!   "Payload types are erased to `TypeId` for routing. […] mismatches
//!    are no-ops (drop is rejected silently with no error)."
//!   The drop of a mismatched payload is a DESIGNED silent no-op —
//!   `accepted=false`, no `on_drop`, no panic, no user-facing error.
//!
//! DD-5 DEFENSIVE-CODE OWNER RULING (quiet ≠ undebuggable): the silent
//!   drop MUST still be OBSERVABLE to a debugger — the runtime emits a
//!   `drag::rejected` trace event carrying BOTH the stored-payload
//!   `TypeId` (what was in flight) and the dispatch-generic `TypeId`
//!   (what the Drop was dispatched as), so the "why was my drop
//!   silently ignored" question is answerable from the trace stream. A
//!   trace event is OBSERVABILITY, not a user-facing error, so it is
//!   fully consistent with the doc's "no error" clause.
//!
//! CODE GAP: the mismatch site is the `else` branch of the persisted-
//!   slot TypeId gate in `Runtime::dispatch_drag_event<T>`'s Drop arm
//!   (`crates/openapp-widget/src/runtime.rs`, the
//!   `if type_id == TypeId::of::<T>() { … } else { drop(boxed); None }`
//!   branch). Today that branch drops the box and returns `None`
//!   SILENTLY with NO trace — `drag::rejected` is emitted NOWHERE in
//!   the tree. So the count is 0 → RED.
//!
//! GREENS WHEN: the mismatch branch emits
//!   `openapp_trace::event!("drag::rejected", …)` carrying the stored
//!   `TypeId` and `TypeId::of::<T>()` as distinct fields BEFORE dropping
//!   the box (the drop stays a silent no-op — the trace does not disturb
//!   `accepted=false` or the never-fired handler).
//!
//! ───────────────────────────────────────────────────────────────────
//! RED-FOR-THE-RIGHT-REASON — the trace IS the spec-mandated deliverable
//! here (not a proxy for other state — the drop is a DESIGNED silent
//! no-op). So a trace-count is the genuine downstream observable. It is
//! paired with a preserved-no-op SANITY (handler-not-fired +
//! accepted==false) so the witness cannot be greened by a band-aid that
//! makes the mismatch ACCEPT the drop — the only conformant way to flip
//! it is to emit the diagnostic trace while KEEPING the silent no-op.
//!
//! This drives the REAL production path end-to-end (identical drive
//! shape to `conf_s3_3_7_type_matching::cross_type_drop_lifecycle_is_a_silent_noop`):
//!   1. A registered `DropTarget<NoteId>` whose `on_drop` flips a cell.
//!   2. `Runtime::dispatch_drag_event::<TabId>(Start{payload: TabId})` —
//!      primes the slot with `(TypeId::of::<TabId>(), Box<TabId>)`.
//!   3. `Runtime::dispatch_drag_event::<NoteId>(Drop{cursor})` — a
//!      Start<TabId>/Drop<NoteId> MISMATCH at the persisted-slot gate.
//!
//! The assertions: (a) the NoteId handler never fired + accepted==false
//! (the no-op is preserved); (b) exactly one `drag::rejected` event was
//! emitted; (c) that event carries BOTH TypeIds as distinct fields
//! (band-aid guard against a fieldless / degenerate event).
//!
//! DO NOT `#[ignore]` this test or weaken it to make the workspace
//! green — it is a TRACKED intentional RED until DD-5 Half B lands.

#![forbid(unsafe_code)]
// Drop handler / can_accept closures are boxed `Rc<dyn Fn ...>` adapters;
// a type alias per site would not improve clarity (clippy 1.96
// type_complexity).
#![allow(clippy::type_complexity)]

use std::any::TypeId;
use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{drag::DragEvent, Runtime};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct TabId(u64);

struct Target;
impl openapp_widget::Renderable for Target {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for Target {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// INTENTIONAL RED — DD-5 Half B (§3.7 defensive-code ruling): a
// TypeId-mismatch drop must stay a silent no-op AND emit a
// `drag::rejected` diagnostic trace carrying the stored + offered
// TypeIds. Today the mismatch branch drops the box silently with no
// trace → `drag::rejected` count is 0 → RED.
#[test]
fn type_mismatch_drop_emits_drag_rejected_trace_while_staying_a_silent_noop() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let raw = std::num::NonZeroU64::new(307).expect("non-zero window id");
        let mut runtime = Runtime::new(WindowId::from_raw(raw));

        // A DropTarget<NoteId> whose handler flips a cell if it EVER runs.
        let note_fired: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        // A live matching target: a fabricated ID would make registration silently inert.
        let (target, _) = runtime.arena_mut().insert_dyn(Box::new(Target));
        runtime.set_root(target);
        runtime.layout(openapp_geo::Size {
            width: 100.0,
            height: 100.0,
        });
        {
            let witness = note_fired.clone();
            let handler: Rc<dyn Fn(NoteId, openapp_geo::space::Point<openapp_geo::space::Local>)> =
                Rc::new(move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| witness.set(true));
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
                .declare_mount_for_test(target, move |mount| {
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

        let source_id = target;

        // Step 1: Start a TabId drag — persists (TypeId::of::<TabId>(),
        // Box<TabId>) on the runtime's active_drag_payload slot.
        runtime.dispatch_drag_event::<TabId>(DragEvent::Start {
            source_id,
            payload: TabId(42),
            cursor: openapp_geo::space::Point::new(5.0, 5.0),
        });

        // Step 2: Drop dispatched with the NoteId generic — a TypeId
        // mismatch at the persisted-slot gate (stored TabId, offered
        // NoteId). The persisted-slot else-branch is reached.
        let accepted = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
            cursor: openapp_geo::space::Point::new(5.0, 5.0),
        });

        // SANITY (band-aid guard): the mismatch stays a SILENT no-op —
        // the drop is not accepted and the NoteId handler never fires.
        // Any band-aid that "greens" the trace by making the mismatch
        // ACCEPT the drop trips these first.
        assert!(
            !accepted,
            "§3.7: a cross-type drop (TabId start, NoteId drop) must be \
             rejected silently — accepted=false. Emitting drag::rejected \
             must NOT change the no-op verdict. Got accepted={accepted}."
        );
        assert!(
            !note_fired.get(),
            "§3.7: the NoteId DropTarget handler must NOT fire for a TabId \
             payload — the mismatch is a no-op, not a mis-route. Got \
             note_fired={}.",
            note_fired.get()
        );

        // CANONICAL ASSERTION (DD-5 Half B): exactly one `drag::rejected`
        // trace event was emitted for the mismatch.
        let rejected = subscriber.count_events_named("drag::rejected");
        assert_eq!(
            rejected,
            1,
            "INTENTIONAL RED (DD-5 §3.7 defensive-code ruling): a TypeId- \
             mismatch drop must emit exactly one `drag::rejected` trace \
             event (quiet ≠ undebuggable). The mismatch branch drops the \
             persisted payload silently with NO trace today, so the count \
             is 0. Got {rejected}. Records: {:?}",
            subscriber.records()
        );

        // DIAGNOSTIC-USEFULNESS ASSERTION (band-aid guard against a
        // fieldless / degenerate event): the emitted record must carry
        // BOTH the stored-payload TypeId (TabId) and the dispatch-generic
        // TypeId (NoteId) as distinct fields, so a debugger can see which
        // type was expected vs offered.
        let records = subscriber.records();
        let ev = records
            .iter()
            .find(|r| r.name == "drag::rejected")
            .expect("the drag::rejected event (asserted present above) must be findable");

        let field = |key: &str| -> Option<String> {
            ev.fields.iter().find_map(|(k, v)| {
                if k == key {
                    Some(match v {
                        OwnedFieldValue::Str(s) => s.clone(),
                        OwnedFieldValue::Debug(s) => s.clone(),
                        other => format!("{other:?}"),
                    })
                } else {
                    None
                }
            })
        };

        let stored = field("stored_type_id").unwrap_or_else(|| {
            panic!(
                "drag::rejected must carry a `stored_type_id` field (the \
                 in-flight payload's TypeId). Fields: {:?}",
                ev.fields
            )
        });
        let offered = field("offered_type_id").unwrap_or_else(|| {
            panic!(
                "drag::rejected must carry an `offered_type_id` field (the \
                 dispatch-generic TypeId). Fields: {:?}",
                ev.fields
            )
        });

        // The two type ids must be DISTINCT (this WAS a mismatch) and must
        // match the Debug rendering the runtime uses for TypeIds.
        assert_ne!(
            stored, offered,
            "drag::rejected stored_type_id and offered_type_id must differ \
             (the whole point is a TYPE MISMATCH). stored={stored}, \
             offered={offered}."
        );
        assert_eq!(
            stored,
            format!("{:?}", TypeId::of::<TabId>()),
            "drag::rejected stored_type_id must equal the in-flight \
             payload's TypeId (TabId). Got {stored}."
        );
        assert_eq!(
            offered,
            format!("{:?}", TypeId::of::<NoteId>()),
            "drag::rejected offered_type_id must equal the dispatch-generic \
             TypeId (NoteId). Got {offered}."
        );
    });
}
