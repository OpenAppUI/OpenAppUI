//! INTENTIONAL RED — Phase 4.10 (architectural_debt.md Entry 15) diagnostic.
//!
//! EXPECTED TO FAIL on `main` until the **Phase 4.10 card P4.10.15 — wire
//! deferred widget-drop (queue_drop / drain frame N+1)** lands: route
//! `Runtime::remove_widget` (`crates/openapp-widget/src/runtime.rs:6733`)
//! through a `drop_queue` that RECORDS the intent without firing `Drop`, and
//! add a drain step at the top of `Runtime::tick`
//! (`crates/openapp-widget/src/runtime.rs:6526`, alongside the existing step-1
//! drains at `:6575`) that pops the queue and runs the real removal
//! (`arena.remove` + the Q40 / Taffy / AX teardown currently in
//! `remove_widget`'s body) on frame N+1.
//!
//! It pins ARCHITECTURE.md §12.8 note 12 (`docs/ARCHITECTURE.md:5419-5426`):
//! widget drops are *deferred to step 1 of the next frame*; during paint
//! (step 8, `&self`) `ctx.queue_drop(widget_id)` records the intent but does
//! NOT execute the `Drop` impl, and step 1 of frame N+1 drains the queued
//! drops and fires their `Drop` impls. The witness drives the PRODUCTION
//! removal path — `Runtime::remove_widget` (the canonical removal entry point
//! per its rustdoc at `runtime.rs:1475-1477`: "Callers must NOT call
//! `WidgetArena::remove` directly … Use `Self::remove_widget`") followed by
//! `Runtime::tick` (the per-frame pump the migration must teach to drain) — and
//! asserts the GENUINE spec-mandated downstream effect via TWO independent
//! observables, NOT a return value or trace:
//!   * a `DropProbe` widget whose `Drop` impl flips a shared
//!     `Rc<Cell<bool>>` — flips `true` exactly when the boxed widget is really
//!     dropped (the arena owns the `Box<dyn Widget>`; the box drops only when
//!     its slot is removed); AND
//!   * `Runtime::arena().get(id)` (`runtime.rs:1468` → `arena.rs:1145`,
//!     returning `Option<&dyn Widget>`) — `Some` while the widget is live in
//!     the arena, `None` once its slot is removed.
//!
//! These two observables are TIGHTLY coupled to genuine deferral: the arena
//! owns the box, so the slot's removal IS the drop. A band-aid that delays only
//! the `dropped` flag (without delaying the slot removal) fails the
//! `arena().get(id).is_some()` half of the frame-N assertion; a band-aid that
//! delays the slot removal genuinely IS the deferral. There is no proxy here.
//!
//! # The gap (architectural_debt.md Entry 15 — deferred widget-drop unbuilt)
//!
//! Production reality at HEAD (re-derived on this tree):
//!   - `Runtime::remove_widget(&mut self, widget)` at
//!     `crates/openapp-widget/src/runtime.rs:6733` is the SOLE runtime removal
//!     entry point. Its body walks the subtree post-order and, at
//!     `runtime.rs:6817`, does `let _ = self.arena.remove(w);` —
//!     `WidgetArena::remove` (`arena.rs:1101`) returns the `Box<dyn Widget>`,
//!     and `let _ = …` DROPS that box SYNCHRONOUSLY inside the same
//!     `remove_widget` call. The widget's `Drop` impl therefore fires DURING
//!     the current frame, not at the start of the next one. No deferral, no
//!     queue.
//!   - `PaintCtx::queue_drop` does NOT exist:
//!     `grep -rn 'fn queue_drop\|queue_drop(' crates/*/src/` returns ZERO
//!     production hits at HEAD. `PaintCtx` (`paint.rs:61-124`) holds only a
//!     SHARED `&'a WidgetArena` (`paint.rs:86`) and exposes
//!     new / new_with_damage / with_window_id / widget_bounds / window_id /
//!     enter — no drop-recording API.
//!   - `Runtime::tick` (`runtime.rs:6526`) drains AccessKit ActionRequests
//!     (`:6566`) and platform events (`:6575`) at the top of the frame, but
//!     NEVER a drop-queue. The deferral wiring is entirely absent.
//!
//! # Why this test COMPILES today
//!
//! It deliberately does NOT reference the unbuilt `queue_drop` symbol (which is
//! absent and would not compile). It drives the canonical removal scenario
//! through public APIs that DO exist at HEAD — `Runtime::remove_widget` (the
//! removal trigger the migration must turn into a recorder) + `Runtime::tick`
//! (the per-frame pump the migration must teach to drain) — and observes the
//! TIMING of the drop via `Drop`-flag + `arena().get(id)`. Every referenced
//! symbol exists at HEAD; only the wiring (deferral) between them is missing.
//!
//! # Why this test FAILS today (RED) and turns GREEN on the wiring
//!
//! Scenario (drives the production path only):
//!   1. Build a `Runtime`, insert a `DropProbe` whose `Drop` flips a shared
//!      `Rc<Cell<bool>>`, set it as root, run one `tick` so it is fully
//!      mounted / laid out / painted.
//!   2. `assert!` it is alive: `dropped == false` AND `arena().get(id).is_some()`.
//!   3. Call `rt.remove_widget(id)` — the canonical removal trigger. Under the
//!      §12.8-note-12 contract the intent is RECORDED here but the `Drop` is
//!      DEFERRED to step 1 of the next frame.
//!   4. **Load-bearing RED assertions (frame N — same frame as the removal
//!      request):** the probe is STILL ALIVE —
//!      `assert!(!dropped.get())` AND `assert!(arena().get(id).is_some())`.
//!      Today both FIRE: `remove_widget`'s `let _ = self.arena.remove(w)`
//!      (`runtime.rs:6817`) removes the slot and drops the box in-call, so
//!      `dropped == true` and `arena().get(id) == None` already.
//!   5. Run frame N+1's `tick`.
//!   6. **Post-condition (frame N+1):** the deferred drop has now fired —
//!      `assert!(dropped.get())` AND `assert!(arena().get(id).is_none())`.
//!      This holds BOTH before and after the wiring (at HEAD it already dropped
//!      in frame N; post-wiring it drops here in frame N+1). The frame-N
//!      assertions in step 4 are what distinguish the two regimes.
//!
//! When the wiring lands (`drop_queue` + `remove_widget` records-and-defers +
//! a `tick` step-1 drain; the spec's paint-time `PaintCtx::queue_drop` pushes
//! into the SAME queue), `remove_widget` records the intent without firing
//! `Drop` → step 4 GREEN, and the next `tick` drains it → step 6 stays GREEN.
//!
//! # AP#18 revert-replay arm
//!
//! With the wiring landed (GREEN), revert `remove_widget` back to the immediate
//! body (`let _ = self.arena.remove(w)` synchronous, no `drop_queue` push) and
//! drop the `tick` drain step → the box drops in-call again → `dropped == true`
//! and `arena().get(id) == None` inside `remove_widget` → the frame-N
//! assertions FIRE → RED restored. Re-apply the record-and-defer + tick-drain →
//! the probe survives frame N and drops on frame N+1 → all four assertions hold
//! → GREEN.
//!
//! DO NOT "fix" this by deleting or `#[ignore]`-ing it — it is a TRACKED
//! intentional RED. It flips GREEN when the Phase 4.10 deferred-widget-drop
//! wiring lands.
//! Registry: docs/build/phase4.10/INDEX.md (Entry 15 — deferred widget-drop;
//! card P4.10.15).
//!
//! # Through-runtime mechanism witness (STAFF_GUIDE binding)
//!
//! This test drives the production `Runtime::remove_widget` + `Runtime::tick`
//! APIs and observes a genuine downstream state effect (the box's `Drop` and
//! the arena slot's presence). A direct `arena.remove(id)` call would bypass
//! the canonical `remove_widget` deferral seam entirely — that anti-pattern is
//! exactly what this witness avoids.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker (Runtime + remove_widget require the
//     registered thread for SignalScope + signal-runtime trampolines).
//     Canonical pattern copied verbatim from
//     crates/openapp-widget/tests/seam_gate_7_deferred_widget_drop.rs. ─────────

