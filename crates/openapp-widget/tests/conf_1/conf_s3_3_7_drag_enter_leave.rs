//! CONFORMANCE — ARCHITECTURE.md §3.7
//! `DropTarget::on_drag_enter` / `on_drag_leave` via the PROGRAMMATIC
//! `Runtime::dispatch_drag_event::<T>(DragEvent::Over)` seam.
//!
//! Doc feature:
//!   `fn on_drag_enter(&self, payload: &P) { let _ = payload; }`  (§3.7)
//!   `fn on_drag_leave(&self) {}`                                 (§3.7)
//!   §3.7: "Optional: called when a compatible drag enters/leaves this
//!   widget's bounds. Use for hover-state highlighting." Runtime mechanics:
//!   "Compatible `DropTarget` widgets along the hit path receive
//!   `on_drag_enter` / `on_drag_leave`" as the cursor moves during the drag.
//!
//! # DD-3 (§3.7) REBUILD — real scaffold, programmatic seam
//!
//! The pre-DD-3 baseline of this file dispatched `DragEvent::Start` / `Over`
//! into a `Runtime::new` with NO `set_root`, NO arena widgets, and NO
//! registered `DropTarget` — so `hit_test_leaf` returned `None` for every
//! cursor and a CONFORMANT runtime firing enter/leave only for compatible
//! targets along the hit path would STILL emit zero `drag::enter` /
//! `drag::leave`. That baseline was structurally un-greenable (a false gate).
//!
//! This rebuild installs a real scaffold — a `SplitStack` root whose RIGHT
//! half is a `DropZone` registered as `DropTarget<NoteId>` — then drives the
//! PROGRAMMATIC `dispatch_drag_event::<NoteId>` seam (Start, then Over across
//! the zone boundary). The observable is the `drag::enter` / `drag::leave`
//! TRACE events the conformant runtime emits from its shared drag-hover arm
//! (the SAME observability seam `drag::over` / `drag::drop` use). This drives
//! the OTHER of DD-3's two consultation points: the programmatic seam
//! (`runtime.rs` `dispatch_drag_event::<T>::Over`), complementing the
//! live-mouse path pinned by `arch_s3_3_7_drag_hover_allowance.rs`.
//!
//! # Band-aid immunity
//!
//! The enter assertion requires the cursor to first sit OUTSIDE the zone
//! (left half — 0 enters) then cross INTO it (1 enter): a fire-enter-
//! unconditionally band-aid over-counts the pre-crossing frames. The leave
//! assertion requires a subsequent crossing back OUT to emit exactly the
//! paired leave. Compatible-only: the enter fires only for a `NoteId`-typed,
//! `can_accept`-true target on the hit path.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_trace::TestSubscriber;
use openapp_widget::drag::DragEvent;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DropZone — a `DropTarget<NoteId>` occupying the RIGHT half. ────────────

