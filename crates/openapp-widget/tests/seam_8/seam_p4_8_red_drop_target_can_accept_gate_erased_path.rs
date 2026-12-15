//! INTENTIONAL RED — Phase 4.8 (event-dispatch parity group) diagnostic.
//!
//! EXPECTED TO FAIL on `main` until the **Phase 4.8 card P4.8.1 — gate BOTH
//! Drop arms on `DropTarget<T>::can_accept`** lands. This witness pins the
//! ERASED Drop arm — the REAL production mouse-release drop path — which the
//! typed-arm sibling witness
//! (`seam_p4_8_red_drop_target_can_accept_gate_typed_path.rs`) does NOT cover.
//!
//! The fix must consult the candidate target's acceptance BEFORE
//! `invoke_drop_target_erased` in the `UiEvent::MouseUp { Left }` Drop arm at
//! `crates/openapp-widget/src/runtime.rs:3863-3866`, skipping the node /
//! continuing the leaf→root walk when it refuses (mirroring the typed-arm gate
//! at `runtime.rs:2853-2854`). RECOMMENDED wiring route (per the card's
//! REFINEMENTS): a non-generic widget hook reaching the `DropTarget::can_accept`
//! trait method, exactly as the FILE-drop precedent reaches
//! `FileDropTarget::can_accept_files` via `__as_file_drop_target`
//! (`widget.rs:558` / `runtime.rs:4540-4541`) — because the erased arm cannot
//! name `T` to call the typed `can_accept` directly.
//!
//! # Why a SECOND witness (the typed-arm witness is NOT sufficient)
//!
//! There are TWO unconditional Drop arms in `runtime.rs`:
//!   * the TYPED arm `Runtime::dispatch_drag_event::<T>` `DragEvent::Drop`
//!     (`runtime.rs:2853-2854`: `has_drop_target::<T>` →
//!     `invoke_drop_target::<T>`), the orchestrator / test-seam path; and
//!   * the ERASED arm `Runtime::dispatch_event` `UiEvent::MouseUp { Left }`
//!     with a live drag in flight (`runtime.rs:3863-3866`:
//!     `has_drop_target_erased` → `invoke_drop_target_erased`), which is the
//!     path a REAL mouse release on a live drag takes.
//!     Production widgets register BOTH sidecars at the SAME
//!     `register_drop_targets` call site (`tree/widget.rs:934` + `:935`). A fix
//!     that gates only the typed arm would GREEN the typed-arm witness while a real
//!     mouse-release drop on a refusing target STILL fires `on_drop` through this
//!     erased arm — a false closure of `architectural_debt.md` Entry 7. This
//!     witness drives the genuine mouse-release path so only a BOTH-arms fix greens
//!     the phase.
//!
//! # The gap (architectural_debt.md Entry 7 — erased-arm half)
//!
//! ARCHITECTURE.md §3.7 (lines 924-942) and the shipped trait rustdoc at
//! `crates/openapp-widget/src/drag.rs:173-176` mandate that `on_drop` fires only
//! when a) the payload TYPE matches AND b) `can_accept` returns `true` for the
//! payload value. But the `UiEvent::MouseUp { Left }` Drop arm gates each node
//! on `has_drop_target_erased(node, type_id)` (TypeId-registration ALONE,
//! `runtime.rs:3863`) and then invokes `invoke_drop_target_erased(node, type_id,
//! boxed)` UNCONDITIONALLY (`runtime.rs:3864-3866`). `can_accept` is never
//! consulted:
//!   - `register_drop_target_erased` (`arena.rs:731-748`) stores only the
//!     erased `on_drop` adapter (`Rc<dyn Fn(Box<dyn Any>)>`) keyed by
//!     `(node → (TypeId, adapter))` — no `can_accept` predicate is plumbed in;
//!   - `invoke_drop_target_erased` (`arena.rs:644-693`) fires that adapter on a
//!     bare TypeId-equality check, with no acceptance gate;
//!   - the typed `DropTarget::can_accept` (`drag.rs:192`, default-`true` body)
//!     has ZERO callers in EITHER arm (only the FILE-drop sibling
//!     `can_accept_files` is wired, `runtime.rs:4541`/`:4685`).
//!     So a `DropTarget<T>` whose `can_accept` returns `false` STILL receives the
//!     drop on a real mouse release. Corroborated by
//!     `docs/TEST_CONFORMANCE_AUDIT.md:133` and `docs/architectural_debt.md`
//!     Entry 7.
//!
//! # Why RED today
//!
//! The witness builds a REAL live-drag interaction through the production
//! `Runtime::dispatch_event` mouse state machine — NOT the orchestrator-seam
//! `dispatch_drag_event::<T>`:
//!   1. a `DragSourcePane` registers a `<NoteId>` snapshot via
//!      `WidgetArena::register_drag_source` (its `register_drag_sources`
//!      hook), so `has_drag_source` is true at its position;
//!   2. `UiEvent::MouseDown { Left }` over the source records a `pending_drag`
//!      (`runtime.rs:3738-3744`);
//!   3. `UiEvent::MouseMove` past the 4-px Manhattan threshold promotes it:
//!      `take_drag_payload` snapshots `NoteId(42)`, `active_drag_payload` +
//!      `runtime_active_drag` are set (`runtime.rs:3755-3803`);
//!   4. `UiEvent::MouseUp { Left }` over the refusing `DropZone` enters the
//!      erased Drop arm (`runtime.rs:3835-3895`), hit-tests onto the refusing
//!      zone, and — because the arm gates on `has_drop_target_erased` (TypeId)
//!      and invokes `invoke_drop_target_erased` UNCONDITIONALLY — fires the
//!      registered erased `on_drop` adapter, flipping `dropped` to `true`.
//!      The assertion that `dropped` stayed `false` FAILS. `can_accept` is never
//!      reached, so the auxiliary `can_accept_consulted` witness also stays `false`.
//!
//! # Why no band-aid can green it (band-aid-immune)
//!
//! The assertions read the GENUINE observable behavior — whether the target's
//! own registered erased `on_drop` ran (`dropped` / `refusing_dropped` /
//! `accepting_dropped` `Cell<bool>` witnesses) — NOT a proxy. In particular:
//!   * Asserting the `drag::drop` trace `accepted` flag would NOT satisfy this
//!     witness; we never read the trace stream. A band-aid could flip the trace
//!     bool without gating `on_drop`.
//!   * A blanket "disable the erased on_drop" band-aid fails the SELECTIVITY
//!     test's `accepting_dropped == true` half (the accepting ancestor must
//!     still receive the drop on the same mouse-release walk where the refusing
//!     child was skipped).
//!   * The original always-fire behavior fails the `refusing_*` half.
//!   * Gating ONLY the typed arm (`dispatch_drag_event::<T>`) leaves this
//!     witness RED — it drives the erased mouse-release arm exclusively.
//!     GREEN requires the runtime to ACTUALLY consult each candidate's acceptance on
//!     the MouseUp Drop path and skip the refusing node while continuing the
//!     leaf→root walk to an accepting ancestor.
//!
//! # Why it goes GREEN under the Phase 4.8 fix (no rewrite)
//!
//! When the erased Drop arm (`runtime.rs:3863-3866`) gains an acceptance
//! consultation before `invoke_drop_target_erased` — RECOMMENDED via a
//! non-generic widget hook reaching `DropTarget::can_accept` (the file-drop
//! `__as_file_drop_target` precedent), or via an erased `can_accept` predicate
//! plumbed into the erased registry at `register_drop_target_erased`
//! (`arena.rs:731`) — the refusing node is skipped (the walk `continue`s) and an
//! accepting ancestor receives the drop. This test references NO not-yet-existent
//! API: it asserts only on existing public surface (`Runtime::dispatch_event`,
//! `Runtime::tick`, `Runtime::set_root`, `WidgetArena::register_drag_source`,
//! `WidgetArena::insert_dyn`, the `DragSource<T>` / `DropTarget<T>` traits) so it
//! stays valid across the fix with no rewrite.
//!
//! # AP#18 revert-replay arm
//!
//! With the gate wired (GREEN), revert it back to the bare
//! `if self.arena.has_drop_target_erased(node_id, type_id) {
//! invoke_drop_target_erased(node_id, type_id, boxed) }` at
//! `runtime.rs:3863-3866` (no acceptance consultation) → the refusing target
//! receives `on_drop` again on mouse release → `refusing_dropped == true` →
//! `assert!(!refusing_dropped)` FIRES → RED restored. Re-apply the per-target
//! acceptance consultation → the refusing node is skipped, the accepting
//! ancestor receives the drop → both halves hold → GREEN.
//!
//! DO NOT "fix" this by deleting or `#[ignore]`-ing it — it is a TRACKED
//! intentional RED. It flips GREEN when the Phase 4.8 BOTH-arms `can_accept`-gate
//! wiring lands.
//! Registry: docs/build/phase4.8/INDEX.md (event-dispatch parity group; card
//! P4.8.1 — ERASED arm).
//!
//! # P4.28 BINDING (through-runtime mechanism witness)
//!
//! This test is a through-runtime mechanism witness per
//! `docs/build/STAFF_GUIDE.md`. It drives the production
//! `Runtime::dispatch_event` mouse state machine end-to-end (MouseDown →
//! MouseMove threshold-cross → MouseUp) — the SAME path a real pointer release
//! during a live internal drag takes — reaching the targets' registered erased
//! `on_drop` adapters. A direct `zone.on_drop(...)` or orchestrator-seam
//! `dispatch_drag_event::<T>` call would NOT exercise the MouseUp erased Drop
//! arm's acceptance gate — that is exactly what this witness avoids. Sibling:
//! `seam_p4_8_red_drop_target_can_accept_gate_typed_path.rs` (the typed-arm
//! half); together they pin BOTH unconditional Drop arms.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any) -> bool>` /
// `Box<dyn Fn(Box<dyn Any>)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity, newly reached at 1.96).
#![allow(clippy::type_complexity)]
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ─── Singleton worker thread routing (canonical workspace pattern). ────────
//
// `openapp-signals` enforces a single-threaded contract via a process-global
// `OnceLock<ThreadId>`; `cargo test` runs tests in parallel by default, so
// every test touching `Signal` / `Runtime` routes through a singleton worker
// thread. Mirrors `seam_p4_8_red_drop_target_can_accept_gate_typed_path.rs`.

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DragSourcePane — a real `DragSource<NoteId>` so the live drag promotes.
//
// The live MouseUp erased Drop arm only runs when `runtime_active_drag` is
// set, which requires a real `register_drag_source` snapshot to fire at the
// 4-px threshold cross. This pane registers that snapshot and occupies the
// LEFT half of the viewport so MouseDown over it records the pending drag.

