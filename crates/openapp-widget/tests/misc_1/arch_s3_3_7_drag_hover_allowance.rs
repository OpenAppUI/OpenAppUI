//! INTENTIONAL RED — ARCHITECTURE §3.7 drag-hover/allowance methods
//! ("deferred no longer").
//!
//! ARCHITECTURE.md §3.7 (lines ~904-949) specifies THREE methods on the
//! internal drag-drop trait pair that the runtime is supposed to honor but
//! that are **absent from `crates/openapp-widget/src/drag.rs`** and NOT
//! wired into the runtime's live-drag mouse state machine:
//!
//!   * `::drag_allowed(&self) -> bool` (default `true`) — ARCH
//!     §3.7 L922-923: "Whether dragging is allowed right now (e.g.,
//!     disabled during edit)." The runtime mechanics paragraph (L944) says
//!     "When a `` widget initiates a drag (typically on
//!     `MouseDown` + threshold), the runtime captures the source's
//!     payload …" — i.e. drag origination is the runtime's job, so a
//!     source that returns `drag_allowed() == false` MUST NOT originate a
//!     drag (no `drag::start`, no payload snapshot, no drop).
//!
//!   * `::on_drag_enter(&self, payload: &P)` (default no-op) —
//!     ARCH §3.7 L937-939: "called when a compatible drag enters/leaves
//!     this widget's bounds. Use for hover-state highlighting." Runtime
//!     mechanics L944: "Compatible `` widgets along the hit path
//!     receive `on_drag_enter` / `on_drag_leave`".
//!
//!   * `::on_drag_leave(&self)` (default empty) — ARCH §3.7 L940,
//!     same paragraph: fired when the compatible drag LEAVES the target's
//!     bounds.
//!
//! The sibling guard `spec_red_arch-s3-interaction-primitives.rs` only
//! asserts the *source-level ABSENCE* of these three method names in
//! `src/drag.rs`. THIS file pins the *behavioral contract* each method must
//! satisfy once added + wired, exercised through the production
//! `Runtime::dispatch_event` live-drag mouse state machine (the same path a
//! real pointer takes: MouseDown → MouseMove past the 4-px Manhattan
//! threshold → MouseMove drag-over → MouseUp). The scaffolding (//! pane, DropZone, SplitStack, MockPainter, drive-via-dispatch_event)
//! mirrors `seam_p4_8_red_drop_target_can_accept_gate_erased_path.rs`.
//!
//! # Why RED today (each test fails for the RIGHT reason — a contract/
//! assertion failure, NOT a compile error)
//!
//! These tests reference ONLY existing public API (`Runtime::dispatch_event`,
//! `Runtime::tick`, `Runtime::set_root`, `WidgetArena::insert_dyn`,
//! `WidgetArena::register_drag_source` / `register_drop_target` /
//! `register_drop_target_erased`, the `<T>` / `<T>`
//! traits AS THEY EXIST TODAY). They do NOT name the not-yet-existent
//! `drag_allowed` / `on_drag_enter` / `on_drag_leave` methods (which would
//! be a compile error), so they COMPILE at HEAD. They observe the GENUINE
//! runtime behavior via interior-mutable witness cells:
//!
//!   1. `drag_allowed == false` suppression — a source declared
//!      drag-DISALLOWED still originates a drag today (the MouseDown arm at
//!      `runtime.rs:4136-4143` records a pending drag on `has_drag_source`
//!      ALONE, never consulting any allowance predicate), so `drag::start`
//!      fires and the payload reaches a drop target → the "no start"
//!      assertion FAILS. GREEN requires the runtime to consult
//!      `::drag_allowed` (via a non-generic widget hook, cf. the
//!      `__as_file_drop_target` precedent) at MouseDown and refuse to arm a
//!      pending drag when it returns `false`.
//!
//!   2/3. `on_drag_enter` / `on_drag_leave` — the MouseMove drag-over arm
//!      (`runtime.rs:4204-4222`) emits the `drag::over` trace + records the
//!      cursor on the carrier, but NEVER tracks the hovered drop target and
//!      NEVER invokes any per-target enter/leave hook. So the enter/leave
//!      witness cells stay `false` across a real boundary-crossing drag →
//!      the assertions FAIL. GREEN requires the runtime to (a) add the two
//!      trait methods, and (b) track the hovered `` across
//!      drag-over MouseMoves, firing `on_drag_enter` when a compatible
//!      target is entered and `on_drag_leave` when it is left.
//!
//! # Band-aid immunity
//!
//! Each assertion reads a real observable, not a proxy:
//!   * the allowance tests read whether a `drag::start` trace fired AND
//!     whether a registered `on_drop` adapter ran — a band-aid that flips a
//!     trace bool without actually refusing to arm the drag still delivers
//!     the payload, failing the `dropped == false` half; a blanket "never
//!     start any drag" band-aid fails the ALLOWED control test (which
//!     requires the default-`true` source to still drag + drop);
//!   * the enter/leave tests read interior-mutable cells the TARGET itself
//!     flips, and require BOTH enter-on-entry and leave-on-exit across a
//!     genuine boundary crossing — a band-aid that fires enter
//!     unconditionally fails the "not entered before crossing" precondition
//!     and the leave-on-exit half.
//!
//! DO NOT delete or `#[ignore]` these — they are TRACKED intentional REDs
//! that flip GREEN when ARCH §3.7's `drag_allowed` / `on_drag_enter` /
//! `on_drag_leave` are implemented AND wired into the runtime's live-drag
//! mouse state machine.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any) -> bool>` /
// `Box<dyn Fn(Box<dyn Any>)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity).
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};
use std::cell::RefCell;

