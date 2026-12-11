// SEAM-GATE #14: Widget::mark_dirty canonical user-dirty routing —
// ARCH §12.3:4373-4376 — GREEN as of P4.10.16 (re-anchored to drive from
// inside paint() per card AC #3; see architectural_debt.md Entry 16).
//
//! Behavioral ship-gate for the `Widget::mark_dirty` incomplete-migration
//! seam.
//!
//! # The seam
//!
//! ARCH §12.3:4373-4376 specifies `Widget::mark_dirty(layout, paint,
//! accessibility)` as the CANONICAL entry point for non-signal mutations
//! to route a widget into the dirty pipeline. Per the method's own
//! rustdoc (`widget.rs:712-728`), the default impl is supposed to append
//! a `(self.__widget_id(), tag)` entry onto the SAME thread-local
//! pending-widget-dirty queue that signal writes use
//! (`openapp_signals::SignalRuntime`'s `PENDING_WIDGET_DIRTY`), which the
//! per-window runtime drains at the top of every frame via
//! [`openapp_widget::Runtime::drain_pending_signal_dirty`] →
//! `apply_pending_signal_dirty` → `WidgetArena::with_dirty_bits`.
//!
//! Pre-P4.10.16, production shipped a documented NO-OP body
//! (`let _ = (layout, paint, accessibility);`). P4.10.16 replaced it with
//! the canonical routing: recover this widget's id via
//! `SignalRuntime::current_widget_tracking()` (resolvable only from inside
//! a paint/layout body), enqueue `(id, tag)` onto `PENDING_WIDGET_DIRTY`,
//! and `mark_pending_paint()` when a paint is owed.
//!
//! The driving API (`Widget::mark_dirty`), the queue
//! (`SignalRuntime::PENDING_WIDGET_DIRTY` + `peek_pending_widget_dirty`),
//! the drain (`Runtime::drain_pending_signal_dirty`), and the sink (the
//! arena's per-widget [`openapp_widget::DirtyBits`] sidecar, observable
//! via [`openapp_widget::WidgetArena::dirty_bits_for`]) all exist; the
//! P4.10.16 wiring connects `mark_dirty` to the queue, so this test is now
//! GREEN.
//!
//! # P4.10.16 re-anchor (AC #3 — the greenable drive)
//!
//! The original drive called `arena().get(id).mark_dirty(...)`
//! OUT-OF-BAND, with an empty widget-tracking stack. The canonical
//! routing wired in P4.10.16 recovers the widget id from
//! `SignalRuntime::current_widget_tracking()`, which is `None` outside a
//! paint/layout body — a leaf widget genuinely has no out-of-band id
//! (ARCH: "widgets don't carry their own id" — `widget.rs:369`). An
//! out-of-band call is therefore STRUCTURALLY UN-GREENABLE by the
//! canonical mechanism. Per card P4.10.16 AC #3 (preferred option), this
//! gate is re-anchored to drive `mark_dirty` from INSIDE `paint()`,
//! matching the P4.10.16 witnesses
//! (`seam_p4_10_red_mark-dirty-canonical-routing.rs`).
//!
//! # Canonical scenario (the smallest end-to-end exercise)
//!
//! 1. Insert an ARMED leaf widget as root; run layout. The widget's
//!    `paint()` body calls `self.mark_dirty(layout=false, paint=true,
//!    accessibility=false)` exactly once (armed via a `Cell<bool>`).
//! 2. Run one paint pass — the measured pass. During `paint()` the
//!    runtime has pushed `(id, FieldTag::PaintOnly)` onto the
//!    widget-tracking stack, so the P4.10.16 routing recovers the id and
//!    enqueues `(id, PaintOnly)` onto `PENDING_WIDGET_DIRTY`. The
//!    end-of-frame `clear_all_dirty_bits` zeroes the arena bits AFTER the
//!    enqueue (a separate channel), so the queue entry survives.
//! 3. Drain the pending-widget-dirty queue
//!    (`Runtime::drain_pending_signal_dirty`) — the SAME drain the runtime
//!    runs at the top of every frame, and the same one the signal-write
//!    boundary test
//!    (`dirty_paint_only_signal_write_doesnt_mark_layout`) uses.
//! 4. ASSERT the runtime now sees the widget `paint_dirty` (and ONLY
//!    paint — `paint=true` is a `PaintOnly`-equivalent flag, NOT the
//!    LayoutAffecting three-bit cascade).
//!
//! # Status (post-P4.10.16: GREEN)
//!
//! Pre-P4.10.16, `mark_dirty` was a no-op and this gate was RED. P4.10.16
//! wires the body to enqueue `(current_widget_id, FieldTag::PaintOnly)`
//! for `paint=true`, so the drain flips the bit and this gate is GREEN.
//! AP#18 revert-replay: reverting the wiring (restoring the
//! `let _ = (layout, paint, accessibility);` no-op) turns it RED again.
//!
//! # Harness reuse
//!
//! Reuses the singleton-main-thread-worker + `SignalScope` pattern and
//! the `Runtime::new` / `arena_mut().insert` / `set_root` / `layout` /
//! `paint(&mut MockPainter)` / `drain_pending_signal_dirty` /
//! `arena().dirty_bits_for(id)` driving shape verbatim from
//! `crates/openapp-widget/tests/dirty_paint_only_signal_write_doesnt_mark_layout.rs`
//! (the sibling P3.7 boundary test). The widget is reached through the
//! canonical public `&dyn Widget` surface (`WidgetArena::get`) using the
//! `WidgetId` returned by `insert`, so the test never invents
//! infrastructure that does not exist.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The signal runtime is `!Send`; every test body runs on a single
// dedicated main thread. Pattern lifted verbatim from the sibling
// `dirty_paint_only_signal_write_doesnt_mark_layout` boundary test.

