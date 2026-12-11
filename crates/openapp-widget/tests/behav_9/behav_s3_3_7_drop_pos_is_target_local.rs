//! **§3.7 (Drag-and-drop) — the drop position is TARGET-LOCAL (BEHAVIORAL RED).**
//!
//! Doc feature (ARCHITECTURE.md §3.7): `DropTarget::on_drop` /
//!   `can_accept` receive `pos: Point` — the drop position expressed in
//!   the TARGET widget's LOCAL coordinate space (origin at the target's
//!   own top-left), NOT the raw window cursor. §3.7's flagship use cases
//!   ("drag list items to reorder", "into-vs-between tree nodes", "drop
//!   zones above/below a row") are unexpressible without knowing WHERE
//!   within the target the drop landed — and "where within" is a
//!   target-LOCAL measurement (a target at window origin (100,60)
//!   receiving a drop at window cursor (130,90) must see local (30,30),
//!   not (130,90)).
//!
//! Code gap (`crates/openapp-widget/src/runtime.rs`, both Drop arms):
//!   The typed `dispatch_drag_event::<T>` Drop arm and the erased
//!   `UiEvent::MouseUp { Left }` Drop arm compute NO per-node local
//!   position. The `drag::drop` trace they emit carries only
//!   `cursor_x`/`cursor_y` (the raw window cursor), `target`, and
//!   `accepted` — grep-confirmed: no `local_x`/`local_y` field exists.
//!   The arena carriers (`register_drop_target`, `invoke_drop_target`,
//!   `can_accept_drop_target`, and the `_erased` trio) + their stored
//!   closures (`Rc<dyn Fn(T)>`, `Rc<dyn Fn(Box<dyn Any>)>`,
//!   `Rc<dyn Fn(&dyn Any) -> bool>`) carry no `Point`, so no local
//!   position could be threaded even if computed.
//!
//! Greens when: both Drop arms compute the accepted target's LOCAL
//!   position (window cursor − target bounds origin − accumulated
//!   enclosing-scroll offset — the EXACT pattern the runtime already runs
//!   for `cursor_icon` at `runtime.rs`'s MouseMove arm) and emit it as
//!   `local_x`/`local_y` on the `drag::drop` trace; the arena carriers +
//!   closures thread the `pos` so the plumbed value is REAL.
//!
//! ───────────────────────────────────────────────────────────────────
//! RED-for-the-right-reason — trace-consequence idiom (PR#14, the same
//! observability seam `conf_s3_3_7_drag_enter_leave.rs` uses):
//!
//!   The gate is the RUNTIME's observable consequence, not a widget spy.
//!   A pure spy form — a `Cell<Point>` set from inside a
//!   `DropTarget::on_drop(payload, pos, ctx)` override — could not be
//!   authored as a CLEAN RED before DD-2 landed: pre-DD-2 the
//!   pos-carrying trait signature + arena closure type did not exist, so
//!   the override / closure registration was a binary-breaking `E`-error
//!   under the OLD API (a forbidden RED form). So we assert the
//!   OBSERVABLE CONSEQUENCE the conformant runtime must produce: the
//!   `drag::drop` trace carries the accepted target's LOCAL position as
//!   `local_x`/`local_y`. This test compiles against the (now-landed)
//!   pos-carrying arena API but its RED/GREEN turns ONLY on whether the
//!   runtime Drop arm computes + emits the local pos — so the AP#18
//!   revert-replay stashes the runtime arm (not the arena API) to prove
//!   the gate is real.
//!
//!   BAND-AID-IMMUNE: the target is deliberately placed at a NON-ZERO
//!   window origin (100, 60) and the drop cursor is (130, 90), so the
//!   local position is (30, 30) — DISTINCT from both the window cursor
//!   (130, 90) and from a hardcoded (0, 0) plumb. A stub that emits
//!   `local_x = 0` (hardcoded-zero), or that passes the window cursor
//!   through unchanged (`local_x = 130`), both FAIL the `== 30` assert;
//!   ONLY genuinely computing `cursor − target-origin` greens it.
//!
//!   Exact compile-fail form (documented, not compiled): a direct spy
//!   test would `impl DropTarget<NoteId>` overriding
//!   `fn on_drop(&self, payload: NoteId, pos: Point, ctx: &mut EventCtx)`
//!   to store `pos` into a `Cell<Point>`. Writing that override today
//!   fails with
//!     error[E0050]: method `on_drop` has 2 parameters but the declaration
//!                   in trait `DropTarget::on_drop` has 3
//!   (and registering a `Rc<dyn Fn(NoteId, Point)>` closure fails the
//!   `register_drop_target` arg type) — binary-breaking, so we use the
//!   trace-emission consequence instead.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::drag::DragEvent;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// The target's known non-zero window origin + extent, and the drop cursor.
// local = cursor − origin = (130 − 100, 90 − 60) = (30, 30).
const TARGET_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(100.0, 60.0);
const TARGET_SIZE: Size = Size {
    width: 120.0,
    height: 120.0,
};
const DROP_CURSOR: Point = openapp_geo::space::Point::new(130.0, 90.0);
const EXPECTED_LOCAL: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(30.0, 30.0);

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// A drop zone accepting `NoteId`. In a conformant runtime its `on_drop`
/// receives the target-LOCAL position; here we witness the consequence on
/// the trace (the pos-carrying `on_drop` override is not compile-clean yet).
struct ZonePane;
impl Renderable for ZonePane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ZonePane {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ZonePane"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // The registered mirror closures use the pos-carrying arena shape
        // (DD-2 threaded a target-LOCAL `Point` through the carriers). This
        // widget's `on_drop` body ignores `pos` — the RED/GREEN gate is NOT
        // the closure body but the RUNTIME's `drag::drop` trace: whether the
        // runtime COMPUTES the accepted target's local pos and EMITS it as
        // `local_x`/`local_y`. The behavioral gate's GREEN therefore depends
        // specifically on the runtime Drop-arm computation, which is what the
        // AP#18 revert-replay of the runtime arm turns RED.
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
                move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {},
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

/// Root container that places its single child (the drop zone) at a KNOWN
/// non-zero window origin, so the drop's target-local position differs from
/// the raw window cursor.
struct OffsetHost {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}
impl OffsetHost {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            inline: RefCell::new(vec![child]),
            child_ids: RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for OffsetHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OffsetHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OffsetHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Place the single child at the KNOWN non-zero origin so its
        // committed absolute bounds have origin == TARGET_ORIGIN.
        let ids = self.child_ids.borrow();
        let children = ids
            .iter()
            .map(|&child_id| {
                StructuralChildPlacement::new(
                    child_id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: TARGET_ORIGIN,
                        size: TARGET_SIZE,
                    },
                )
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

/// Build the runtime + tree, then drive Start (at the target) → Drop at
/// `DROP_CURSOR` through the typed orchestrator seam. Returns the
/// `(local_x, local_y)` fields read off the emitted `drag::drop` trace
/// (`None` if a given field is absent — the current-code state).
fn drive_drop_and_read_local(window_raw: u64) -> (Option<u64>, Option<u64>, bool, String) {
    let guard = TestSubscriber::install();
    let subscriber = guard.subscriber();

    let scope = SignalScope::new();
    let accepted = scope.run(|| {
        let host = OffsetHost::new(Box::new(ZonePane));
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
        let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(host));
        rt.set_root(root_id);
        let mut painter = MockPainter::default();
        rt.tick(&[], VIEWPORT, &mut painter);

        let source_id = rt.root().expect("the mounted root is the live drag source");
        // Start the drag INSIDE the target so a payload is primed; the
        // cursor here is immaterial to the Drop-local computation.
        rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
            source_id,
            payload: NoteId(123),
            cursor: DROP_CURSOR,
        });
        rt.dispatch_drag_event::<NoteId>(DragEvent::Drop {
            cursor: DROP_CURSOR,
        })
    });

