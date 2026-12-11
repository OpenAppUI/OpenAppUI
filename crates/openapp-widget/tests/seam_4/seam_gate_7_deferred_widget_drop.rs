// SEAM-GATE #7: Deferred widget-drop (queue_drop / drain frame N+1) — ARCH §12.8 note 12 — RED until migration (architectural_debt.md Entry 15).
//
//! # What this gate pins (the canonical wiring that is UNWIRED at HEAD)
//!
//! ARCHITECTURE.md §12.8 note 12 (lines 5194-5201) specifies the
//! **deferred widget-drop** contract verbatim:
//!
//! ```text
//! 12. Slotmap drop-handler timing (§12.3, §12.6): widget drops are
//!     *deferred to step 1 of the next frame*. During step 8 (paint,
//!     `&self`), `ctx.queue_drop(widget_id)` records the intent but does
//!     not execute the `Drop` impl. Step 1 of frame N+1 drains the
//!     queued drops, fires their `Drop` impls ... and only then
//!     dispatches new events. This preserves the `&self` invariant in
//!     steps 6–9 without losing drop ordering.
//! ```
//!
//! Production reality at HEAD (architectural_debt.md Entry 15):
//!   - `Runtime::remove_widget(&mut self, widget)` at
//!     `crates/openapp-widget/src/runtime.rs:6559` is the canonical
//!     removal entry point. Its body does `let _ = self.arena.remove(w);`
//!     at runtime.rs:6643 — `WidgetArena::remove` returns the
//!     `Box<dyn Widget>` (arena.rs:934), and `let _ = ...` drops that box
//!     *synchronously inside the same `remove_widget` call*. The widget's
//!     `Drop` impl therefore fires **during the current frame**, not at
//!     the start of the next one.
//!   - `PaintCtx::queue_drop` does NOT exist (zero production hits); the
//!     `tick` step-1 drain step (runtime.rs:6427) drains platform events
//!     but never a drop-queue. The deferral wiring is entirely absent.
//!
//! # Why this gate COMPILES today
//!
//! It deliberately does NOT reference the unbuilt `queue_drop` symbol
//! (which is absent and would not compile). It drives the canonical
//! removal scenario through the public APIs that DO exist today —
//! [`Runtime::remove_widget`] (the removal trigger) and [`Runtime::tick`]
//! (the per-frame pump that the migration must teach to drain the queue)
//! — and observes the *timing* of the widget's `Drop` via an
//! instrumented fixture. Every referenced symbol exists at HEAD; only the
//! wiring (deferral) between them is missing.
//!
//! # Why this gate FAILS today (RED) and turns GREEN on migration
//!
//! Scenario:
//!   1. Build a `Runtime`, insert a `DropProbe` widget whose `Drop` impl
//!      flips a shared `Rc<Cell<bool>>` "dropped" flag, set it as root,
//!      run one `tick` so it is fully mounted/laid-out.
//!   2. Call `rt.remove_widget(id)` — the canonical removal entry point.
//!   3. ASSERT the probe has NOT dropped yet (canonical: the drop is
//!      *deferred* to the next frame). **This is the RED assertion** —
//!      today `remove_widget` drops the box synchronously, so the flag is
//!      already `true` and this assertion fires.
//!   4. Run the next frame's `tick`.
//!   5. ASSERT the probe HAS dropped now (canonical: frame N+1 step 1
//!      drains the queued drop and fires `Drop`).
//!
//! When the migration lands `drop_queue` + `PaintCtx::queue_drop` + the
//! `tick` step-1 drain (architectural_debt.md Entry 15 suggested
//! migration (a)), `remove_widget` (or the canonical paint-time
//! `queue_drop`) records the intent without firing `Drop`, and the next
//! `tick` drains it — flipping step 3 GREEN while keeping step 5 GREEN.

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
//     crates/openapp-widget/tests/misc_6/file_drop_dispatch.rs. ──────────────────────

use openapp_test_worker::on_main;

// ─── MockPainter — local test painter (copied verbatim from
//     file_drop_dispatch.rs); paint bodies are no-ops here. ─────────────────

use openapp_paint::test_support::mock::MockPainter;
// ─── DropProbe — leaf widget whose `Drop` impl is the observable. The
//     shared `Rc<Cell<bool>>` flips to `true` the instant the boxed
//     widget is actually dropped. The arena owns the `Box<dyn Widget>`;
//     when the arena's slot is removed and the box dropped, this fires. ───────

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

// SEAM-TEST-TAXONOMY: cell=R2-INV10 (deferred-drop) x L8 (lifecycle); kind=migration-ship-gate; mechanism=canonical deferred widget-drop per ARCH §12.8 note 12 — remove_widget records intent during frame N (does NOT fire Drop synchronously), the next tick drains the drop-queue and fires Drop at the start of frame N+1; observed via an instrumented DropProbe::drop flag through the public Runtime::remove_widget + Runtime::tick APIs (queue_drop symbol intentionally not referenced — absent at HEAD)
#[test]
fn seam_gate_7_widget_drop_deferred_to_next_frame_not_fired_synchronously() {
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
            assert!(
                !dropped.get(),
                "pre-condition: the probe must be alive after its mounting frame \
                 (Drop must not have fired during normal frame pumping)"
            );

            // Drive the canonical removal trigger. Per ARCH §4.3:738 /
            // runtime.rs rustdoc, `remove_widget` is THE canonical removal
            // entry point. Under the canonical §12.8-note-12 contract the
            // intent is RECORDED here but the `Drop` impl is DEFERRED to
            // step 1 of the next frame — it must NOT fire synchronously
            // inside this call.
            rt.remove_widget(id);

            // ── Load-bearing RED assertion (the ship-gate). ────────────────
            //
            // CANONICAL: the drop is deferred — the probe is still alive at
            // this point, within the same frame that requested removal.
            //
            // HEAD: `remove_widget`'s `let _ = self.arena.remove(w)`
            // (runtime.rs:6643) drops the returned `Box<dyn Widget>`
            // synchronously, so `dropped` is ALREADY `true` here and this
            // assertion FIRES (RED). The migration (drop_queue +
            // PaintCtx::queue_drop + tick step-1 drain, architectural_debt.md
            // Entry 15) records the intent without firing `Drop`, flipping
            // this assertion GREEN.
            assert!(
                !dropped.get(),
                "ARCH §12.8 note 12 (deferred widget-drop): the widget's Drop \
                 impl MUST NOT fire synchronously inside `remove_widget` — it is \
                 deferred to step 1 of the NEXT frame. HEAD ships the immediate \
                 `&mut self` path (runtime.rs:6643 `let _ = self.arena.remove(w)` \
                 drops the box in-call), so this is RED until the queue_drop / \
                 frame-N+1-drain migration lands (architectural_debt.md Entry 15)."
            );

            // Frame N+1: the canonical drain step at the top of `tick`
            // pops the queued drop and fires its `Drop`.
            let mut painter2 = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter2);

            // Post-condition: the deferred drop has now fired (frame N+1
            // step-1 drain). This stays GREEN both before and after the
            // migration: at HEAD it already dropped (in frame N); post-
            // migration it drops here (frame N+1). The RED assertion above
            // is what distinguishes the two regimes.
            assert!(
                dropped.get(),
                "after frame N+1's tick, the deferred widget drop MUST have fired \
                 (ARCH §12.8 note 12: step 1 of frame N+1 drains the queued drops \
                 and runs their Drop impls)"
            );
        });
    });
}