use openapp_test_worker::on_main;

// ── Fixture: a leaf widget that calls `self.mark_dirty(paint=true)`
//    FROM INSIDE its own `paint()` body. ───────────────────────────────
//
// **P4.10.16 re-anchor (AC #3).** The original drive reached
// `mark_dirty` OUT-OF-BAND via `arena().get(id).mark_dirty(...)`, with
// an EMPTY widget-tracking stack. The canonical routing wired in
// P4.10.16 recovers this widget's id from
// `SignalRuntime::current_widget_tracking()` — which is `None` outside a
// paint/layout body (widgets do not carry their own id; the default
// `__bind_widget_id` stores nothing — `widget.rs:369`). An out-of-band
// call is therefore STRUCTURALLY UN-GREENABLE by the canonical mechanism
// (no id to route). This gate is re-anchored to drive `mark_dirty` from
// INSIDE `paint()`, matching the P4.10.16 witnesses
// (`seam_p4_10_red_mark-dirty-canonical-routing.rs`): during `paint()`
// the runtime has pushed `(id, FieldTag::PaintOnly)` onto the tracking
// stack, so `current_widget_tracking()` resolves this widget's id and the
// routing fires.
//
// The widget reads no signals, so its ONLY route into the dirty pipeline
// is the explicit `Widget::mark_dirty` call inside `paint()` — exactly
// the seam under test. A `Cell<bool>` arms the call for exactly ONE paint
// pass so the warmup paint (which converges layout + clears the
// insert-time all-dirty baseline) does NOT itself fire mark_dirty.

struct MarkDirtyLeaf {
    repaint: std::cell::RefCell<Option<openapp_widget::RepaintHandle>>,
    /// `true` arms the `mark_dirty` call on the NEXT paint pass; the
    /// widget self-disarms after firing so only one pass triggers it.
    arm: std::cell::Cell<bool>,
}

impl Renderable for MarkDirtyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Fire the canonical user-dirty call from inside the paint body,
        // exactly once. `paint=true` is the PaintOnly-equivalent flag
        // (NOT the LayoutAffecting three-bit cascade). At this point the
        // runtime's `paint_subtree` push site has installed this widget's
        // `(id, PaintOnly)` on the tracking stack, so the P4.10.16 wiring
        // recovers the id — the greenable route.
        if self.arm.replace(false) {
            self.repaint
                .borrow()
                .as_ref()
                .expect("mounted repaint")
                .paint();
        }
    }
}