    let drops = subscriber.find("drag::drop", &[]);
    let read = |rec: &openapp_trace::TraceRecord, key: &str| -> Option<u64> {
        rec.fields
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                OwnedFieldValue::U64(n) => Some(*n),
                _ => None,
            })
    };
    let last = drops.last();
    let lx = last.and_then(|r| read(r, "local_x"));
    let ly = last.and_then(|r| read(r, "local_y"));
    let records = format!("{:?}", subscriber.records());
    (lx, ly, accepted, records)
}

use openapp_paint::test_support::mock::MockPainter;
/// INTENTIONAL RED — §3.7: the `drag::drop` trace must carry the accepted
/// target's LOCAL x-position (`local_x = cursor.x − target-origin.x = 30`).
/// Today the emit has no `local_x` field → `None` → RED. Band-aid-immune:
/// a hardcoded-zero plumb greens `local_x = 0` which the `== 30` assert
/// rejects; only computing `cursor − origin` greens it.
#[test]
fn drop_trace_carries_target_local_x() {
    on_main(|| {
        let (lx, _ly, accepted, records) = drive_drop_and_read_local(9101);
        assert!(
            accepted,
            "precondition: the drop must land on the accepting zone (else the \
             local-pos field is untested); accepted=false. Records: {records}"
        );
        assert_eq!(
            lx,
            Some(EXPECTED_LOCAL.x as u64),
            "INTENTIONAL RED (§3.7): the `drag::drop` trace must carry the \
             accepted target's LOCAL x-position ({} = cursor.x {} − target-origin.x \
             {}), but the runtime Drop arm emits no `local_x` field (only \
             cursor_x/cursor_y/target/accepted). Greens when both Drop arms \
             compute the target-local pos (cursor − origin − scroll) and emit \
             it as `local_x`. Got local_x={lx:?}. Records: {records}",
            EXPECTED_LOCAL.x,
            DROP_CURSOR.x,
            TARGET_ORIGIN.x
        );
    });
}

/// INTENTIONAL RED — §3.7: the `drag::drop` trace must carry the accepted
/// target's LOCAL y-position (`local_y = cursor.y − target-origin.y = 30`).
#[test]
fn drop_trace_carries_target_local_y() {
    on_main(|| {
        let (_lx, ly, accepted, records) = drive_drop_and_read_local(9103);
        assert!(
            accepted,
            "precondition: the drop must land on the accepting zone (else the \
             local-pos field is untested); accepted=false. Records: {records}"
        );
        assert_eq!(
            ly,
            Some(EXPECTED_LOCAL.y as u64),
            "INTENTIONAL RED (§3.7): the `drag::drop` trace must carry the \
             accepted target's LOCAL y-position ({} = cursor.y {} − target-origin.y \
             {}), but the runtime Drop arm emits no `local_y` field. Greens when \
             both Drop arms compute the target-local pos and emit it as \
             `local_y`. Got local_y={ly:?}. Records: {records}",
            EXPECTED_LOCAL.y,
            DROP_CURSOR.y,
            TARGET_ORIGIN.y
        );
    });
}