// ─── Singleton worker thread routing (canonical workspace pattern). ────────
//
// `openapp-signals` enforces a single-threaded contract via a process-global
// `OnceLock<ThreadId>`; `cargo test` runs tests in parallel by default, so
// every test touching `Signal` / `Runtime` routes through a singleton worker
// thread.

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DragSourcePane — a `DragSource<NoteId>` with an ALLOWANCE flag. ────────
//
// `allow_drag` models the future `DragSource::drag_allowed()` verdict. The
// pane ALWAYS registers a drag-source snapshot (so `has_drag_source` is true
// at its position — exactly what a real widget that impls `DragSource<T>`
// does). The runtime is supposed to ALSO consult `drag_allowed()` at
// MouseDown and refuse to arm the pending drag when it is `false`. Until that
// wiring lands, the `allow_drag` flag has no effect — that gap is what these
// tests pin. `started_witness` flips iff the drag actually originated (read
// via the snapshot closure, which the runtime only invokes at threshold-cross
// promotion).
struct DragSourcePane {
    payload: NoteId,
    /// Future `::drag_allowed()` verdict. `false` ⇒ the runtime
    /// MUST NOT originate a drag from this source.
    allow_drag: bool,
    /// Flips `true` iff the drag-source snapshot closure runs — i.e. iff the
    /// runtime promoted a pending drag to active (the ONLY caller of
    /// `take_drag_payload`). A faithful witness that the drag genuinely
    /// originated, independent of the trace stream.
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
        if self.allow_drag {
            "AllowedDragSourcePane"
        } else {
            "DisallowedDragSourcePane"
        }
    }

    /// Canonical `register_drag_sources` body: register the typed snapshot
    /// so the runtime's MouseDown→MouseMove threshold-cross can promote a
    /// live drag carrying `NoteId`. The snapshot also flips `snapshot_ran`,
    /// so the test can witness whether the drag genuinely originated.
    ///
    /// NOTE: a fully-wired runtime would gate origination on
    /// `DragSource::drag_allowed()` BEFORE ever reaching this snapshot, so a
    /// disallowed source's snapshot would never run.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let payload = self.payload;
        let snapshot_ran = self.snapshot_ran.clone();
        let allowed = self.allow_drag;
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_press: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    snapshot_ran.set(true);
                    payload
                },
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default)
            .allowed(move || allowed),
        );
    }
}

