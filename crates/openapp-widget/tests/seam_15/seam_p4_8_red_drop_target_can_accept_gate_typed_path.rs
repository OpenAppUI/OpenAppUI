//! INTENTIONAL RED — Phase 4.8 (event-dispatch parity group) diagnostic.
//!
//! EXPECTED TO FAIL on `main` until the **Phase 4.8 card P4.8.1 — wire
//! `DropTarget<T>::can_accept` into the typed Drop arm** lands (consult the
//! candidate target's `can_accept(&payload)` BEFORE `invoke_drop_target::<T>`
//! in `crates/openapp-widget/src/runtime.rs:2853-2854`, skipping the node /
//! continuing the leaf→root walk when it returns `false`; plumb a typed
//! `can_accept` predicate into the drop-target registry at
//! `crates/openapp-widget/src/arena.rs:463`).
//!
//! It pins the §3.7 acceptance contract: during an internal typed drop, only a
//! target that ACCEPTS the payload may receive `on_drop`. The witness drives the
//! PRODUCTION `Runtime::dispatch_drag_event::<T>` lifecycle (`DragEvent::Start`
//! then `DragEvent::Drop`, with `WidgetBounds` populated via a prior `tick`)
//! onto real widgets that impl `DropTarget<T>` and register through the genuine
//! `Widget::register_drop_targets` lazy hook, and asserts the GENUINE
//! observable downstream effect: a refusing target's `on_drop` does NOT run, and
//! a co-pathed accepting target's `on_drop` DOES run.
//!
//! This file carries TWO mechanism-witness tests:
//!   * `refusing_typed_drop_target_must_not_receive_on_drop`
//!     — a lone `DropTarget<NoteId>` whose `can_accept` returns `false`. After
//!     `Start` + `Drop` through `Runtime::dispatch_drag_event::<NoteId>`, its
//!     `dropped` witness MUST stay `false` (today it flips `true` → RED), and
//!     `can_accept` MUST have been consulted on the Drop path.
//!   * `can_accept_gate_is_selective_refusing_child_skipped_accepting_ancestor_drops`
//!     — the band-aid-immune SELECTIVITY witness. A parent `AcceptingZone`
//!     (`can_accept == true`) owns a same-point child `RefusingZone`
//!     (`can_accept == false`). The production leaf→root walk
//!     (`runtime.rs:2849-2869`) visits the refusing CHILD first, then the
//!     accepting PARENT. The wired gate MUST skip the child (`refusing_dropped
//!     == false`) and deliver to the parent (`accepting_dropped == true`). This
//!     defeats a blanket-suppression band-aid: any "fix" that merely disables
//!     `on_drop` (or that suppresses delivery without consulting `can_accept`)
//!     fails the `accepting_dropped == true` half, and the original always-fire
//!     behavior fails the `refusing_dropped == false` half. ONLY a genuine
//!     per-target `can_accept` consultation greens both.
//!
//! # The gap (architectural_debt.md Entry 7 — typed `can_accept` parity hole)
//!
//! ARCHITECTURE.md §3.7 (lines 924-942) mandates that
//! `DropTarget<P>::can_accept` gates `on_drop` — "the topmost matching target
//! during drop receives `on_drop`" — and the shipped trait rustdoc at
//! `crates/openapp-widget/src/drag.rs:173-176` makes it explicit: `on_drop` is
//! called only when a) the payload TYPE matches AND b) `can_accept` returns
//! `true` for the payload VALUE. But `Runtime::dispatch_drag_event::<T>`'s
//! `DragEvent::Drop` arm gates each node on TypeId-registration ALONE
//! (`if self.arena.has_drop_target::<T>(node_id)`, `runtime.rs:2853`) and then
//! invokes `self.arena.invoke_drop_target::<T>(node_id, p)` UNCONDITIONALLY
//! (`runtime.rs:2854`). `can_accept` is never consulted on the typed path:
//!   - `register_drop_target` (`arena.rs:463-467`) stores only the `on_drop`
//!     closure (`Rc<dyn Fn(T)>`) — no `can_accept` predicate is plumbed in;
//!   - `invoke_drop_target` (`arena.rs:489-509`) fires that closure
//!     unconditionally;
//!   - the typed `DropTarget::can_accept` (`drag.rs:192`, default-`true` body)
//!     has ZERO production callers (a `grep -rn '\.can_accept(' crates/ examples/`
//!     minus tests/fuzz and minus the FILE-drop `can_accept_files` sibling
//!     returns zero hits);
//!   - the `DragEvent::Over` arm (`runtime.rs:2747-2769`) emits `drag::over`
//!     with NO `accepted` field at all, admitting the v0.1 skip in its inline
//!     comment.
//!     So a `DropTarget<T>` whose `can_accept` returns `false` STILL receives the
//!     drop. (Contrast the FILE-drop sibling `FileDropTarget::can_accept_files`,
//!     which IS wired at `runtime.rs:4541`/`:4685` — this is the TYPED-path parity
//!     hole only.) Corroborated by `docs/TEST_CONFORMANCE_AUDIT.md:133` ("can_accept
//!     never consulted before on_drop … can_accept always-false still fires
//!     on_drop") and `docs/architectural_debt.md` Entry 7.
//!
//! # Why RED today
//!
//! After rooting real `DropTarget<NoteId>` widgets in a production
//! `openapp_widget::Runtime`, laying them out + painting a warm-up frame so
//! `WidgetBounds` is populated, a `DragEvent::Start` (primes the persisted typed
//! payload) followed by a `DragEvent::Drop` through
//! `Runtime::dispatch_drag_event::<NoteId>` hit-tests onto the refusing target
//! and — because the Drop arm gates on `has_drop_target::<NoteId>` (TypeId
//! registration) and invokes `on_drop` UNCONDITIONALLY — fires `on_drop`,
//! flipping the `dropped` witness to `true`. The assertion that it stayed
//! `false` FAILS. `can_accept` is never reached, so the auxiliary
//! `can_accept_consulted` witness also stays `false`.
//!
//! # Why no band-aid can green it (band-aid-immune)
//!
//! The assertions read the GENUINE observable behavior — whether the target's
//! own `on_drop` ran (`dropped`/`refusing_dropped`/`accepting_dropped`
//! `Cell<bool>` witnesses) — NOT a proxy. In particular:
//!   * Asserting the `drag::drop` trace `accepted` flag would NOT satisfy this
//!     witness; we never read the trace stream. The trace `accepted` bool is
//!     derived from `accepted_at.is_some()` and a band-aid could flip it without
//!     wiring `can_accept`.
//!   * A blanket "disable on_drop" band-aid fails the SELECTIVITY test's
//!     `accepting_dropped == true` half (the accepting ancestor must still
//!     receive the drop on the same walk where the refusing child was skipped).
//!   * The original always-fire behavior fails the `refusing_*` half.
//!     GREEN requires the runtime to ACTUALLY consult each candidate's
//!     `can_accept(&payload)` on the Drop path and skip the refusing node while
//!     continuing the leaf→root walk to an accepting ancestor.
//!
//! # Why it goes GREEN under the Phase 4.8 fix (no rewrite)
//!
//! When the Drop arm (`runtime.rs:2853-2854`) gains a `can_accept` consultation
//! before `invoke_drop_target` — plumbing a typed `Rc<dyn Fn(&T) -> bool>`
//! predicate into the registry at `register_drop_target` (`arena.rs:463`), or
//! exposing `arena.can_accept_drop_target::<T>(node, &payload)` — the refusing
//! node is skipped (the walk `continue`s) and an accepting ancestor receives the
//! drop. This test references NO not-yet-existent API: it asserts only on
//! existing public surface (`Runtime::dispatch_drag_event`, `Runtime::tick`,
//! `Runtime::set_root`, `WidgetArena::register_drop_target`, `insert_dyn`, the
//! `DropTarget<T>` trait) so it stays valid across the fix with no rewrite.
//!
//! # AP#18 revert-replay arm
//!
//! With the gate wired (GREEN), revert it back to the bare
//! `if self.arena.has_drop_target::<T>(node_id) { invoke_drop_target::<T>(...) }`
//! at `runtime.rs:2853-2854` (no `can_accept` consultation) → the refusing
//! target receives `on_drop` again → `refusing_dropped == true` →
//! `assert!(!refusing_dropped)` FIRES → RED restored. Re-apply the per-target
//! `can_accept` consultation → the refusing node is skipped, the accepting
//! ancestor receives the drop → both halves hold → GREEN.
//!
//! DO NOT "fix" this by deleting or `#[ignore]`-ing it — it is a TRACKED
//! intentional RED. It flips GREEN when the Phase 4.8 `can_accept`-gate wiring
//! lands.
//! Registry: docs/build/phase4.8/INDEX.md (event-dispatch parity group; card
//! P4.8.1).
//!
//! # P4.28 BINDING (through-runtime mechanism witness)
//!
//! This test is a through-runtime mechanism witness per
//! `docs/build/STAFF_GUIDE.md`. It drives the production
//! `Runtime::dispatch_drag_event::<NoteId>` Drop path (the same path
//! `crates/openapp-widget/tests/misc_7/drag_typed_payload_runtime.rs` proves reaches a
//! registered drop target's handler), reaching the targets' registered
//! `on_drop` closures. A direct `zone.on_drop(...)` call would NOT exercise the
//! Drop arm's `can_accept` gate at all — that anti-pattern is exactly what this
//! witness avoids. Lineage of the band-aid-immune behavioral witness:
//! `crates/openapp-widget/tests/seam_gate_3_drop_target_can_accept_gate.rs`
//! (the generic ship-gate sibling, commit `8fa6317`) — this Phase 4.8 witness
//! re-banners + STRENGTHENS it with the selectivity (accepting-ancestor) arm.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any) -> bool>` /
// `Box<dyn Fn(Box<dyn Any>)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity, newly reached at 1.96).
#![allow(clippy::type_complexity)]
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::drag::DragEvent;
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};

