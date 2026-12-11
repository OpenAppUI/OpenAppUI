// SEAM-GATE #3: DropTarget can_accept gate (§3.7/INV2) unwired; Drop arms
// fire on_drop on TypeId-registration alone — ARCH §3.7 / INV2 — RED until
// migration (architectural_debt.md).
//
//! **Ship-gate for the typed `DropTarget<T>::can_accept` wiring seam.**
//!
//! Per ARCHITECTURE.md §3.7 / INV2 + the `DropTarget<T>` rustdoc
//! (`crates/openapp-widget/src/drag.rs:182-195`): the runtime's
//! `DragEvent::Drop` arm MUST consult
//! [`openapp_widget::drag::DropTarget::can_accept`] BEFORE invoking
//! [`on_drop`](openapp_widget::drag::DropTarget::on_drop). A target whose
//! `can_accept` returns `false` for the payload value MUST NOT receive the
//! drop — the runtime skips it and the drop is rejected.
//!
//! # What is unwired today (HEAD)
//!
//! `crates/openapp-widget/src/runtime.rs:2919-2940` (the `DragEvent::Drop`
//! arm) gates ONLY on `self.arena.has_drop_target::<T>(node_id)` — a
//! TypeId-registration check — then calls `invoke_drop_target::<T>`
//! UNCONDITIONALLY. `can_accept` is NEVER called. The drop-target registry
//! (`register_drop_target` at arena.rs:463) stores only the `on_drop`
//! closure (`Rc<dyn Fn(T)>`); there is no `can_accept` predicate plumbed
//! into the Drop arm. The companion `DragEvent::Over` arm
//! (runtime.rs:2818-2841) emits `drag::over` with NO `accepted` field at
//! all, confirming `can_accept` is consulted nowhere on the typed path.
//!
//! (Contrast the FILE-drop path — `FileDropTarget::can_accept_files` — which
//! IS wired, per `tests/file_drop_dispatch.rs::
//! file_drop_dispatch_refusing_widget_yields_ignored_and_clean_state`. This
//! gate pins the parity gap for the TYPED `DropTarget<T>` path.)
//!
//! # Why this gate COMPILES today and FAILS today
//!
//! Every driving symbol exists at HEAD: `Runtime::dispatch_drag_event`,
//! `DragEvent::{Start, Drop}`, the `DropTarget<T>` trait (with its
//! `can_accept` default + override), `WidgetArena::register_drop_target`,
//! `insert_dyn` (which fires the `register_drop_targets` lazy hook), and
//! the `tick`/`set_root` bounds-population path. The ONLY thing missing is
//! the wire from `can_accept` into the Drop arm.
//!
//! - **Today (RED):** the runtime fires `on_drop` on TypeId match alone,
//!   ignoring our target's `can_accept == false`. The witness flips to
//!   `true`; the assertion that it stayed `false` FAILS.
//! - **After the migration (GREEN):** the Drop arm consults `can_accept`,
//!   sees `false`, skips `on_drop`. The witness stays `false`; the gate
//!   passes.
//!
//! Recipe (verification suggested_fix): register a DropTarget whose
//! can_accept returns false for a payload, dispatch a drop, assert on_drop
//! did NOT run.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(&dyn Any) -> bool>` /
// `Box<dyn Fn(Box<dyn Any>)>` adapters; a type alias per site would not
// improve clarity (clippy 1.96 type_complexity, newly reached at 1.96).
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::drag::DragEvent;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton worker thread routing (canonical workspace pattern). ────────
//
// `openapp-signals` enforces a single-threaded contract via a
// process-global `OnceLock<ThreadId>`; `cargo test` runs tests in parallel
// by default, so every test touching `Signal` / `Runtime` routes through a
// singleton worker thread. Mirrors `tests/file_drop_dispatch.rs` +
// `tests/drag_typed_payload_runtime.rs`.

use openapp_test_worker::on_main;

/// Typed drag payload — a distinct `'static` type so the runtime's
/// typed-channel (`TypeId::of::<NoteId>()`) routes it unambiguously.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── RefusingDropZone — a real `DropTarget<NoteId>` that refuses. ──────────

/// A widget that implements [`DropTarget<NoteId>`] and ALWAYS refuses via
/// `can_accept`. Its `on_drop` flips a shared `dropped` witness so the test
/// can observe whether the runtime (wrongly) delivered a drop the target
/// rejected.
///
/// Fills the entire arena root (layout reports `c.max`) so any hit-test
/// position within the runtime's viewport resolves to this widget on the
/// hit path — the Drop arm's leaf→root walk therefore reaches it.
struct RefusingDropZone {
    /// Set to `true` iff `on_drop` runs. The gate asserts this stays
    /// `false`: a refusing target MUST NOT receive the drop.
    dropped: Rc<Cell<bool>>,
    /// Set to `true` iff `can_accept` is consulted at all. Auxiliary
    /// witness — when the migration wires the gate, `can_accept` fires
    /// (and returns `false`). Today it is never called.
    can_accept_consulted: Rc<Cell<bool>>,
}