// ─── DropZone — a `DropTarget<NoteId>` that records enter/leave/drop. ───────
//
// `entered` / `left` model the future `on_drag_enter` / `on_drag_leave`
// notifications. Today the runtime never invokes any such hook, so they stay
// `false` regardless of cursor motion across this zone's bounds — that gap is
// what the hover tests pin. `dropped` flips iff the registered `on_drop`
// adapter runs.
struct DropZone {
    /// `on_drag_enter` witness — flips `true` when (and only when) the runtime
    /// notifies this target that a compatible drag entered its bounds. DD-3
    /// (§3.7): now READ by the `DropTarget::on_drag_enter` body + the erased
    /// enter adapter minted in `register_drop_targets`, and by the test via
    /// the cloned `Rc`.
    entered: Rc<Cell<bool>>,
    /// `on_drag_leave` witness — flips `true` when the runtime notifies this
    /// target that the compatible drag left its bounds. DD-3 (§3.7): now READ
    /// by the `DropTarget::on_drag_leave` body + the erased leave adapter.
    left: Rc<Cell<bool>>,
    /// Flips `true` iff the registered erased/typed `on_drop` adapter runs.
    dropped: Rc<Cell<bool>>,
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl DropZone {
    fn leaf(entered: Rc<Cell<bool>>, left: Rc<Cell<bool>>, dropped: Rc<Cell<bool>>) -> Self {
        Self {
            entered,
            left,
            dropped,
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

    /// Canonical `DropTarget<T>` registration: register BOTH the typed AND
    /// the erased sidecar (production widgets do this at the same call site).
    /// The MouseUp Drop arm consumes the erased sidecar; DD-3 (§3.7) the
    /// drag-over hover arm consumes the enter/leave adapters.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the drag-hover/drop allowance flow).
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

        // DD-3 (§3.7): mint the erased enter/leave adapters that reproduce this
        // DropZone's `on_drag_enter` / `on_drag_leave` bodies over the cloned
        // witness cells — the runtime's non-generic hover arm fires these when
        // a compatible drag crosses this zone's boundary. The enter adapter
        // downcast-gates on `NoteId` (mirrors the typed `on_drag_enter`).
        let entered_cell = self.entered.clone();
        let left_cell = self.left.clone();
        let on_drag_enter: Rc<dyn Fn(&dyn std::any::Any)> =
            Rc::new(move |any: &dyn std::any::Any| {
                if any.downcast_ref::<NoteId>().is_some() {
                    entered_cell.set(true);
                }
            });
        let on_drag_leave: Rc<dyn Fn()> = Rc::new(move || left_cell.set(true));
        let dropped_erased = self.dropped.clone();
        mount.drop_target({
            let handler = Rc::new(
                move |_payload: NoteId,
                      _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    dropped_erased.set(true)
                },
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
// child[0] occupies the LEFT half, child[1] the RIGHT half, so MouseDown over
// the left resolves to the SOURCE and a cursor in the right resolves to the
// DROP ZONE. Distinct regions so hit-test disambiguates cleanly.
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
        // Taffy model: enroll in the post-solve structural-placement pass
        // (the driver-independent successor to the retired `__lay_out_children`
        // placement Vec). Children EMPTY here — placement is supplied
        // post-solve by `structural_placement`.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// Place child[0] in the LEFT half, child[1] in the RIGHT half (full
    /// height), re-stamped post-solve by the connected structural-placement pass.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Taffy model: the SAME 2-child horizontal half-width split the retired
        // `__lay_out_children` override produced, re-stamped post-solve by the
        // connected structural-placement pass. Children are measured by the
        // runtime's solve; this pass only assigns their final rects. Dead ids
        // are skipped by the pass.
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
// PRESS lands in the LEFT half (x < 100) — the drag SOURCE region.
const PRESS: Point = openapp_geo::space::Point::new(40.0, 100.0);
// A point in the RIGHT half — the DROP ZONE region, far past the 4-px
// Manhattan threshold from PRESS.
const OVER_DROP: Point = openapp_geo::space::Point::new(150.0, 100.0);

fn none() -> Modifiers {
    Modifiers::NONE
}

// ───────────────────────────────────────────────────────────────────────────
// drag_allowed
// ───────────────────────────────────────────────────────────────────────────

/// **§3.7 `drag_allowed` RED #1 — a source whose `drag_allowed()` is `false`
/// MUST NOT originate a drag.**
///
/// Drives MouseDown over a DISALLOWED source then MouseMove past the
/// threshold. A correctly-wired runtime consults `DragSource::drag_allowed()`
/// at MouseDown and refuses to arm a pending drag → no payload snapshot, no
/// `drag::start` trace, and (on MouseUp over the drop zone) no `on_drop`.
///
/// Today this FAILS: the MouseDown arm (`runtime.rs:4136-4143`) arms a pending
/// drag on `has_drag_source` ALONE, so the disallowed source still promotes a
/// live drag — the snapshot runs, `drag::start` fires, and the drop is
/// delivered. The "snapshot did NOT run" assertion fires RED.
#[test]
fn disallowed_source_must_not_originate_drag() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let snapshot_ran: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let entered: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let left: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(371).unwrap()));

            let source = DragSourcePane {
                payload: NoteId(42),
                allow_drag: false, // ← DISALLOWED.
                snapshot_ran: snapshot_ran.clone(),
            };
            let zone = DropZone::leaf(entered.clone(), left.clone(), dropped.clone());
            let root = SplitStack::new(Box::new(source), Box::new(zone));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // MouseDown over the disallowed source, then MouseMove past the
            // threshold, then MouseUp over the drop zone.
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
                    pos: OVER_DROP,
                    modifiers: none(),
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: OVER_DROP,
                    button: MouseButton::Left,
                    modifiers: none(),
                }
                .build(),
            );

            // CANONICAL: the disallowed source's payload snapshot MUST NOT
            // run — the runtime must never promote a pending drag from a
            // source that returns drag_allowed() == false.
            assert!(
                !snapshot_ran.get(),
                "ARCH §3.7 L922-923: DragSource::drag_allowed() == false MUST \
                 suppress drag origination, but the runtime promoted a live \
                 drag anyway (the payload snapshot closure ran). The MouseDown \
                 arm (runtime.rs:4136-4143) arms a pending drag on \
                 has_drag_source ALONE — it never consults drag_allowed(). \
                 The fix must consult DragSource::drag_allowed() (via a \
                 non-generic widget hook, cf. __as_file_drop_target) before \
                 arming the pending drag and refuse when it returns false."
            );

            // No drag::start trace must fire for a suppressed drag.
            assert_eq!(
                subscriber.count_events_named("drag::start"),
                0,
                "ARCH §3.7: a disallowed source emitted a drag::start trace — \
                 the drag was originated despite drag_allowed() == false. \
                 Records: {:?}",
                subscriber.records()
            );

            // And the payload must never reach a drop target.
            assert!(
                !dropped.get(),
                "ARCH §3.7: a disallowed source's payload was delivered to a \
                 DropTarget::on_drop — the suppressed drag still completed."
            );
        });
    });
}