// ─── Singleton worker thread routing (canonical workspace pattern). ────────
//
// `openapp-signals` enforces a single-threaded contract via a process-global
// `OnceLock<ThreadId>`; `cargo test` runs tests in parallel by default, so
// every test touching `Signal` / `Runtime` routes through a singleton worker
// thread. Mirrors `tests/seam_gate_3_drop_target_can_accept_gate.rs` +
// `tests/drag_typed_payload_runtime.rs`.

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DropZone — a real `DropTarget<NoteId>` parametrized on acceptance. ────

/// A widget that implements [`DropTarget<NoteId>`]. `accepts` controls the
/// `can_accept` verdict; `dropped` flips `true` iff `on_drop` runs (observed
/// via the registered closure on the production Drop path);
/// `can_accept_consulted` flips `true` iff `can_accept` is ever called.
///
/// `fills_viewport` controls layout: a lone zone fills the whole arena root
/// (so any cursor inside the viewport hit-tests onto it); a child zone in the
/// selectivity scenario ALSO fills its parent's box (so the same cursor hits
/// both parent and child — the runtime's leaf→root walk then visits child,
/// then parent).
struct DropZone {
    /// `can_accept` verdict this zone reports for every payload.
    accepts: bool,
    /// Set to `true` iff the registered `on_drop` closure runs.
    dropped: Rc<Cell<bool>>,
    /// Set to `true` iff `can_accept` is consulted at all (auxiliary witness).
    can_accept_consulted: Rc<Cell<bool>>,
    /// Inline children, drained into arena ids by `register_children`
    /// (mirrors `openapp-widgets::Column`). A leaf zone has none.
    inline: RefCell<Vec<Box<dyn Widget>>>,
    /// Post-registration child ids in declaration order.
    child_ids: RefCell<Vec<WidgetId>>,
}