struct DragSourcePane {
    payload: NoteId,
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

    /// Register the typed drag-source snapshot (canonical
    /// `register_drag_sources` body), so the runtime's MouseDown→MouseMove
    /// threshold-cross promotes a live drag carrying `NoteId`.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let payload = self.payload;
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_press: openapp_geo::space::Point<openapp_geo::space::Local>| payload,
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
        );
    }
}

// ─── DropZone — a real `DropTarget<NoteId>` parametrized on acceptance. ────
//
// `accepts` controls the `can_accept` verdict; `dropped` flips `true` iff the
// registered erased `on_drop` adapter runs (observed via the closure on the
// production MouseUp Drop path); `can_accept_consulted` flips `true` iff
// `can_accept` is ever called. Fills its parent's box so the MouseUp cursor
// always hit-tests onto it; a child zone ALSO fills its parent's box (so the
// same release point hits both parent and child — the runtime's leaf→root walk
// then visits child, then parent).

struct DropZone {
    accepts: bool,
    dropped: Rc<Cell<bool>>,
    can_accept_consulted: Rc<Cell<bool>>,
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl DropZone {
    fn leaf(accepts: bool, dropped: Rc<Cell<bool>>, consulted: Rc<Cell<bool>>) -> Self {
        Self {
            accepts,
            dropped,
            can_accept_consulted: consulted,
            inline: RefCell::new(Vec::new()),
            child_ids: RefCell::new(Vec::new()),
        }
    }

    /// A drop zone that OWNS a single inline child filling its own box (the
    /// child therefore hit-tests at the same point — the leaf→root walk visits
    /// the child first, then this zone). Used to build the accepting-parent ⊃
    /// refusing-child selectivity arrangement.
    fn with_child(
        accepts: bool,
        dropped: Rc<Cell<bool>>,
        consulted: Rc<Cell<bool>>,
        child: Box<dyn Widget>,
    ) -> Self {
        Self {
            accepts,
            dropped,
            can_accept_consulted: consulted,
            inline: RefCell::new(vec![child]),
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
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        if self.accepts {
            "AcceptingDropZone"
        } else {
            "RefusingDropZone"
        }
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }

    /// Drain inline children into the arena (canonical
    /// `openapp-widgets::Column::register_children` shape) so the hit-test
    /// walk reaches them.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }

    /// Place the single owned child (if any) filling THIS zone's box, so
    /// the child hit-tests at the same point — the leaf→root walk visits
    /// the child first, then this zone. (P4.15.14-a2: the retired
    /// `__lay_out_children` full-box placement is expressed as SOLVE-time
    /// flex law, NOT a post-solve `structural_placement` hook — this
    /// zone is itself a structural CHILD of `SplitStack`, whose restamp
    /// lands in the same post-solve pass, so the zone's own solved box is
    /// not yet final when the hooks are read; the solver-evaluated flex
    /// law has no such ordering dependency. A LEAF zone carries
    /// `IntrinsicFill` (`flex_grow 1` + `align_self Stretch`) and fills
    /// its parent zone's box by the solve; a child-bearing zone supplies
    /// NO contribution — its own box comes from the SplitStack restamp
    /// (or the root size-pin when used as a root), and its default flex
    /// box hosts the nested fill child.)
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child_ids.borrow().is_empty() {
            Some(TaffyStyleContribution::IntrinsicFill)
        } else {
            None
        }
    }

    /// Canonical `DropTarget<T>` registration body: production widgets
    /// (`tree/widget.rs:934-935`) register BOTH the typed AND the erased
    /// sidecar at this call site. The MouseUp Drop arm consumes the ERASED
    /// sidecar (`register_drop_target_erased`); both carry `on_drop` but NOT
    /// `can_accept`, which is exactly the unwired seam this witness pins.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // P4.8.1a — build the erased `can_accept` verdict ONCE, routed
        // through this zone's REAL `can_accept` body (below, `:413-416`):
        // record consultation, then return `self.accepts`. Pass it to BOTH
        // register_* calls (clone the `Rc<dyn Fn>` for the second). Cloning
        // the `accepts` bool + the `can_accept_consulted` cell makes the
        // verdict faithful, so the auxiliary witness flips exactly when
        // P4.8.1c consults the stored verdict.
        let accepts = self.accepts;
        let can_accept_consulted = self.can_accept_consulted.clone();
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the erased can_accept GATE).
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(
            move |any: &dyn std::any::Any,
                  _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                if any.downcast_ref::<NoteId>().is_none() {
                    return false;
                }
                can_accept_consulted.set(true);
                accepts
            },
        );

        let dropped_erased = self.dropped.clone();
        // DD-3 (§3.7): default no-op enter/leave adapters (this seam pins the
        // can_accept gate, not drag-hover highlight).
        let on_drag_enter: Rc<dyn Fn(&dyn std::any::Any)> = Rc::new(|_any: &dyn std::any::Any| {});
        let on_drag_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = Rc::new(
                move |_payload: NoteId,
                      _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    dropped_erased.set(true);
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

// ─── SplitStack — a root container that lays children out side by side. ────
//
// The source and the drop target must occupy DISTINCT screen regions so the
// hit-test cleanly disambiguates: MouseDown over the LEFT half resolves to the
// source (`has_drag_source` → pending drag), MouseUp over the RIGHT half
// resolves to the drop zone (the erased Drop arm walks its hit path). A single
// overlapping stack does NOT work — hit-test reverse-iterates children and
// short-circuits on the first sibling that claims the point, so co-located
// siblings never both appear on the path. SplitStack places child[0] in the
// left half and child[1] in the right half (exactly two children).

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

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    /// Place child[0] in the LEFT half, child[1] in the RIGHT half (each full
    /// height) of the SOLVED box. (P4.15.14-a2: the retired
    /// `__lay_out_children` half-split placement, re-homed onto the
    /// driver-independent post-solve hook.)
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
            .map(|(i, &id)| {
                StructuralChildPlacement::new(
                    id,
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
// PRESS lands in the LEFT half (x < 100) — the drag SOURCE region (MouseDown
// resolves to the source's `has_drag_source`).
const PRESS: Point = openapp_geo::space::Point::new(40.0, 100.0);
// RELEASE lands in the RIGHT half (x >= 100) — the DROP ZONE region. It is far
// past the 4-px Manhattan threshold from PRESS (so the MouseMove promotes the
// drag to active) and inside the viewport (so the MouseUp hit-tests onto the
// drop zone, NOT the source).
const RELEASE: Point = openapp_geo::space::Point::new(150.0, 100.0);

fn none() -> Modifiers {
    Modifiers::NONE
}

/// **P4.8.1 RED (erased arm) #1 — a refusing `DropTarget<NoteId>` MUST NOT
/// receive `on_drop` on a REAL mouse release.**
///
/// Drives the canonical live drag-drop scenario end-to-end through the
/// production `Runtime::dispatch_event` mouse state machine onto a real lone
/// widget that REFUSES the payload (`can_accept == false`), then asserts the
/// §3.7-mandated behavior: `on_drop` did NOT run.
///
/// Today this FAILS — the MouseUp erased Drop arm (`runtime.rs:3863-3866`)
/// invokes the erased `on_drop` adapter on TypeId-registration alone, never
/// consulting `can_accept`, so `dropped` flips `true`. When Phase 4.8 gates the
/// erased arm, the refusing target is skipped and `dropped` stays `false` →
/// GREEN.
#[test]
fn refusing_erased_drop_target_must_not_receive_on_drop_on_mouse_release() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));

            // SplitStack: LEFT = drag SOURCE (MouseDown over PRESS begins the
            // drag), RIGHT = the lone refusing DROP ZONE (MouseUp over RELEASE
            // hit-tests onto it). Distinct regions so hit-test disambiguates.
            let source = DragSourcePane {
                payload: NoteId(42),
            };
            let refusing =
                DropZone::leaf(/*accepts=*/ false, dropped.clone(), consulted.clone());
            let root = SplitStack::new(Box::new(source), Box::new(refusing));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            // Tick once so the layout pass populates `WidgetBounds` — the hit
            // test (MouseDown source resolve + MouseUp drop walk) reads it.
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            {
                let __w606_input_0 = &mut runtime;
                let runtime: &mut Runtime = __w606_input_0;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: PRESS,
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
                // Cross the 4-px Manhattan threshold → promotes pending→active, snapshots
                // the typed payload, sets runtime_active_drag.
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: RELEASE,
                        modifiers: none(),
                    }
                    .build(),
                );
                // Release: enters the erased Drop arm (runtime.rs:3835-3895).
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: RELEASE,
                        button: MouseButton::Left,
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            // CANONICAL ASSERTION: a target whose `can_accept` returns `false`
            // MUST NOT receive `on_drop` on a real mouse release. Today the
            // MouseUp erased Drop arm fires `on_drop` unconditionally on TypeId
            // match (runtime.rs:3863-3866) → RED.
            assert!(
                !dropped.get(),
                "P4.8.1 ERASED arm (ARCH §3.7 / Entry 7): a <NoteId> \
                 whose can_accept() returned false RECEIVED on_drop on a real \
                 mouse release. The MouseUp erased Drop arm \
                 (runtime.rs:3863-3866) gates on has_drop_target_erased \
                 (TypeId) and invokes invoke_drop_target_erased UNCONDITIONALLY \
                 — it never consults can_accept. The fix must gate the erased \
                 arm (recommended: a non-generic widget hook reaching \
                 ::can_accept, cf. the __as_file_drop_target \
                 precedent) and skip the target when it refuses."
            );

            // Auxiliary: a fully-wired gate also CONSULTS can_accept on the
            // mouse-release Drop path. Today it is never called.
            assert!(
                consulted.get(),
                "P4.8.1 ERASED arm: DropTarget::can_accept was NEVER consulted \
                 on the MouseUp Drop path — the runtime invoked the registered \
                 erased on_drop adapter on TypeId match alone without ever \
                 asking the target whether it accepts the payload."
            );
        });
    });
}