/// **§3.7 `drag_allowed` RED #2 (control / band-aid trap) — a source whose
/// `drag_allowed()` is `true` (the default) MUST still drag + drop.**
///
/// This is the regression-guard half: it must STAY green once the allowance
/// gate is wired, and it makes a "never start any drag" band-aid impossible.
/// At HEAD it already passes (an allowed source drags today), so it documents
/// the must-not-break baseline alongside the suppression test.
#[test]
fn allowed_source_still_drags_and_drops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let snapshot_ran: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let entered: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let left: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(372).unwrap()));

            let source = DragSourcePane {
                payload: NoteId(7),
                allow_drag: true, // ← ALLOWED (the default).
                snapshot_ran: snapshot_ran.clone(),
            };
            let zone = DropZone::leaf(entered.clone(), left.clone(), dropped.clone());
            let root = SplitStack::new(Box::new(source), Box::new(zone));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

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
                    pos: OVER_DROP,
                    modifiers: none(),
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: OVER_DROP,
                    button: MouseButton::Left,
                    modifiers: none(),
                }
                .build(),
            );

            assert!(
                snapshot_ran.get(),
                "control: an ALLOWED source (drag_allowed() default true) did \
                 NOT originate a drag — the allowance gate must not suppress \
                 the default path."
            );
            assert!(
                dropped.get(),
                "control: an ALLOWED source's payload did NOT reach the drop \
                 target — a band-aid that suppresses ALL drags would fail \
                 here, which is the point of this regression guard."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// on_drag_enter / on_drag_leave
// ───────────────────────────────────────────────────────────────────────────

/// **§3.7 `on_drag_enter` RED — a compatible drag ENTERING a `DropTarget`'s
/// bounds MUST notify the target.**
///
/// Begins a live drag in the LEFT half, then MouseMoves the cursor into the
/// RIGHT-half drop zone. ARCH §3.7 L937-939 + L944: "Compatible `DropTarget`
/// widgets along the hit path receive `on_drag_enter` / `on_drag_leave`."
///
/// Today this FAILS: the MouseMove drag-over arm (`runtime.rs:4204-4222`)
/// emits a `drag::over` trace + records the cursor, but never tracks the
/// hovered target nor invokes any enter hook — so `entered` stays `false`.
/// GREEN requires the runtime to track the hovered DropTarget across drag-over
/// MouseMoves and fire `on_drag_enter` on entry.
#[test]
fn compatible_drag_enter_notifies_target() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let snapshot_ran: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let entered: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let left: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(373).unwrap()));

            let source = DragSourcePane {
                payload: NoteId(42),
                allow_drag: true,
                snapshot_ran: snapshot_ran.clone(),
            };
            let zone = DropZone::leaf(entered.clone(), left.clone(), dropped.clone());
            let root = SplitStack::new(Box::new(source), Box::new(zone));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Begin the drag: MouseDown over the source, then a small move
            // STILL in the left half but past the 4-px threshold — promotes
            // to active WITHOUT yet entering the drop zone.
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
                    pos: openapp_geo::space::Point::new(60.0, 100.0), // still left half (x < 100)
                    modifiers: none(),
                }
                .build(),
            );

            // Precondition: the drag is active but has NOT entered the drop
            // zone yet (cursor still in the left/source half).
            assert!(
                snapshot_ran.get(),
                "precondition: the drag must be active before the boundary \
                 crossing (the allowed source must promote)."
            );
            assert!(
                !entered.get(),
                "precondition: on_drag_enter must NOT have fired before the \
                 cursor crosses into the drop zone — a band-aid that fires \
                 enter unconditionally is rejected here."
            );

            // Now cross into the RIGHT-half drop zone.
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: OVER_DROP,
                    modifiers: none(),
                }
                .build(),
            );

            assert!(
                entered.get(),
                "ARCH §3.7 L937-939/L944: a compatible drag entering a \
                 DropTarget's bounds MUST notify the target via on_drag_enter, \
                 but the target was never notified. The MouseMove drag-over arm \
                 (runtime.rs:4204-4222) emits a drag::over trace but never \
                 tracks the hovered DropTarget nor invokes an enter hook. The \
                 fix must add DropTarget::on_drag_enter + fire it when the \
                 hovered compatible target changes on a drag-over MouseMove."
            );
        });
    });
}

