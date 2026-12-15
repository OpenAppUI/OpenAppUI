//! P3.7 PLAN §8.4 Test #3 —
//! `dirty_per_window_sets_are_independent`.
//!
//! **Producer:** Two [`openapp_widget::Runtime`] instances (window A
//! and window B), each owning a separate [`openapp_widget::WidgetArena`].
//! Each window contains one [`openapp_widget::Widget`] subscribed to
//! a different [`openapp_signals::Signal`]. Writing window A's signal
//! must dirty ONLY window A's widget; window B stays clean. The
//! converse holds for the shared-signal sub-case (both windows
//! subscribe to the SAME signal; writing it dirties BOTH widgets).
//!
//! **Consumer:** Each runtime's
//! [`openapp_widget::WidgetArena::dirty_bits_for`] snapshot. The
//! contract under test: per-window dirty propagation does NOT leak
//! across windows when the subscribing widgets are on different
//! signals.
//!
//! # Why this matters
//!
//! P1.10.14 M1 established per-window scope isolation (signals
//! declared in window A's scope can't be observed in window B's
//! scope). P3.7's signal-write propagation is *global* (the pending
//! widget-dirty queue is thread-local, shared across all per-window
//! runtimes on the main thread). The per-widget `WidgetId`
//! values are minted per-arena starting from `NonZeroU64::MIN`
//! (= 1), so two arenas (e.g., window A and window B) can both
//! contain a `WidgetId(1)`. To exercise the "B's widget is NOT
//! dirty when A's exclusive signal fires" contract reliably, this
//! test inserts filler widgets in window B BEFORE the real
//! subscriber so window B's subscriber gets a distinct
//! `WidgetId(2+)` that doesn't collide with window A's `WidgetId(1)`.
//! The filler-widget shim is documented as a v0.1 limitation:
//! follow-up work (P3.7-followup or a Phase 3 fix-up) will move
//! WidgetId minting to a thread-local counter for genuine
//! cross-arena uniqueness.
//!
//! The propagation walk's
//! `arena.with_dirty_bits(widget_id, ...)` returns `false` for ids
//! not in that arena — so window B's apply pass no-ops on window A's
//! widgets and vice versa once IDs are distinct.
//!
//! The shared-signal sub-case verifies the structural correctness
//! of the reverse direction: when both windows DO subscribe to the
//! same signal, both windows' dirty bits flip. The signal-runtime
//! global pending queue carries every entry; each window applies
//! the entries that match its arena.
//!
//! # Mutation-resistance pin (S13)
//!
//! Revert [`Runtime::apply_pending_signal_dirty`]'s
//! `with_dirty_bits` check to unconditionally call
//! `bits.mark_paint()` regardless of whether the widget is in this
//! arena (e.g., by making the closure parameter on `with_dirty_bits`
//! always run). Window B's widget would erroneously receive
//! `paint_dirty == true` when window A's exclusive signal fires →
//! the "independent" assertion FAILS.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Widget that reads its signal from `paint()` (PaintOnly edge).
/// PaintOnly is sufficient for the dirty-bit-isolation assertion;
/// LayoutAffecting would add the ancestor-walk to the test signal
/// without changing what window B observes.
struct PaintReader {
    s: Signal<u32>,
}

impl Renderable for PaintReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.s.get();
    }
}

impl Widget for PaintReader {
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

/// A no-subscription filler widget used to bump window B's
/// per-arena WidgetId counter past the value window A's real
/// widget got. The filler doesn't subscribe to any signal so it
/// doesn't perturb the propagation contract.
struct PlainLeaf;

impl Renderable for PlainLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 1.0,
            height: 1.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn make_runtime(window_raw: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()))
}

fn warmup_frame(rt: &mut Runtime) {
    rt.layout(Size {
        width: 200.0,
        height: 200.0,
    });
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.paint(&mut spy);
}

