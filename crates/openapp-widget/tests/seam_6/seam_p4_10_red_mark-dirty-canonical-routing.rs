//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED WITNESS — Phase 4.10 Entry 16
//! (Widget::mark_dirty canonical user-dirty routing)
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.10 card P4.10.16** wires
//! `Widget::mark_dirty`'s default body to the canonical pending-widget-
//! dirty / repaint pipeline. This file is a runtime-assertion RED (it
//! COMPILES; both tests panic on a load-bearing assertion), NOT a build
//! or setup failure.
//!
//! ── On-disk gap (re-derived on this tree, HEAD 4d2319c) ──────────────
//!
//! `crates/openapp-widget/src/widget.rs:765-785` — the
//! `Widget::mark_dirty(layout, paint, accessibility)` default body is a
//! documented NO-OP:
//!
//! ```ignore
//! fn mark_dirty(&self, layout: bool, paint: bool, accessibility: bool) {
//!     let _ = (layout, paint, accessibility);
//!     // P3.7 default impl — ... the body's routing-via-pending-queue
//!     // mechanism lands in P3.7b ...
//! }
//! ```
//!
//! ZERO production callers of the three-bool signature exist; the
//! canonical routing the rustdoc (`widget.rs:740-756`) promises —
//! "append a `(self.__widget_id(), tag)` entry to a thread-local
//! pending-user-dirty queue that the per-window runtime drains" — is
//! entirely unwired. The one live repaint route is a `Signal::set`
//! (which feeds BOTH `SignalRuntime::has_pending()` via `dirty_signals`
//! AND `PENDING_WIDGET_DIRTY` via `propagate_signal_write_to_widget_dirty`
//! — see `signal.rs:257-295`). `mark_dirty` reaches NEITHER channel.
//!
//! ── Why RED (the spec-mandated downstream effect is absent) ──────────
//!
//! ARCH §12.3:4373-4376 makes `Widget::mark_dirty` the CANONICAL entry
//! point for a non-signal mutation (e.g. a custom canvas widget that
//! animates from a tick callback) to route itself into the dirty /
//! repaint pipeline. The genuine spec-mandated effect of
//! `mark_dirty(paint=true)` is twofold and is asserted via REAL
//! observables, never a return-value / trace / NextWake proxy:
//!
//!   T1 (`has_pending`)  — a paint is now OWED on the framework's OWN
//!                          one-state pending-work channel, observable on
//!                          `openapp_signals::SignalRuntime::has_pending()`
//!                          (the SAME channel `WidgetApp::about_to_wait`
//!                          consults — see SA95 signal-only repaint
//!                          doctrine, `ap15_repaint_trigger_production_path_audit`).
//!   T2 (arena bits)     — THIS widget's per-widget `paint_dirty` bit
//!                          flips after the runtime's next pending-dirty
//!                          drain, observable on
//!                          `WidgetArena::dirty_bits_for(id).paint_dirty()`
//!                          (the real damage-set input the renderer walks).
//!
//! Today `mark_dirty` enqueues nothing and flags nothing, so both
//! observables stay at their clean baseline: T1's `has_pending()` reads
//! `false`, T2's `paint_dirty()` reads `false`. Both assertions panic →
//! RED-for-the-right-reason.
//!
//! ── Production-drive seam (the greenable route — Phase-4.8 lesson) ───
//!
//! CRITICAL: `mark_dirty(&self, ...)` is called FROM INSIDE the widget's
//! `paint()` body, NOT from outside via `arena().get(id).mark_dirty()`.
//! This is the load-bearing difference from the pre-existing
//! `seam_gate_14_mark_dirty_user_routing` witness. Widgets do NOT carry
//! their own `WidgetId` (ARCH: "widgets don't carry their own id; only
//! the arena owns that mapping" — `widget.rs:369`); a leaf widget's
//! default `__bind_widget_id` is a no-op and stores nothing. So the
//! rustdoc's `self.__widget_id()` cannot resolve for a leaf called
//! out-of-band — the seam_gate_14 drive is STRUCTURALLY UN-GREENABLE by
//! the documented mechanism. The runtime DOES, however, push
//! `(id, FieldTag)` onto the widget-tracking stack at the top of
//! `paint_subtree` / `layout_subtree` (`runtime.rs:7106`, `:7534`), so
//! INSIDE a paint/layout body `SignalRuntime::current_widget_tracking()`
//! returns this widget's `(id, tag)`. That is the reachable id source the
//! Phase-4.10 wiring uses; driving `mark_dirty` from inside `paint()`
//! exercises the route that the planned wiring can actually green.
//!
//! ── AP#18 revert-replay arm ──────────────────────────────────────────
//!
//! When P4.10.16 wires the body, REVERTING the wiring (restoring the
//! `let _ = (layout, paint, accessibility);` no-op) MUST turn both tests
//! RED again. Neither test asserts a structural-absence / source-grep
//! proxy; each panics iff the live `mark_dirty` body fails to route the
//! genuine effect. A band-aid that flips `has_pending()` globally without
//! routing THIS widget's entry greens T1 but NOT T2 (T2 pins the
//! per-widget `paint_dirty` bit by id); a band-aid that flips the bit
//! without owing a paint greens T2 but NOT T1. Both must pass on genuine
//! wiring.
//!
//! ── DO NOT delete / DO NOT #[ignore] ─────────────────────────────────
//!
//! This is an intentional pre-wiring RED gate. It is un-`#[ignore]`'d by
//! design so CI surfaces it as the live ship-gate for Entry 16. Do not
//! silence it; it greens ONLY when the canonical routing lands.
//!
//! ── Registry ─────────────────────────────────────────────────────────
//!
//! Phase 4.10 card index: `docs/build/phase4.10/INDEX.md`
//! Card: `docs/build/phase4.10/p4-10-16-mark-dirty-canonical-routing.md`
//! Debt: `docs/architectural_debt.md` Entry 16 (~:1390).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────
//
// Pattern lifted verbatim from the sibling P3.7 boundary tests
// (`dirty_paint_only_signal_write_doesnt_mark_layout`,
// `ap15_repaint_trigger_production_path_audit`): cargo spawns a fresh
// thread per test; routing every body through ONE worker satisfies the
// process-global single-thread contract.

