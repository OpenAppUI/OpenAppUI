//! **§3.7 (Drag-and-drop) — `UiEvent::InternalDragOver` is BROADCAST into the
//! dispatch stream during a live drag (BEHAVIORAL RED → GREEN, DD-6).**
//!
//! Doc feature (ARCHITECTURE.md §3.7, L1060): the runtime "broadcasts
//! `UiEvent::InternalDragOver` events as the cursor moves" during an internal
//! (widget→widget) drag, and (§5.1, L2003) the `UiEvent` vocabulary carries
//! `InternalDragOver { pos: Point, payload_type_id: TypeId }` for exactly this
//! purpose. "Broadcasts … events" is not a trace side-channel — it is the
//! runtime constructing a real `UiEvent::InternalDragOver` and routing it
//! through the three-phase `dispatch::dispatch` walk so every widget on the
//! drag-over hit path receives it in its `Widget::handle` body (this is
//! the transport DD-3's `on_drag_enter` / `on_drag_leave` are layered on).
//!
//! Code gap (`crates/openapp-widget/src/runtime.rs`, the live-mouse MouseMove
//! drag-over arm): today the Phase-2 in-flight over emit fires only a
//! `openapp_trace::event!("drag::over", …)` trace + updates the hover
//! highlight — it NEVER constructs or dispatches `UiEvent::InternalDragOver`.
//! Grep confirms the only `InternalDragOver` mentions in the crate are the
//! two no-op `{ .. } =>` classify / trace-name arms (dispatch.rs, runtime.rs),
//! never a `{ pos, payload_type_id }` CONSTRUCTOR. So a widget on the hit path
//! can observe the drag-over cursor motion ONLY via a trace — no widget's
//! `handle()` ever sees an `InternalDragOver`.
//!
//! Greens when: the runtime's MouseMove drag-over arm synthesizes
//! `UiEvent::InternalDragOver { pos, payload_type_id }` (the payload TypeId is
//! already on hand in `active_drag_payload.0` at the emit site) and dispatches
//! it via `crate::dispatch::dispatch` over the fresh cursor hit path, so the
//! spy widget's `Widget::handle` runs and matches the variant.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! Band-aid immunity + why this is a CLEAN behavioral RED:
//!
//! * The witness reads an interior-mutable `Rc<Cell<bool>>` the SPY widget
//!   itself flips from INSIDE its own `Widget::handle` when (and only
//!   when) it matches `UiEvent::InternalDragOver { .. }`. It cannot be
//!   satisfied by a trace event, a return value, a hover-highlight flip, or a
//!   constructor-presence source scan — only by the runtime genuinely
//!   constructing the event AND routing it through `dispatch::dispatch` so the
//!   widget's `handle()` runs and sees the variant.
//!
//! * The spy sits in the RIGHT half of the split; the drag STARTS in the LEFT
//!   half. While a left-button press-drag is in flight the runtime's POINTER
//!   CAPTURE (bug #12) routes the raw in-flight `MouseMove` to the PRESS
//!   target's subtree (the LEFT-half source), NOT to a fresh cursor hit-test —
//!   so the spy in the RIGHT half receives NO raw `MouseMove` through the main
//!   three-phase walk. The ONLY way its `handle()` can observe the over-move
//!   is the runtime's SYNTHETIC `InternalDragOver` dispatched at the fresh
//!   cursor hit path. This isolates the gate to DD-6's emission precisely.
//!
//! * `payload_type_id` band-aid trap: the spy also records the received
//!   event's `payload_type_id` and asserts it equals `TypeId::of::<NoteId>()`
//!   — a stub that dispatches `InternalDragOver` with a bogus/default TypeId
//!   fails the identity assert; only reading the real in-flight payload type
//!   greens it.
//!
//! AP#18 revert-replay: stash the runtime emission → the spy Cell stays
//! `false` → RED (the exact current-code state this file pins today).
//!
//! DO NOT delete or `#[ignore]` this — it is a TRACKED §3.7/DD-6 witness that
//! flips GREEN when the runtime broadcasts `UiEvent::InternalDragOver` into the
//! dispatch stream.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any, Point) -> bool>` /
// `Rc<dyn Fn(NoteId, Point)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity).
#![allow(clippy::type_complexity)]

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    EventCtx, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