impl DropZone {
    /// A LEAF zone used as the WINDOW ROOT (fills the viewport via the
    /// root size-pin law; no flex contribution).
    fn leaf_root(accepts: bool, dropped: Rc<Cell<bool>>, consulted: Rc<Cell<bool>>) -> Self {
        Self {
            accepts,
            dropped,
            can_accept_consulted: consulted,
            inline: RefCell::new(Vec::new()),
            child_ids: RefCell::new(Vec::new()),
        }
    }

    /// A LEAF zone nested INSIDE another zone (fills the parent's box via
    /// `IntrinsicFill`).
    fn leaf(accepts: bool, dropped: Rc<Cell<bool>>, consulted: Rc<Cell<bool>>) -> Self {
        Self {
            accepts,
            dropped,
            can_accept_consulted: consulted,
            inline: RefCell::new(Vec::new()),
            child_ids: RefCell::new(Vec::new()),
        }
    }

    fn with_child(
        accepts: bool,
        dropped: Rc<Cell<bool>>,
        consulted: Rc<Cell<bool>>,
        child: DropZone,
    ) -> Self {
        Self {
            accepts,
            dropped,
            can_accept_consulted: consulted,
            inline: RefCell::new(vec![Box::new(child)]),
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

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — the solver-evaluated fill law (see the
        // `Renderable::layout` note above). A NESTED leaf zone carries
        // `IntrinsicFill` (`flex_grow 1` + `align_self Stretch`) so the
        // solve stretches it to the parent zone's box; a ROOT zone (leaf
        // or child-bearing) supplies NO contribution — the root size-pin
        // law (root → viewport) fills it, and its default flex box hosts
        // the nested fill child.
        // Heat 3 / U5-1 c — a childless ROOT zone declares the fill too (the
        // root pin sizes it the same), since an undeclared childless widget is
        // refused.
        if self.child_ids.borrow().is_empty() {
            Some(TaffyStyleContribution::IntrinsicFill)
        } else {
            None
        }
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

    /// Canonical `DropTarget<T>` registration body (per the rustdoc on
    /// `Widget::register_drop_targets`): register the `on_drop` handler.
    /// `register_drop_target` is the ONLY registration API at HEAD — it carries
    /// `on_drop` but NOT `can_accept`, which is exactly the unwired seam this
    /// witness pins.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let dropped = self.dropped.clone();
        // P4.8.1a — supply the erased `can_accept` verdict, routed through
        // this zone's REAL `can_accept` body (below, `:341-344`): record
        // consultation, then return `self.accepts`. Cloning the `accepts`
        // bool + the `can_accept_consulted` cell into the closure makes the
        // verdict faithful, so the auxiliary `can_accept_consulted` witness
        // flips exactly when P4.8.1b consults the stored verdict.
        let accepts = self.accepts;
        let can_accept_consulted = self.can_accept_consulted.clone();
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the can_accept GATE, not position).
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
        mount.drop_target({
            let handler = Rc::new(
                move |_payload: NoteId,
                      _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    dropped.set(true);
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

// ─── MockPainter — satisfies `tick`'s painter argument (no real surface). ──

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};
const DRAG_CURSOR: Point = openapp_geo::space::Point::new(80.0, 80.0);

/// Prime the runtime's in-flight typed payload via the production
/// `DragEvent::Start` arm, then return — callers issue the `Drop` next.
fn start_drag(runtime: &mut Runtime) {
    let source_id = runtime
        .root()
        .expect("the mounted root is the live drag source");
    let started = runtime.dispatch_drag_event::<NoteId>(DragEvent::Start {
        source_id,
        payload: NoteId(42),
        cursor: DRAG_CURSOR,
    });
    assert!(
        started,
        "premise: DragEvent::Start<NoteId> must prime the in-flight drag \
         (if this fires the witness premise broke, not the gap under test)"
    );
}

/// **P4.8.1 RED #1 — a refusing `DropTarget<NoteId>` MUST NOT receive `on_drop`.**
///
/// Drives the canonical typed drag-drop scenario end-to-end against a real lone
/// widget that REFUSES the payload (`can_accept == false`), then asserts the
/// §3.7-mandated behavior: `on_drop` did NOT run.
///
/// Today this FAILS — the Drop arm (`runtime.rs:2853-2854`) fires `on_drop` on
/// TypeId-registration alone, never consulting `can_accept`, so `dropped` flips
/// `true`. When Phase 4.8 plumbs the `can_accept` predicate into the Drop arm,
/// the refusing target is skipped and `dropped` stays `false` → GREEN.
#[test]
fn refusing_typed_drop_target_must_not_receive_on_drop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Insert via `insert_dyn` so the `register_drop_targets` lazy hook
            // fires and the `on_drop` closure lands in the drop-target registry
            // under (id, TypeId::of::<NoteId>()).
            let zone =
                DropZone::leaf_root(/*accepts=*/ false, dropped.clone(), consulted.clone());
            let (zone_id, _h) = runtime.arena_mut().insert_dyn(Box::new(zone));
            runtime.set_root(zone_id);

            // Tick once so the layout pass populates `WidgetBounds` — the Drop
            // arm hit-tests against it; without bounds the hit path is empty.
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Drive the canonical typed lifecycle: Start primes the persisted
            // payload; Drop hit-tests onto the zone and (per spec) MUST consult
            // `can_accept` before invoking `on_drop`.
            start_drag(&mut runtime);
            let _ = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
                cursor: DRAG_CURSOR,
            });

            // CANONICAL ASSERTION: a target whose `can_accept` returns `false`
            // MUST NOT receive `on_drop`. Today the Drop arm fires `on_drop`
            // unconditionally on TypeId match (runtime.rs:2853-2854) → RED.
            assert!(
                !dropped.get(),
                "P4.8.1 (ARCH §3.7 / Entry 7): a DropTarget<NoteId> whose \
                 can_accept() returned false RECEIVED on_drop. The Drop arm \
                 (runtime.rs:2853-2854) gates on has_drop_target::<T> (TypeId \
                 registration) and invokes on_drop UNCONDITIONALLY — it never \
                 consults can_accept. The fix must plumb a can_accept predicate \
                 into the drop-target registry and skip the target when it \
                 returns false."
            );

            // Auxiliary: a fully-wired gate also CONSULTS can_accept on the Drop
            // path. Today it is never called. Secondary to the on_drop witness
            // above, but it sharpens the RED→GREEN signal.
            assert!(
                consulted.get(),
                "P4.8.1: DropTarget::can_accept was NEVER consulted on the Drop \
                 path — the runtime invoked the registered on_drop handler on \
                 TypeId match alone without ever asking the target whether it \
                 accepts the payload."
            );
        });
    });
}