use openapp_test_worker::on_main;

// ── Fixture: a leaf widget that calls `self.mark_dirty(paint=true)`
//    FROM INSIDE its own `paint()` body. ────────────────────────────────
//
// The widget reads NO signals, so it has no auto-tracked dirty edge; the
// ONLY route into the dirty / repaint pipeline is the explicit
// `mark_dirty` call inside `paint()` — exactly the seam under test. A
// `Cell<bool>` arms the call for exactly ONE paint pass so the warmup
// paint (which converges layout + clears the insert-time all-dirty
// baseline) does NOT itself fire mark_dirty.
//
// `mark_dirty` is reached as `Widget::mark_dirty` through the concrete
// `&self` (the default trait method). During `paint()` the runtime has
// pushed `(id, FieldTag::PaintOnly)` onto the widget-tracking stack, so
// the wiring's `SignalRuntime::current_widget_tracking()` resolves THIS
// widget's id — the greenable route.
struct MarkDirtyInPaint {
    repaint: std::cell::RefCell<Option<openapp_widget::RepaintHandle>>,
    /// `true` arms the `mark_dirty` call on the NEXT paint pass; the
    /// widget self-disarms after firing so only one pass triggers it.
    arm: std::cell::Cell<bool>,
}

impl Renderable for MarkDirtyInPaint {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Fire the canonical user-dirty call from inside the paint body,
        // exactly once. `paint=true` is the PaintOnly-equivalent flag
        // (NOT the LayoutAffecting three-bit cascade). At this point the
        // runtime's `paint_subtree` push site has installed this
        // widget's `(id, PaintOnly)` on the tracking stack, so the
        // planned wiring can recover the id.
        if self.arm.replace(false) {
            self.repaint
                .borrow()
                .as_ref()
                .expect("mounted repaint")
                .paint();
        }
    }
}