// ─── Singleton worker thread routing (canonical workspace pattern). ────────
//
// `openapp-signals` enforces a single-threaded contract via a process-global
// `OnceLock<ThreadId>`; `cargo test` runs tests in parallel by default, so
// every test touching `Signal` / `Runtime` routes through a singleton worker
// thread.

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously and the
/// spy can assert the received `payload_type_id` equals THIS type's id.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DragSourcePane — a `DragSource<NoteId>` (registered erased snapshot). ──
struct DragSourcePane {
    payload: NoteId,
    snapshot_ran: Rc<Cell<bool>>,
}

impl Renderable for DragSourcePane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DragSourcePane {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DragSourcePane"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let payload = self.payload;
        let snapshot_ran = self.snapshot_ran.clone();
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_press: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    snapshot_ran.set(true);
                    payload
                },
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
        );
    }
}

// ─── SpyZone — a `DropTarget<NoteId>` that flips a witness cell from INSIDE
//     its `Widget::handle` when it receives `UiEvent::InternalDragOver`. ─
//
// It registers as a compatible drop target (typed + erased sidecars) so the
// runtime treats it as a genuine internal-drag participant, but the GATE is
// NOT the drop machinery — it is whether the spy's own event `handle()` ever
// sees a dispatched `InternalDragOver`. The spy records both that it received
// the event AND the `payload_type_id` the event carried, so a stub emitting a
// bogus TypeId is rejected.
struct SpyZone {
    /// Flips `true` the first time this widget's `Widget::handle` matches
    /// `UiEvent::InternalDragOver { .. }`. Read by the test via the cloned `Rc`.
    over_received: Rc<Cell<bool>>,
    /// Records the `payload_type_id` carried by the received `InternalDragOver`
    /// (or `None` if never received). Band-aid trap: must equal
    /// `TypeId::of::<NoteId>()`.
    over_payload_type: Rc<Cell<Option<TypeId>>>,
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl SpyZone {
    fn leaf(over_received: Rc<Cell<bool>>, over_payload_type: Rc<Cell<Option<TypeId>>>) -> Self {
        Self {
            over_received,
            over_payload_type,
            inline: RefCell::new(Vec::new()),
            child_ids: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for SpyZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SpyZone {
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

    /// THE GATE: flips the witness cells iff a dispatched
    /// `UiEvent::InternalDragOver` reaches this widget's `handle()`. Returns
    /// `Ignored` so the event continues its normal three-phase walk (this spy
    /// only observes; it does not consume).
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::InternalDragOver {
            payload_type_id, ..
        } = event
        {
            self.over_received.set(true);
            self.over_payload_type.set(Some(*payload_type_id));
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "SpyZone"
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
    /// Register as a compatible `DropTarget<NoteId>` (typed + erased) so the
    /// runtime treats this zone as a genuine internal-drag participant. The
    /// enter/leave adapters are inert no-ops here — this file pins ONLY the
    /// `InternalDragOver` dispatch reaching `handle()`, not the DD-3 hover
    /// state machine (that is a sibling witness).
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
                move |_payload: NoteId,
                      _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {},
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

// ─── SplitStack — a root container that lays children side by side. ─────────
//
// child[0] occupies the LEFT half (drag source), child[1] the RIGHT half (spy
// drop zone). MouseDown over the left resolves to the SOURCE; a cursor in the
// right resolves to the SPY. Distinct regions so hit-test disambiguates.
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
    /// height).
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

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};
// PRESS lands in the LEFT half (x < 100) — the drag SOURCE region.
const PRESS: Point = openapp_geo::space::Point::new(40.0, 100.0);
// A point still in the LEFT half but past the 4-px threshold — promotes the
// drag to active WITHOUT yet entering the spy zone.
const PROMOTE: Point = openapp_geo::space::Point::new(60.0, 100.0);
// A point in the RIGHT half — the SPY ZONE region.
const OVER_SPY: Point = openapp_geo::space::Point::new(150.0, 100.0);

fn none() -> Modifiers {
    Modifiers::NONE
}

/// **§3.7 / DD-6 — a live drag-over MUST dispatch `UiEvent::InternalDragOver`
/// into the spy widget's `handle()`.**
///
/// Drives a real live-mouse drag: MouseDown over the source (LEFT half) →
/// MouseMove past the 4-px threshold (promotes to active, still LEFT) →
/// MouseMove over the spy zone (RIGHT half). A conformant runtime synthesizes
/// `UiEvent::InternalDragOver { pos, payload_type_id }` on the over-move and
/// routes it through `dispatch::dispatch` at the fresh cursor hit path — so the
/// spy's `Widget::handle` runs and flips `over_received`.
///
/// Today this FAILS: the MouseMove drag-over arm emits only a `drag::over`
/// trace + updates the hover highlight; it never constructs/dispatches
/// `InternalDragOver`, so no widget's `handle()` ever sees it → `over_received`
/// stays `false` → RED.
#[test]
fn internal_drag_over_reaches_widget_handle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let snapshot_ran: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let over_received: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let over_payload_type: Rc<Cell<Option<TypeId>>> = Rc::new(Cell::new(None));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(661).unwrap()));

            let source = DragSourcePane {
                payload: NoteId(42),
                snapshot_ran: snapshot_ran.clone(),
            };
            let spy = SpyZone::leaf(over_received.clone(), over_payload_type.clone());
            let root = SplitStack::new(Box::new(source), Box::new(spy));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Begin + promote the drag in the LEFT half.
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: PRESS,
                    button: MouseButton::Left,
                    modifiers: none(),
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PROMOTE,
                    modifiers: none(),
                }
                .build(),
            );