struct DropZone {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl DropZone {
    fn new() -> Self {
        Self {
            inline: RefCell::new(Vec::new()),
            child_ids: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for DropZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DropZone {
    // Heat 3 / U5-1 c — the zero door its b1-era default `layout` answered.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DropZone"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }

    /// Register BOTH the typed AND the erased sidecar (production widgets do
    /// this at the same call site). DD-3 (§3.7): the erased sidecar carries
    /// the enter/leave adapters the runtime's drag-hover arm fires. The
    /// no-op adapters here are adequate — this witness observes the
    /// `drag::enter` / `drag::leave` TRACE events (not a per-target cell), so
    /// the runtime firing the adapter (and emitting the trace) IS the
    /// conformance signal.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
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

        let on_drag_enter: Rc<dyn Fn(&dyn std::any::Any)> = Rc::new(|_any: &dyn std::any::Any| {});
        let on_drag_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = Rc::new(
                |_payload: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {},
            );
            let accept = can_accept;
            let enter = on_drag_enter;
            let leave = on_drag_leave;
            openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

// ─── Inert left-half filler (no DropTarget) so a cursor there enters nothing.

struct LeftFiller;

impl Renderable for LeftFiller {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LeftFiller {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LeftFiller"
    }
}

// ─── SplitStack — child[0] LEFT half (filler), child[1] RIGHT half (zone). ──

struct SplitStack {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl SplitStack {
    fn new(left: Box<dyn Widget>, right: Box<dyn Widget>) -> Self {
        Self {
            inline: RefCell::new(vec![left, right]),
            child_ids: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for SplitStack {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SplitStack {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SplitStack"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        ids.reserve(drained.len());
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

    /// Place child[0] in the LEFT half, child[1] in the RIGHT half (full
    /// height), re-stamped post-solve by the connected structural-placement
    /// pass (mirrors the arch witness scaffold).
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let ids = self.child_ids.borrow();
        let half_w = own_solved_size.width / 2.0;
        let children = ids
            .iter()
            .enumerate()
            .map(|(i, &child_id)| {
                StructuralChildPlacement::new(
                    child_id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            if i == 0 { 0.0 } else { half_w },
                            0.0,
                        ),
                        size: Size {
                            width: half_w,
                            height: own_solved_size.height,
                        },
                    },
                )
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

// ─── MockPainter — satisfies `tick`'s painter argument (no real surface). ──

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};
// A point in the LEFT half (x < 100) — OUTSIDE the drop zone.
const LEFT: Point = openapp_geo::space::Point::new(40.0, 100.0);
// A point in the RIGHT half — INSIDE the drop zone.
const RIGHT: Point = openapp_geo::space::Point::new(150.0, 100.0);

/// Build a scaffolded runtime (SplitStack root; DropZone in the RIGHT half,
/// registered as `DropTarget<NoteId>`), prime an active drag via the
/// programmatic `DragEvent::Start`, then drive a sequence of programmatic
/// `DragEvent::Over` cursors. Returns `(enter_count, leave_count,
/// records_debug)` computed BEFORE the installed subscriber guard drops.
fn drive_programmatic_over(window_seed: u64, cursors: &[Point]) -> (usize, usize, String) {
    let guard = TestSubscriber::install();
    let subscriber = guard.subscriber();

    let raw = NonZeroU64::new(window_seed).expect("non-zero window id");
    let mut runtime = Runtime::new(WindowId::from_raw(raw));

    let zone = DropZone::new();
    let left = LeftFiller;
    let root = SplitStack::new(Box::new(left), Box::new(zone));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    let mut painter = MockPainter::default();
    runtime.tick(&[], VIEWPORT, &mut painter);

    let source_id = root_id;
    // Prime the active drag so the Over arm has a payload to gate the
    // compatibility consult against.
    runtime.dispatch_drag_event::<NoteId>(DragEvent::Start {
        source_id,
        payload: NoteId(9),
        cursor: LEFT,
    });
    for &cursor in cursors {
        runtime.dispatch_drag_event::<NoteId>(DragEvent::Over { cursor });
    }

    let enters = subscriber.count_events_named("drag::enter");
    let leaves = subscriber.count_events_named("drag::leave");
    let records = format!("{:?}", subscriber.records());
    (enters, leaves, records)
}

// §3.7: a compatible drag ENTERING a DropTarget's bounds fires `on_drag_enter`
// (observable via the runtime's `drag::enter` trace) on the programmatic seam.
// The cursor starts OUTSIDE the zone (left half) and crosses IN — exactly one
// enter fires.
#[test]
fn drag_entering_target_bounds_fires_on_drag_enter() {
    on_main(|| {
        // LEFT (outside, no enter) → RIGHT (inside the zone → enter).
        let (enters, _leaves, records) = drive_programmatic_over(401, &[LEFT, RIGHT]);
        assert_eq!(
            enters, 1,
            "§3.7: moving a compatible drag from OUTSIDE into a DropTarget's \
             bounds via the programmatic dispatch_drag_event::<T>(Over) seam \
             must fire on_drag_enter exactly once (observable as a `drag::enter` \
             trace). Got {enters}. Records: {records}"
        );
    });
}

// §3.7: a compatible drag LEAVING a DropTarget's bounds fires `on_drag_leave`
// (observable via the runtime's `drag::leave` trace). Enter the zone then cross
// back OUT — exactly one leave fires, paired with the one enter.
#[test]
fn drag_leaving_target_bounds_fires_on_drag_leave() {
    on_main(|| {
        // LEFT (outside) → RIGHT (enter) → LEFT (leave).
        let (enters, leaves, records) = drive_programmatic_over(403, &[LEFT, RIGHT, LEFT]);
        assert_eq!(
            enters, 1,
            "precondition: the drag must ENTER the zone before it can leave — \
             exactly one on_drag_enter (drag::enter trace). Got {enters}. \
             Records: {records}"
        );
        assert_eq!(
            leaves, 1,
            "§3.7: moving a compatible drag OUT of a DropTarget's bounds via the \
             programmatic seam must fire on_drag_leave exactly once (observable \
             as a `drag::leave` trace), paired with the single enter. Got \
             {leaves}. Records: {records}"
        );
    });
}
