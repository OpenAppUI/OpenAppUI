//! P3.7 PLAN §8.4 Test #1 —
//! `dirty_paint_only_signal_write_doesnt_mark_layout`.
//!
//! **Producer:** [`openapp_signals::Signal::set`] for a signal that
//! the widget has subscribed to ONLY through its `paint()` body
//! (single `FieldTag::PaintOnly` edge in the bidirectional widget
//! subscription index). After [`openapp_widget::Runtime::flush_signals`]
//! drains the pending widget-dirty queue, the widget's
//! [`openapp_widget::DirtyBits`] sidecar entry holds the resulting
//! bit flips.
//!
//! **Consumer:** [`openapp_widget::WidgetArena::dirty_bits_for`] —
//! the per-widget snapshot accessor — returns a [`DirtyBits`] clone
//! whose individual bit accessors expose the post-write state.
//!
//! # Load-bearing assertions
//!
//! 1. `paint_dirty == true` on the target widget.
//! 2. `layout_dirty == false` on the target widget (this is the
//!    test's name-defining assertion — PaintOnly writes do NOT
//!    cascade to layout).
//! 3. `accessibility_dirty == false` on the target widget (PaintOnly
//!    writes do NOT flip the AT-bit).
//!
//! # Mutation-resistance pin (S13)
//!
//! Revert the `FieldTag::PaintOnly => bits.mark_paint()` arm in
//! [`openapp_widget::Runtime::apply_pending_signal_dirty`] to
//! `bits.mark_layout()` (the "treat every signal write as
//! LayoutAffecting" regression). Assertion #2 FAILS because the
//! widget's `layout_dirty` becomes `true`.
//!
//! Per ARCH §12.3:4378-4382 the three bits are independent; treating
//! PaintOnly as "set everything" defeats the perf optimization at
//! every scale.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Fixture: a widget that reads its color signal from `paint()` only
// (NOT from `layout()`). The PaintOnly edge is registered when
// `paint_subtree` pushes (id, FieldTag::PaintOnly) and the widget's
// paint body calls `color.get()`.

struct PaintOnlyReader {
    color: Signal<u32>,
}

impl Renderable for PaintOnlyReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The act of reading `color` here registers a `(id, color_key,
        // PaintOnly)` edge in the widget-side subscription index.
        let _ = self.color.get();
    }
}

impl Widget for PaintOnlyReader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn dirty_paint_only_signal_write_doesnt_mark_layout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Allocate the PaintOnly-tagged signal and the widget.
            let color = Signal::new(0xff_00_00_ffu32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = PaintOnlyReader {
                color: color.clone(),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            // Drive one layout + paint cycle so the widget-tracking
            // stack registers the `(id, color_key, PaintOnly)` edge
            // and the initial DirtyBits get cleared at end-of-paint.
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Sanity: the widget should have exactly one edge (PaintOnly).
            assert_eq!(
                SignalRuntime::widget_subscription_count(id),
                1,
                "test setup: PaintOnly edge must register from paint()",
            );

            // Verify post-paint dirty state is CLEAN — the
            // end-of-frame clear ran after paint completed.
            let post_paint_bits = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a sidecar entry");
            assert!(
                !post_paint_bits.layout_dirty()
                    && !post_paint_bits.paint_dirty()
                    && !post_paint_bits.accessibility_dirty(),
                "P3.7 invariant: end-of-frame clear must zero all three bits \
                 (got layout={} paint={} a11y={})",
                post_paint_bits.layout_dirty(),
                post_paint_bits.paint_dirty(),
                post_paint_bits.accessibility_dirty(),
            );

            // Write the PaintOnly signal. Per ARCH §12.3:4419-4420,
            // a PaintOnly write flips paint_dirty ONLY — NOT
            // layout_dirty, NOT accessibility_dirty. The propagation
            // walk in `Signal::set` enqueues a `(id, PaintOnly)`
            // entry in the pending dirty queue; `apply_pending_signal_dirty`
            // (invoked via `flush_signals` below) drains and applies it.
            //
            // Look up the runtime's color via field access (we
            // moved the signal into the widget, but `Signal<T>` is
            // Copy — the original handle remains valid).
            color.set(0x00_ff_00_ffu32);

            // Drain the pending dirty entries into the arena's
            // DirtyBits sidecar. flush_signals calls the drain
            // shortcut internally.
            let _ = runtime.flush_signals();

            // ── Load-bearing assertions ────────────────────────────
            let bits = runtime
                .arena()
                .dirty_bits_for(id)
                .expect("widget must have a sidecar entry");

            // #1 — paint_dirty MUST be true (the write registered).
            assert!(
                bits.paint_dirty(),
                "P3.7 PLAN §8.4 #1: PaintOnly signal write must flip paint_dirty. \
                 Mutation-resistance: revert apply_pending_signal_dirty's \
                 PaintOnly arm to `bits.mark_paint()` no-op → this assertion FAILS.",
            );

            // #2 — layout_dirty MUST be FALSE (THE name-defining
            //      assertion — PaintOnly does NOT cascade to layout).
            assert!(
                !bits.layout_dirty(),
                "P3.7 PLAN §8.4 #1: PaintOnly signal write MUST NOT flip layout_dirty. \
                 Mutation-resistance: change the PaintOnly arm in \
                 apply_pending_signal_dirty to `bits.mark_layout()` (the regression \
                 'treat every signal write as LayoutAffecting') → this assertion FAILS.",
            );

            // #3 — accessibility_dirty MUST be false (PaintOnly does
            //      not flip the AT-bit; only the LayoutAffecting
            //      cascade or an explicit focus change does).
            assert!(
                !bits.accessibility_dirty(),
                "P3.7 PLAN §8.4 #1: PaintOnly signal write MUST NOT flip \
                 accessibility_dirty (only LayoutAffecting + focus change do). \
                 Mutation-resistance: change the PaintOnly arm to \
                 `bits.mark_layout()` (which cascades all three) → assertion FAILS.",
            );
        });
    });
}