impl Widget for MarkDirtyInPaint {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.repaint.borrow_mut() = Some(mount.repaint_handle());
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ═══════════════════════════════════════════════════════════════════════
// T1 — `mark_dirty(paint=true)` from inside paint() OWES a paint on the
//      framework's one-state pending-work channel
//      (`SignalRuntime::has_pending()`).
//
// Band-aid-immune: asserts `has_pending()` (the dirty-work channel the
// orchestrator's `about_to_wait` keys on — SA95), NOT `NextWake::Soon`
// (which any global wake band-aid could green) and NOT a return value.
//
// RED today: `mark_dirty` is a no-op → no paint is owed → after a
// `flush()` baseline, the mark_dirty-firing paint leaves `has_pending()`
// false. GREEN when the wiring marks a paint owed (e.g. via
// `SignalRuntime::mark_pending_paint()`) for the paint flag.
// ═══════════════════════════════════════════════════════════════════════
#[test]
fn t1_mark_dirty_paint_owes_paint_on_has_pending_channel() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Root an ARMED widget. The measured paint runs its body, which
            // calls `self.mark_dirty(paint=true)` exactly once.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(410).unwrap()));
            let armed = MarkDirtyInPaint {
                repaint: std::cell::RefCell::new(None),
                arm: std::cell::Cell::new(true),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(armed));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Drain the framework's pending-work channel so the measured
            // paint's wake is isolated (mirrors the be40071 / T6 witnesses).
            // The widget reads NO signals, so nothing in setup feeds the
            // `has_pending()` channel; after this flush the baseline is
            // clean and ONLY the mark_dirty call can re-arm it.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "[T1 precondition] expected no pending work after layout + \
                 flush; got has_pending=true. The fixture reads no signals — \
                 re-audit setup."
            );

            // THE MEASURED PASS: paint runs the armed widget's body, which
            // calls `self.mark_dirty(paint=true)`. `runtime.paint` does NOT
            // call `SignalRuntime::flush()`, so a paint owed by the wiring
            // survives to this assertion. The end-of-frame `clear_all_dirty_bits`
            // touches the per-widget ARENA bits, NOT the signals graph's
            // `pending_paint` / `dirty_signals` that `has_pending()` reads —
            // a separate channel — so it cannot mask the owed paint.
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            let owes_paint = SignalRuntime::has_pending();
            eprintln!("[T1] post-mark_dirty SignalRuntime::has_pending() = {owes_paint}");

            assert!(
                owes_paint,
                "[T1] Entry 16 (ARCH §12.3:4373-4376): \
                 `Widget::mark_dirty(paint=true)` called from inside a \
                 paint() body MUST owe a paint on the framework's one-state \
                 pending-work channel (`SignalRuntime::has_pending()`), the \
                 SAME channel `WidgetApp::about_to_wait` consults (SA95). \
                 RED until P4.10.16 wires the body — the production body at \
                 widget.rs:765-785 is a documented no-op \
                 (`let _ = (layout, paint, accessibility);`) that owes no \
                 paint and reaches neither `dirty_signals` nor `pending_paint`."
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
// T2 — `mark_dirty(paint=true)` from inside paint() routes THIS widget's
//      per-widget `paint_dirty` bit through the canonical pending-dirty
//      drain (and ONLY paint — not layout, not a11y).
//
// Band-aid-immune: asserts the real arena `DirtyBits` for THIS widget id
// (the damage-set input the renderer walks), reached via the canonical
// `WidgetArena::dirty_bits_for`. A global wake band-aid that does not
// route the per-widget entry cannot green this.
//
// RED today: `mark_dirty` enqueues nothing onto `PENDING_WIDGET_DIRTY`,
// so the post-paint drain has no entry to apply and `paint_dirty()` stays
// false. GREEN when the wiring enqueues `(current_widget_id, PaintOnly)`.
// ═══════════════════════════════════════════════════════════════════════
#[test]
fn t2_mark_dirty_paint_routes_widget_paint_bit_through_drain() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(411).unwrap()));
            // Construct ARMED: the FIRST paint is the measured pass. We do
            // NOT warm up separately because we explicitly drain + re-check
            // after the paint; the insert-time all-dirty bits ARE cleared
            // by this paint's end-of-frame `clear_all_dirty_bits`, which
            // runs AFTER the widget body's mark_dirty enqueues onto the
            // (separate) PENDING_WIDGET_DIRTY queue. The post-paint drain
            // then applies the enqueued entry to the freshly-cleared bits.
            let armed = MarkDirtyInPaint {
                repaint: std::cell::RefCell::new(None),
                arm: std::cell::Cell::new(true),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(armed));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Measured pass: the widget body fires `self.mark_dirty(paint=true)`.
            // End-of-frame clear zeroes the per-widget arena bits AFTER the
            // enqueue (the enqueue targets PENDING_WIDGET_DIRTY, not the
            // arena bits), so the queue entry survives.
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Baseline check: immediately post-paint (before the drain) the
            // arena bits are CLEAN — the end-of-frame clear ran. This
            // proves the assertion below observes the DRAIN's effect, not a
            // stale insert-time bit.
            let pre_drain = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");
            assert!(
                !pre_drain.paint_dirty()
                    && !pre_drain.layout_dirty()
                    && !pre_drain.accessibility_dirty(),
                "[T2 baseline] end-of-frame clear must zero all three bits \
                 before the drain (got layout={} paint={} a11y={}). If this \
                 fails, the test cannot distinguish the drain's effect from \
                 a stale insert-time bit.",
                pre_drain.layout_dirty(),
                pre_drain.paint_dirty(),
                pre_drain.accessibility_dirty(),
            );

            // Drain the pending-widget-dirty queue — the SAME drain the
            // runtime runs at the top of every frame.
            runtime.drain_pending_signal_dirty();

            let bits = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");

            // #1 — paint_dirty MUST be true: the wired effect of a
            //      paint-flag user-dirty.
            assert!(
                bits.paint_dirty(),
                "[T2] Entry 16 (ARCH §12.3:4373-4376): \
                 `Widget::mark_dirty(paint=true)` from inside paint() MUST \
                 route THIS widget into the dirty pipeline so the runtime \
                 sees its paint_dirty bit after the next drain. RED until \
                 P4.10.16 wires the body to enqueue \
                 `(current_widget_id, FieldTag::PaintOnly)` onto \
                 SignalRuntime's PENDING_WIDGET_DIRTY queue. The production \
                 body at widget.rs:765-785 is a documented no-op."
            );

            // #2 — layout_dirty MUST be FALSE: paint=true is PaintOnly-
            //      equivalent; the three bits are independent
            //      (ARCH §12.3:4378-4382). Guards against a "route
            //      everything as LayoutAffecting" over-fix.
            assert!(
                !bits.layout_dirty(),
                "[T2] mark_dirty(layout=false, paint=true) MUST NOT flip \
                 layout_dirty (ARCH §12.3:4378-4382 — the three dirty bits \
                 are independent)."
            );

            // #3 — accessibility_dirty MUST be FALSE for a paint-only
            //      user-dirty.
            assert!(
                !bits.accessibility_dirty(),
                "[T2] mark_dirty(accessibility=false) MUST NOT flip \
                 accessibility_dirty (ARCH §12.3:4378-4382)."
            );
        });
    });
}