impl Renderable for RefusingDropZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RefusingDropZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RefusingDropZone"
    }

    /// Canonical `DropTarget<T>` registration body (per the rustdoc on
    /// `Widget::register_drop_targets`): capture cheap-cloneable state and
    /// register the `on_drop` handler. `register_drop_target` is the ONLY
    /// registration API at HEAD — it carries `on_drop` but NOT `can_accept`,
    /// which is exactly the unwired seam this gate pins.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let dropped = self.dropped.clone();
        // P4.8.1a — supply the erased `can_accept` verdict that mirrors
        // this zone's real `can_accept` (below): record consultation, then
        // ALWAYS refuse. Routing through the real body means the auxiliary
        // `can_accept_consulted` witness flips exactly when the migration
        // (P4.8.1b) consults the stored verdict. The `set(consulted); false`
        // shape — not a blanket `|_| false` — keeps the verdict faithful.
        let can_accept_consulted = self.can_accept_consulted.clone();
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the refuse-gate, not position).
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
                false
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

/// **SEAM-GATE #3 — `DropTarget::can_accept` gates `on_drop` on the typed path.**
///
/// Drives the canonical typed drag-drop scenario end-to-end against a real
/// widget that REFUSES the payload (`can_accept` returns `false`), then
/// asserts the canonical wired behavior: `on_drop` did NOT run.
///
/// Today this FAILS — the Drop arm (runtime.rs:2919-2940) fires `on_drop`
/// on TypeId-registration alone, never consulting `can_accept`, so the
/// `dropped` witness flips to `true`. When the migration plumbs the
/// `can_accept` predicate into the Drop arm, the runtime skips the refusing
/// target and the witness stays `false` → GREEN.
#[test]
fn refusing_drop_target_can_accept_false_must_not_receive_on_drop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let can_accept_consulted: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Insert via `insert_dyn` so the `register_drop_targets` lazy
            // hook fires (arena.rs:869-871) and the `on_drop` closure lands
            // in the drop-target registry under (id, TypeId::of::<NoteId>()).
            let zone = RefusingDropZone {
                dropped: dropped.clone(),
                can_accept_consulted: can_accept_consulted.clone(),
            };
            let (zone_id, _h) = runtime.arena_mut().insert_dyn(Box::new(zone));
            runtime.set_root(zone_id);

            // Tick once so the layout pass populates `WidgetBounds` — the
            // Drop arm hit-tests against it; without bounds the hit path is
            // empty and the Drop never reaches a target.
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Drive the canonical typed lifecycle: Start primes the
            // persisted payload; Drop hit-tests onto the zone and (per spec)
            // MUST consult `can_accept` before invoking `on_drop`.
            let source_id = runtime
                .root()
                .expect("the mounted root is the live drag source");
            let started = runtime.dispatch_drag_event::<NoteId>(DragEvent::Start {
                source_id,
                payload: NoteId(42),
                cursor: DRAG_CURSOR,
            });
            assert!(started, "Start<NoteId> must prime the in-flight drag");

            let _ = runtime.dispatch_drag_event::<NoteId>(DragEvent::Drop {
                cursor: DRAG_CURSOR,
            });

            // CANONICAL ASSERTION (the ship-gate): a target whose
            // `can_accept` returns `false` MUST NOT receive `on_drop`.
            //
            // Today: the Drop arm fires `on_drop` unconditionally on TypeId
            // match (runtime.rs:2924-2933) → `dropped == true` → this FAILS
            // (RED). After the migration wires `can_accept` into the Drop
            // arm → the refusing target is skipped → `dropped == false` →
            // GREEN.
            assert!(
                !dropped.get(),
                "SEAM-GATE #3 (ARCH §3.7 / INV2): a DropTarget<NoteId> whose \
                 can_accept() returned false RECEIVED on_drop. The Drop arm \
                 (runtime.rs:2919-2940) gates on has_drop_target::<T> (TypeId \
                 registration) and invokes on_drop UNCONDITIONALLY — it never \
                 consults can_accept. The migration must plumb a can_accept \
                 predicate into the drop-target registry and skip the target \
                 when it returns false."
            );

            // Auxiliary diagnostic: a fully-wired migration also CONSULTS
            // can_accept on the Drop path. Today it is never called. This
            // assertion is secondary to the on_drop witness above (the
            // primary canonical behavior), but it sharpens the RED→GREEN
            // signal: the gate greens only when the runtime actually reaches
            // the predicate.
            assert!(
                can_accept_consulted.get(),
                "SEAM-GATE #3: DropTarget::can_accept was NEVER consulted on \
                 the Drop path — the runtime invoked the registered on_drop \
                 handler on TypeId match alone without ever asking the target \
                 whether it accepts the payload."
            );
        });
    });
}