impl Widget for MarkDirtyLeaf {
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

/// SEAM-GATE #14 — `Widget::mark_dirty(paint=true)` on a registered
/// widget must route into the dirty pipeline so the runtime sees the
/// widget `paint_dirty` after the next pending-dirty drain.
///
/// P4.10.16 re-anchor (AC #3): `mark_dirty` is driven from INSIDE
/// `paint()` (the only context in which `current_widget_tracking()`
/// resolves a leaf's id). Pre-P4.10.16 the body was a no-op and this gate
/// was RED; P4.10.16 wires the body to enqueue
/// `(current_widget_id, FieldTag::PaintOnly)` for `paint=true`, so the
/// drain flips the bit and this gate is GREEN. AP#18 revert-replay:
/// reverting the wiring turns it RED again.
#[test]
fn seam_gate_14_mark_dirty_paint_routes_into_runtime_dirty_pipeline() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Setup: register an ARMED leaf widget as root. ──────────
            // Armed: the FIRST paint is the measured pass that fires
            // `self.mark_dirty(paint=true)` from inside the body. The
            // insert-time all-dirty bits ARE cleared by this paint's
            // end-of-frame `clear_all_dirty_bits`, which runs AFTER the
            // body's mark_dirty enqueues onto the (separate)
            // PENDING_WIDGET_DIRTY queue — so the queue entry survives to
            // the post-paint drain.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(14).unwrap()));
            let armed = MarkDirtyLeaf {
                repaint: std::cell::RefCell::new(None),
                arm: std::cell::Cell::new(true),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(armed));
            runtime.set_root(id);

            // Sanity: the widget is reachable through the canonical
            // public `&dyn Widget` surface (registration worked).
            assert!(
                runtime.arena().get(id).is_some(),
                "test setup: registered widget must be reachable via arena().get",
            );

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // ── Measured pass: paint runs the armed widget's body, which
            //    calls `self.mark_dirty(paint=true)` from INSIDE paint().
            //    The runtime's paint-subtree push site has installed
            //    `(id, PaintOnly)` on the tracking stack, so the P4.10.16
            //    routing recovers the id and enqueues onto
            //    PENDING_WIDGET_DIRTY. End-of-frame `clear_all_dirty_bits`
            //    then zeroes the arena bits AFTER the enqueue (separate
            //    channel), so the queue entry survives. ──────────────────
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Baseline sanity: immediately post-paint (before the drain)
            // the arena bits are CLEAN — the end-of-frame clear ran. This
            // proves the assertions below observe the DRAIN's effect, not
            // a stale insert-time bit.
            let baseline = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");
            assert!(
                !baseline.layout_dirty()
                    && !baseline.paint_dirty()
                    && !baseline.accessibility_dirty(),
                "baseline: end-of-frame clear must zero all three bits \
                 (got layout={} paint={} a11y={})",
                baseline.layout_dirty(),
                baseline.paint_dirty(),
                baseline.accessibility_dirty(),
            );

            // ── Drain the pending-widget-dirty queue — the SAME drain the
            //    runtime runs at the top of every frame, and the same one
            //    the signal-write boundary test uses. ────────────────────
            runtime.drain_pending_signal_dirty();

            // ── Load-bearing assertions ────────────────────────────────
            let bits = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a DirtyBits sidecar entry");

            // #1 — paint_dirty MUST be true. This is the seam's wired
            //      behavior (P4.10.16). `mark_dirty(paint=true)` fired from
            //      inside paint() recovers this widget's id via
            //      `current_widget_tracking()` and enqueues
            //      `(id, PaintOnly)`; the drain flips the bit.
            assert!(
                bits.paint_dirty(),
                "SEAM-GATE #14 (ARCH §12.3:4373-4376): \
                 `Widget::mark_dirty(paint=true)` called from inside a \
                 paint() body MUST route this widget into the dirty pipeline \
                 so the runtime sees the widget paint_dirty after the next \
                 drain. P4.10.16 wires the body to enqueue \
                 `(current_widget_id, FieldTag::PaintOnly)` onto \
                 SignalRuntime's PENDING_WIDGET_DIRTY queue; reverting that \
                 wiring (restoring the no-op) re-REDs this gate (AP#18).",
            );

            // #2 — layout_dirty MUST be FALSE. `paint=true` is the
            //      PaintOnly-equivalent flag; per ARCH §12.3:4378-4382 the
            //      three bits are independent — a paint-only user-dirty
            //      MUST NOT cascade to layout. (Guards against a future
            //      "route everything as LayoutAffecting" over-fix.)
            assert!(
                !bits.layout_dirty(),
                "SEAM-GATE #14: mark_dirty(layout=false, paint=true) MUST \
                 NOT flip layout_dirty (ARCH §12.3:4378-4382 — the three \
                 dirty bits are independent). A paint-only user-dirty that \
                 cascades to layout defeats the perf optimization.",
            );

            // #3 — accessibility_dirty MUST be FALSE for a paint-only
            //      user-dirty (only the layout flag's LayoutAffecting
            //      cascade flips the AT bit).
            assert!(
                !bits.accessibility_dirty(),
                "SEAM-GATE #14: mark_dirty(accessibility=false) MUST NOT \
                 flip accessibility_dirty (ARCH §12.3:4378-4382).",
            );
        });
    });
}