            // Precondition: the drag is active (source snapshot ran) but the
            // spy has NOT yet received an over (cursor still in the LEFT half).
            assert!(
                snapshot_ran.get(),
                "precondition: the drag must be active before the over-move — \
                 the source's payload snapshot must have run at threshold-cross."
            );
            assert!(
                !over_received.get(),
                "precondition: the spy must NOT have received an InternalDragOver \
                 before the cursor moves over it — a band-aid that dispatches \
                 unconditionally is rejected here."
            );

            // Move the cursor OVER the spy zone (RIGHT half). While the drag is
            // in flight, pointer-capture routes the RAW MouseMove to the LEFT
            // source subtree — so the ONLY way the spy's handle() can observe
            // this over-move is the runtime's SYNTHETIC InternalDragOver.
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: OVER_SPY,
                    modifiers: none(),
                }
                .build(),
            );

            assert!(
                over_received.get(),
                "ARCH §3.7 L1060 / §5.1 L2003: the runtime must BROADCAST \
                 `UiEvent::InternalDragOver` into the dispatch stream as the \
                 cursor moves during an internal drag, but the spy widget's \
                 `Widget::handle` never received one. The MouseMove \
                 drag-over arm (runtime.rs) emits only a `drag::over` trace + \
                 updates the hover highlight — it never constructs/dispatches \
                 `UiEvent::InternalDragOver`, so no widget's handle() ever sees \
                 it. The fix (DD-6) must synthesize \
                 `UiEvent::InternalDragOver {{ pos, payload_type_id }}` at the \
                 over-emit site (the payload TypeId is on hand in \
                 `active_drag_payload.0`) and route it through \
                 `crate::dispatch::dispatch` over the fresh cursor hit path."
            );

            // Band-aid trap: the received event must carry the REAL in-flight
            // payload type, not a bogus/default TypeId.
            assert_eq!(
                over_payload_type.get(),
                Some(TypeId::of::<NoteId>()),
                "ARCH §5.1: the dispatched `InternalDragOver` must carry the \
                 in-flight payload's TypeId (`TypeId::of::<NoteId>()`), read \
                 from `active_drag_payload.0` at the emit site. A stub that \
                 dispatches with a wrong/default TypeId is rejected. Got {:?}.",
                over_payload_type.get()
            );
        });
    });
}