/// **P4.8.1 RED #2 — the `can_accept` gate is SELECTIVE (band-aid-immune).**
///
/// A parent `AcceptingZone` (`can_accept == true`) owns a same-point child
/// `RefusingZone` (`can_accept == false`). The production leaf→root walk
/// (`runtime.rs:2849-2869`) builds the hit path `[parent, child]` (both fill the
/// cursor point) and walks it leaf→root: child first, then parent. The wired
/// §3.7 gate MUST skip the refusing child and deliver `on_drop` to the accepting
/// parent.
///
/// Today this FAILS at the FIRST assertion — the refusing child receives
/// `on_drop` unconditionally (Drop arm fires on TypeId match, then `break`s the
/// walk), so `refusing_dropped == true` AND the accepting parent is never
/// reached (`accepting_dropped == false`).
///
/// This test is the band-aid trap: a "fix" that merely suppresses `on_drop`
/// fails `accepting_dropped == true`; the original always-fire behavior fails
/// `refusing_dropped == false`. ONLY a genuine per-target `can_accept`
/// consultation that skips the refuser and continues the walk greens both.
#[test]
fn can_accept_gate_is_selective_refusing_child_skipped_accepting_ancestor_drops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let refusing_dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let refusing_consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let accepting_dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let accepting_consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));

            // child = refusing leaf; parent = accepting, owns the child. Both
            // fill the viewport box, so the cursor hits both → hit path
            // [parent, child]; leaf→root walk visits child then parent.
            let child = DropZone::leaf(
                /*accepts=*/ false,
                refusing_dropped.clone(),
                refusing_consulted.clone(),
            );
            let parent = DropZone::with_child(
                /*accepts=*/ true,
                accepting_dropped.clone(),
                accepting_consulted.clone(),
                child,
            );
            let (parent_id, _h) = runtime.arena_mut().insert_dyn(Box::new(parent));
            runtime.set_root(parent_id);

            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            start_drag(&mut runtime);
            let _ = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
                cursor: DRAG_CURSOR,
            });

            // SELECTIVITY HALF A: the refusing child MUST be skipped.
            assert!(
                !refusing_dropped.get(),
                "P4.8.1 selectivity (ARCH §3.7 / Entry 7): the leaf-most \
                 DropTarget<NoteId> whose can_accept() returned false RECEIVED \
                 on_drop instead of being skipped. The Drop arm \
                 (runtime.rs:2853-2854) must consult can_accept on each \
                 candidate and continue the leaf→root walk past a refuser."
            );

            // SELECTIVITY HALF B (band-aid trap): the accepting ancestor MUST
            // receive the drop. A blanket on_drop-suppression band-aid fails
            // here; only a real per-target gate that CONTINUES the walk to the
            // accepting parent greens it.
            assert!(
                accepting_dropped.get(),
                "P4.8.1 selectivity (ARCH §3.7 / Entry 7): the accepting \
                 ancestor DropTarget<NoteId> (can_accept == true) did NOT \
                 receive on_drop after the refusing child was skipped. The Drop \
                 arm must continue the leaf→root walk past a refused node to the \
                 next accepting target (\"the topmost MATCHING target during \
                 drop receives on_drop\"). A band-aid that merely disables \
                 on_drop cannot satisfy this half."
            );

            // Auxiliary: the gate consulted the refusing child (proving the
            // skip was a real can_accept verdict, not an accident).
            assert!(
                refusing_consulted.get(),
                "P4.8.1 selectivity: DropTarget::can_accept on the refusing \
                 child was NEVER consulted — the skip (if any) was not driven by \
                 the §3.7 acceptance gate."
            );
        });
    });
}