use openapp_test_worker::on_main;

// ─── MockPainter — local test painter; paint bodies are no-ops here. ──────────

use openapp_paint::test_support::mock::MockPainter;
// ─── DropProbe — leaf widget whose `Drop` impl is the observable. The shared
//     `Rc<Cell<bool>>` flips to `true` the instant the boxed widget is actually
//     dropped. The arena owns the `Box<dyn Widget>`; when the arena slot is
//     removed and the box dropped, this fires. ──────────────────────────────

struct DropProbe {
    dropped: Rc<Cell<bool>>,
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

impl Renderable for DropProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DropProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DropProbe"
    }
    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

// SEAM-TEST-TAXONOMY: cell=R2-INV10 (deferred-drop) x L8 (lifecycle); kind=red-witness;
// mechanism=canonical deferred widget-drop per ARCH §12.8 note 12 (docs/ARCHITECTURE.md:5419-5426)
// — remove_widget RECORDS intent during frame N (does NOT fire Drop / remove the arena slot
// synchronously), the next tick drains the drop-queue and fires Drop + removes the slot at the
// start of frame N+1; observed via (a) an instrumented DropProbe::drop flag AND (b)
// Runtime::arena().get(id) presence, both through the public Runtime::remove_widget +
// Runtime::tick APIs (queue_drop symbol intentionally not referenced — absent at HEAD).
#[test]
fn seam_p4_10_widget_drop_deferred_to_next_frame_not_fired_synchronously() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dropped: Rc<Cell<bool>> = Rc::new(Cell::new(false));

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            let (id, _h) = rt.arena_mut().insert(Box::new(DropProbe {
                dropped: dropped.clone(),
            }));
            rt.set_root(id);

            // Frame N: mount + lay out + paint the probe fully.
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter);

            // Pre-condition: the probe is alive after its mounting frame.
            assert!(
                !dropped.get(),
                "pre-condition: the probe must be alive after its mounting frame \
                 (Drop must not have fired during normal frame pumping)"
            );
            assert!(
                rt.arena().get(id).is_some(),
                "pre-condition: the probe must be present in the arena after its \
                 mounting frame"
            );

            // Drive the canonical removal trigger. Per runtime.rs:1475-1477,
            // `remove_widget` is THE canonical removal entry point (callers must
            // NOT call `WidgetArena::remove` directly). Under the canonical
            // §12.8-note-12 contract the intent is RECORDED here but the `Drop`
            // impl AND the arena-slot removal are DEFERRED to step 1 of the next
            // frame — neither may happen synchronously inside this call.
            rt.remove_widget(id);

            // ── Load-bearing RED assertions (the ship-gate), frame N. ──────────
            //
            // CANONICAL: the drop is deferred — the probe is STILL ALIVE at this
            // point, within the same frame that requested removal: its `Drop`
            // has not fired AND its arena slot is still present.
            //
            // HEAD: `remove_widget`'s `let _ = self.arena.remove(w)`
            // (runtime.rs:6817) removes the slot and drops the returned
            // `Box<dyn Widget>` synchronously, so `dropped` is ALREADY `true`
            // and `arena().get(id)` is ALREADY `None` here — BOTH assertions
            // FIRE (RED). The wiring (drop_queue + record-and-defer remove_widget
            // + tick step-1 drain, architectural_debt.md Entry 15 / card
            // P4.10.15) records the intent without firing `Drop` or removing the
            // slot, flipping both assertions GREEN.
            assert!(
                !dropped.get(),
                "ARCH §12.8 note 12 (deferred widget-drop, docs/ARCHITECTURE.md:5419-5426): \
                 the widget's Drop impl MUST NOT fire synchronously inside `remove_widget` — \
                 it is deferred to step 1 of the NEXT frame. HEAD ships the immediate \
                 `&mut self` path (runtime.rs:6817 `let _ = self.arena.remove(w)` drops the \
                 box in-call), so this is RED until the queue_drop / frame-N+1-drain wiring \
                 lands (architectural_debt.md Entry 15 / card P4.10.15)."
            );
            assert!(
                rt.arena().get(id).is_some(),
                "ARCH §12.8 note 12 (deferred widget-drop): the widget's arena slot MUST \
                 still be present in the SAME frame that requested removal — the slot is \
                 dropped at step 1 of the NEXT frame. HEAD removes the slot synchronously \
                 inside `remove_widget` (runtime.rs:6817), so `arena().get(id)` is already \
                 `None` here — RED until the deferred-drop wiring lands (Entry 15 / P4.10.15)."
            );

            // Frame N+1: the canonical drain step at the top of `tick` pops the
            // queued drop, removes the slot, and fires its `Drop`.
            let mut painter2 = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter2);

            // Post-condition: the deferred drop has now fired (frame N+1 step-1
            // drain). This stays GREEN both before and after the wiring: at HEAD
            // it already dropped (in frame N); post-wiring it drops here (frame
            // N+1). The frame-N assertions above distinguish the two regimes.
            assert!(
                dropped.get(),
                "after frame N+1's tick, the deferred widget drop MUST have fired \
                 (ARCH §12.8 note 12: step 1 of frame N+1 drains the queued drops \
                 and runs their Drop impls)"
            );
            assert!(
                rt.arena().get(id).is_none(),
                "after frame N+1's tick, the deferred widget's arena slot MUST be \
                 removed (ARCH §12.8 note 12: step 1 of frame N+1 drains the queued \
                 drops and removes the slots)"
            );
        });
    });
}