/// **P4.8.1 RED (erased arm) #2 — the gate is SELECTIVE on a REAL mouse
/// release (band-aid-immune).**
///
/// A parent `AcceptingZone` (`can_accept == true`) owns a same-point child
/// `RefusingZone` (`can_accept == false`); the drag SOURCE is nested deepest so
/// MouseDown begins the drag. The production MouseUp leaf→root walk visits the
/// refusing child, then the accepting parent. The wired §3.7 gate MUST skip the
/// refusing child and deliver `on_drop` to the accepting parent.
///
/// Today this FAILS at the FIRST assertion — the refusing child receives
/// `on_drop` unconditionally on mouse release (erased arm fires on TypeId
/// match, then `break`s the walk), so `refusing_dropped == true` AND the
/// accepting parent is never reached.
///
/// Band-aid trap: a "fix" that merely suppresses the erased `on_drop` fails
/// `accepting_dropped == true`; the original always-fire fails
/// `refusing_dropped == false`; a typed-arm-only fix leaves BOTH halves failing
/// (this drives the erased arm). ONLY a genuine per-target acceptance
/// consultation on the erased arm that skips the refuser and continues the walk
/// greens both.
#[test]
fn erased_can_accept_gate_is_selective_on_mouse_release() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let refusing_dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let refusing_consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let accepting_dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let accepting_consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(12).unwrap()));

            // SplitStack: LEFT = drag SOURCE (MouseDown over PRESS begins the
            // drag). RIGHT = the accepting PARENT zone OWNING a same-box
            // refusing CHILD zone (DropZone::with_child places the child
            // filling the parent's box). At RELEASE the hit path into the
            // right half is [accepting_parent, refusing_child]; the MouseUp
            // leaf→root walk visits the refusing child first, then the
            // accepting parent — exactly the selectivity arrangement.
            let source = DragSourcePane {
                payload: NoteId(42),
            };
            let refusing_child = DropZone::leaf(
                /*accepts=*/ false,
                refusing_dropped.clone(),
                refusing_consulted.clone(),
            );
            let accepting_parent = DropZone::with_child(
                /*accepts=*/ true,
                accepting_dropped.clone(),
                accepting_consulted.clone(),
                Box::new(refusing_child),
            );
            let root = SplitStack::new(Box::new(source), Box::new(accepting_parent));

            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            {
                let __w606_input_0 = &mut runtime;
                let runtime: &mut Runtime = __w606_input_0;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: PRESS,
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
                // Cross the 4-px Manhattan threshold → promotes pending→active, snapshots
                // the typed payload, sets runtime_active_drag.
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: RELEASE,
                        modifiers: none(),
                    }
                    .build(),
                );
                // Release: enters the erased Drop arm (runtime.rs:3835-3895).
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: RELEASE,
                        button: MouseButton::Left,
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            // SELECTIVITY HALF A: the refusing child MUST be skipped on the
            // mouse-release walk.
            assert!(
                !refusing_dropped.get(),
                "P4.8.1 ERASED selectivity (ARCH §3.7 / Entry 7): the leaf-most \
                 DropTarget<NoteId> whose can_accept() returned false RECEIVED \
                 on_drop on mouse release instead of being skipped. The MouseUp \
                 erased Drop arm (runtime.rs:3863-3866) must consult can_accept \
                 on each candidate and continue the leaf→root walk past a \
                 refuser."
            );

            // SELECTIVITY HALF B (band-aid trap): the accepting ancestor MUST
            // receive the drop on the SAME mouse release.
            assert!(
                accepting_dropped.get(),
                "P4.8.1 ERASED selectivity (ARCH §3.7 / Entry 7): the accepting \
                 ancestor <NoteId> (can_accept == true) did NOT \
                 receive on_drop on mouse release after the refusing child was \
                 skipped. The erased Drop arm must continue the leaf→root walk \
                 past a refused node to the next accepting target. A band-aid \
                 that merely disables on_drop — or that gates only the typed \
                 dispatch_drag_event arm — cannot satisfy this half."
            );

            // Auxiliary: the gate consulted the refusing child (proving the
            // skip was a real can_accept verdict, not an accident).
            assert!(
                refusing_consulted.get(),
                "P4.8.1 ERASED selectivity: DropTarget::can_accept on the \
                 refusing child was NEVER consulted on the MouseUp path — the \
                 skip (if any) was not driven by the §3.7 acceptance gate."
            );
        });
    });
}