/// **§3.7 `on_drag_leave` RED — a compatible drag LEAVING a `DropTarget`'s
/// bounds MUST notify the target.**
///
/// Begins a live drag, moves the cursor INTO the drop zone (entry), then moves
/// it BACK OUT into the source half (exit). ARCH §3.7 L940/L944 mandate
/// `on_drag_leave` on exit. Pins both halves of the boundary crossing:
/// enter-on-entry THEN leave-on-exit (band-aid-immune — a fix that only fires
/// enter, or fires leave unconditionally, cannot satisfy the ordered pair).
///
/// Today this FAILS: no enter/leave wiring exists at all, so both `entered`
/// and `left` stay `false`. (The first failing assertion is the enter-on-entry
/// precondition; the leave assertion is the §3.7 leave contract proper.)
#[test]
fn compatible_drag_leave_notifies_target_on_boundary_exit() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let snapshot_ran: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let entered: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let left: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(374).unwrap()));

            let source = DragSourcePane {
                payload: NoteId(42),
                allow_drag: true,
                snapshot_ran: snapshot_ran.clone(),
            };
            let zone = DropZone::leaf(entered.clone(), left.clone(), dropped.clone());
            let root = SplitStack::new(Box::new(source), Box::new(zone));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Begin the drag (promote in the left half).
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
                    pos: openapp_geo::space::Point::new(60.0, 100.0), // still left half
                    modifiers: none(),
                }
                .build(),
            );
            // Cross INTO the drop zone (entry).
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: OVER_DROP,
                    modifiers: none(),
                }
                .build(),
            );

            assert!(
                entered.get(),
                "precondition (enter-on-entry): the drag must enter the drop \
                 zone before it can leave — on_drag_enter must have fired when \
                 the cursor crossed into the zone (ARCH §3.7 L937-939)."
            );
            assert!(
                !left.get(),
                "precondition: on_drag_leave must NOT have fired while the \
                 cursor is still inside the drop zone."
            );

            // Cross BACK OUT into the source half (exit).
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(40.0, 100.0), // back in the left half
                    modifiers: none(),
                }
                .build(),
            );

            assert!(
                left.get(),
                "ARCH §3.7 L940/L944: a compatible drag leaving a DropTarget's \
                 bounds MUST notify the target via on_drag_leave, but the \
                 target was never notified on exit. The MouseMove drag-over arm \
                 (runtime.rs:4204-4222) never tracks the previously-hovered \
                 target, so it cannot detect the exit. The fix must fire \
                 on_drag_leave on the prior target when the hovered compatible \
                 target changes (or becomes None) on a drag-over MouseMove."
            );
        });
    });
}