/// **Sub-case A — distinct signals.** Two windows; two distinct
/// signals; each window's widget reads only its own signal. Writing
/// A's signal must dirty ONLY A's widget; B stays fully clean.
#[test]
fn distinct_signals_no_cross_window_leak() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Two distinct signals — each window's widget reads only
            // its own.
            let signal_a = Signal::new(1u32);
            let signal_b = Signal::new(2u32);

            let mut runtime_a = make_runtime(1);
            let mut runtime_b = make_runtime(2);

            // Window A: single PaintReader subscribed to signal_a.
            // It gets `WidgetId(1)` from arena_a's counter.
            let (id_a, _) = runtime_a.arena_mut().insert(Box::new(PaintReader {
                s: signal_a.clone(),
            }));
            runtime_a.set_root(id_a);

            // Window B: insert a filler widget FIRST so window B's
            // real widget gets `WidgetId(2)` (distinct from window
            // A's `WidgetId(1)`). The filler doesn't subscribe to
            // any signal so it doesn't perturb the propagation. See
            // the file rustdoc for the v0.1 WidgetId-minting
            // limitation rationale.
            let (_filler_id, _) = runtime_b.arena_mut().insert(Box::new(PlainLeaf));
            let (id_b, _) = runtime_b
                .arena_mut()
                .insert(Box::new(PaintReader { s: signal_b }));
            runtime_b.set_root(id_b);

            // Pin the test's underlying assumption explicitly: A's
            // widget and B's widget have DISTINCT WidgetIds. If a
            // future regression breaks the filler-widget shim, the
            // assertion's message points at the file rustdoc.
            assert_ne!(
                id_a, id_b,
                "test3 A setup: A and B must have distinct WidgetIds; \
                 see the file-level rustdoc for the v0.1 per-arena \
                 minting limitation + the filler-widget shim."
            );

            // Warmup: drive layout + paint on both so the
            // subscription edges register and end-of-frame clear
            // zeroes the dirty bits.
            warmup_frame(&mut runtime_a);
            warmup_frame(&mut runtime_b);

            // Sanity: both edges registered.
            assert_eq!(
                SignalRuntime::widget_subscription_count(id_a),
                1,
                "setup: widget A subscribed to signal_a"
            );
            assert_eq!(
                SignalRuntime::widget_subscription_count(id_b),
                1,
                "setup: widget B subscribed to signal_b"
            );

            // Write signal A only. Per the propagation contract,
            // the pending queue gets `(id_a, PaintOnly)`. Each
            // runtime's `apply_pending_signal_dirty` walks the
            // queue; only window A's arena contains `id_a`.
            signal_a.set(100u32);

            // Apply pending dirty to BOTH runtimes (the multi-
            // window pattern). The peek-apply on B no-ops because
            // `id_a` is not in B's arena.
            runtime_a.apply_pending_signal_dirty();
            runtime_b.apply_pending_signal_dirty();
            // Clear once after both have applied.
            Runtime::clear_pending_signal_dirty();

            // ── Load-bearing assertions ─────────────────────────────
            // Widget A: paint_dirty == true.
            let bits_a = runtime_a.arena().dirty_bits_for(id_a).unwrap();
            assert!(
                bits_a.paint_dirty(),
                "test3 A: widget A paint_dirty == true (signal A subscribed)",
            );

            // Widget B: ALL bits clean — the per-window isolation
            // contract.
            let bits_b = runtime_b.arena().dirty_bits_for(id_b).unwrap();
            assert!(
                !bits_b.paint_dirty(),
                "P3.7 PLAN §8.4 #3: widget B paint_dirty MUST be false when A's \
                 signal fires (per-window dirty-set independence). \
                 Mutation-resistance: if the apply pass unconditionally marks \
                 bits regardless of arena membership, this assertion FAILS."
            );
            assert!(
                !bits_b.layout_dirty(),
                "test3 A: widget B layout_dirty == false"
            );
            assert!(
                !bits_b.accessibility_dirty(),
                "test3 A: widget B accessibility_dirty == false"
            );
        });
    });
}

/// **Sub-case B — shared signal.** Both widgets subscribe to the
/// SAME signal; writing it dirties BOTH widgets. The reverse of
/// sub-case A: shared subscriptions DO propagate across windows
/// because each runtime's apply pass picks up its own widget's
/// entry from the global queue.
#[test]
fn shared_signal_propagates_to_both_widgets() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // One signal shared across both windows.
            let shared = Signal::new(1u32);

            let mut runtime_a = make_runtime(11);
            let mut runtime_b = make_runtime(12);

            // Both windows have a widget subscribed to `shared`.
            // Insert a filler in window B so its widget gets a
            // distinct WidgetId from window A's — see file rustdoc
            // for the v0.1 per-arena minting limitation.
            let (id_a, _) = runtime_a
                .arena_mut()
                .insert(Box::new(PaintReader { s: shared.clone() }));
            runtime_a.set_root(id_a);

            let (_filler_id, _) = runtime_b.arena_mut().insert(Box::new(PlainLeaf));
            let (id_b, _) = runtime_b
                .arena_mut()
                .insert(Box::new(PaintReader { s: shared.clone() }));
            runtime_b.set_root(id_b);

            assert_ne!(
                id_a, id_b,
                "test3 B setup: A and B must have distinct WidgetIds"
            );

            warmup_frame(&mut runtime_a);
            warmup_frame(&mut runtime_b);

            // Sanity: both widgets are on the shared signal's
            // widget_subscribers list.
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&shared),
                2,
                "setup: shared signal has 2 widget subscribers (one per window)"
            );

            // Write the shared signal.
            shared.set(99u32);

            runtime_a.apply_pending_signal_dirty();
            runtime_b.apply_pending_signal_dirty();
            Runtime::clear_pending_signal_dirty();

            // BOTH widgets' paint_dirty == true.
            assert!(
                runtime_a
                    .arena()
                    .dirty_bits_for(id_a)
                    .unwrap()
                    .paint_dirty(),
                "test3 B: shared signal write must dirty widget A (subscribed)"
            );
            assert!(
                runtime_b
                    .arena()
                    .dirty_bits_for(id_b)
                    .unwrap()
                    .paint_dirty(),
                "test3 B: shared signal write must dirty widget B (also subscribed)"
            );
        });
    });
}
