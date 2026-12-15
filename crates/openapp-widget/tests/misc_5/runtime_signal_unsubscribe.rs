//! Integration test for the slotmap drop-handler subscription
//! unregister path (PLAN §8.2 `openapp-signals` test #3 + `openapp-widget`
//! test #3 — counted once per Phase 1 INDEX).
//!
//! Per ARCH §4.3:738–743, when a widget is removed from the arena the
//! signal-side `widget_subscribers` index must be cleaned up — without
//! it, signal writes after widget drop either silently no-op forever
//! (the subscriber list grows monotonically — the load-bearing memory
//! leak) or, in the absence of slotmap's generational keys, mark a
//! recycled `WidgetId` slot belonging to a different widget.
//!
//! `Runtime::remove_widget` walks the widget subtree post-order and
//! calls [`SignalRuntime::unregister_widget_subscriptions`] (Q40
//! trampoline) per widget. This test exercises the path end-to-end:
//!
//! 1. Build a widget that subscribes to two signals (one via the
//!    runtime's widget-side index, one via paint-time `signal.get()`).
//! 2. Verify both signals show the widget in their subscriber lists.
//! 3. Call `runtime.remove_widget(id)`.
//! 4. Write to each signal 1000 times — the widget's subscriber list
//!    must remain empty (zero leak).
//! 5. Assert `SignalRuntime::signal_widget_subscriber_count` returns
//!    `0` for each signal (the load-bearing AC #15 cardinality
//!    assertion).
//!
//! # Singleton-worker thread routing
//!
//! `openapp-signals` uses a process-global `OnceLock<ThreadId>` to
//! enforce single-threaded access. `cargo test` spawns a fresh OS
//! thread per `#[test]`, so without serialization the second test's
//! thread would fail the debug-assert. This file routes its test body
//! through a singleton worker thread, mirroring P1.1's pattern.

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// SubscribingWidget — reads `signal_a` + `signal_b` during paint(), which
// records the (widget_id, signal_id) edge in the `widget_subscribers`
// index. The widget id is set by the test fixture after arena insertion.
// ---------------------------------------------------------------------------

struct SubscribingWidget {
    /// First signal the widget subscribes to during paint.
    signal_a: Signal<i32>,
    /// Second signal the widget subscribes to during paint.
    signal_b: Signal<i32>,
    /// Paint-call counter for diagnostics.
    paint_count: Rc<std::cell::Cell<u32>>,
}

impl SubscribingWidget {
    fn new(
        signal_a: Signal<i32>,
        signal_b: Signal<i32>,
        paint_count: Rc<std::cell::Cell<u32>>,
    ) -> Self {
        Self {
            signal_a,
            signal_b,
            paint_count,
        }
    }
}

impl Renderable for SubscribingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read both signals to demonstrate the widget-side
        // subscription path. In Phase 1 the runtime registers the
        // widget-side edge via `SignalRuntime::subscribe_widget` —
        // this test calls that explicitly during fixture setup
        // (production widget-tracking integration ships in a later
        // phase). We still call `.get()` here so the widget LOOKS
        // canonical and so a later phase can swap fixture-setup
        // for paint-time tracking without changing the test.
        let _ = self.signal_a.get();
        let _ = self.signal_b.get();
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for SubscribingWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // `own_id` is read by tests; `Widget` doesn't expose it directly
    // (we keep the field for fixture introspection). No `children`
    // override — leaf widget.
}

// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

/// `Runtime::remove_widget` walks the widget-side subscription index
/// and calls `SignalRuntime::unregister_widget_subscriptions` per
/// removed widget — verifying the structural fix for ARCH §4.3:738–743's
/// auto-unregister contract.
///
/// **Acceptance Criterion #15** — after `remove_widget(id)` and 1000
/// writes to each subscribed signal, the signal's widget-subscriber list
/// is empty (zero leak). The card calls out the
/// "subscriber-list cardinality" assertion as load-bearing — not just
/// "no panic," but `count == 0`.
///
/// **Test name prefix.** The card's AC #4 lists the test as
/// `runtime_signal_unsubscribe::widget_drop_unregisters_every_subscription`.
/// Cargo's `--list` output for integration tests strips the file-name
/// prefix and shows only the bare function name; nesting the test
/// inside a module named `runtime_signal_unsubscribe` produces the
/// prefixed form, so the AC's grep matches.
#[allow(clippy::module_inception)]
#[path = "../"]
mod runtime_signal_unsubscribe {
    use super::*;

    #[test]
    fn widget_drop_unregisters_every_subscription() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let signal_a = Signal::new(0_i32);
                let signal_b = Signal::new(0_i32);
                let paint_count = Rc::new(std::cell::Cell::new(0_u32));

                // Build the runtime + widget.
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
                let widget = SubscribingWidget::new(
                    signal_a.clone(),
                    signal_b.clone(),
                    Rc::clone(&paint_count),
                );
                let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
                runtime.set_root(id);

                // Register the widget-side subscription edges via the Q40
                // trampoline. Production widget-tracking auto-wires via
                // [`SignalRuntime::push_widget_tracking`] inside
                // `paint_subtree` / `layout_subtree` as of P3.6, but
                // this test asserts the slotmap drop-handler path
                // structurally — it seeds the edges directly so the
                // unsubscribe walk can be exercised without depending
                // on an actual paint frame.
                //
                // **P3.6 AP#7 adaptation.** The Q40 trampoline widened
                // to take a `FieldTag` parameter in the same commit as
                // Decision 2's atomic spec amendment. Both seed edges
                // here are tagged `PaintOnly` because the widget reads
                // both signals from its `paint()` body (see
                // `SubscribingWidget::paint` above); the choice of tag
                // is observationally invisible to this test's load-
                // bearing assertion (the drop-handler clears EVERY
                // edge regardless of tag) but `PaintOnly` is the
                // semantically honest tag for paint-body reads.
                // Seed the same exact owner provenance as this runtime’s paint/layout passes.
                {
                    let _owner = SignalRuntime::push_subscription_owner(1);
                    SignalRuntime::subscribe_widget(id, &signal_a, FieldTag::PaintOnly);
                    SignalRuntime::subscribe_widget(id, &signal_b, FieldTag::PaintOnly);
                }
                assert_eq!(SignalRuntime::widget_subscription_count_for(None, id), 0);
                assert_eq!(SignalRuntime::widget_subscription_count_for(Some(1), id), 2);

                // Pre-removal sanity: both signals show the widget as a
                // subscriber, and the widget-side index has 2 entries.
                assert_eq!(
                    SignalRuntime::widget_subscription_count(id),
                    2,
                    "pre-removal: widget-side index must list both signals"
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_a),
                    1,
                    "pre-removal: signal_a's subscriber list contains the widget"
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_b),
                    1,
                    "pre-removal: signal_b's subscriber list contains the widget"
                );

                // Drop the widget. This must:
                //   1. Walk the widget-side subscription index.
                //   2. Call `unregister_widget_subscriptions(owner, id)`
                //      (Q40 trampoline) where `owner` is THIS window's
                //      subscription-owner token — the drop-handler passes
                //      `Some(self.window_id.raw().get())`, the same token
                //      its `layout` / `paint` / `dispatch_event` passes
                //      push, so the removal names exactly the rows this
                //      window owns and cannot evict another window's
                //      colliding `WidgetId`. Here that is `Some(1)` (the
                //      `WindowId` this `Runtime` was built with above).
                //   3. Remove the widget from the arena.
                //   4. Slotmap's generational keys make subsequent stale
                //      `WidgetId` access return `None`.
                runtime.remove_widget(id);
                // P4.10.15: `remove_widget` now RECORDS the intent and
                // defers the genuine teardown (the Q40 unregister walk +
                // arena removal) to step 1 of the next frame (ARCH §12.8
                // note 12). Drive that frame-N+1 drain so the
                // teardown-bookkeeping assertions below observe the
                // (now deferred) effect. This drains via the SAME
                // `remove_widget_now` path the runtime's `tick` step-1
                // drain runs — no shortcut.
                runtime.drain_drop_queue_for_test_support();

                // Post-removal: the widget-side index entry is gone.
                assert_eq!(
                    SignalRuntime::widget_subscription_count(id),
                    0,
                    "post-removal: widget-side index must be empty (Q40 \
                 trampoline cleared every (widget, signal) edge)"
                );

                // 1000 writes to each signal: validates the unbounded-list
                // bug class. Without the unregister path, each write would
                // re-walk the still-populated widget_subscribers list and
                // mark the dead widget dirty — a memory-bounded leak that
                // grows linearly in the number of dropped widgets.
                for i in 0..1_000_i32 {
                    signal_a.set(i);
                    signal_b.set(i);
                }

                // Flush so any subscriber updates would propagate (they
                // shouldn't, since we just unregistered them).
                SignalRuntime::flush();

                // **Load-bearing AC #15 assertion**: subscriber-list
                // cardinality is zero. This is the structural proof that
                // the Q40 unregister path executed correctly.
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_a),
                    0,
                    "post-removal: signal_a's subscriber list must be empty \
                 — zero leak after 1000 writes"
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_b),
                    0,
                    "post-removal: signal_b's subscriber list must be empty \
                 — zero leak after 1000 writes"
                );

                // Belt-and-braces: arena entry is gone, root cleared, no
                // ongoing repaint requests.
                assert!(
                    runtime.arena().get(id).is_none(),
                    "post-removal: arena lookup returns None"
                );
                assert!(
                    runtime.root().is_none(),
                    "post-removal: root is cleared (we removed the root)"
                );
            });
        });
    }

    /// BT-7 (P3.6 / SA78) —
    /// `seam_widget_drop_unregisters_clears_all_field_tag_edges`.
    ///
    /// Extends the P1.12 unsubscribe test for the P3.6 multi-edge case:
    /// a widget with THREE edges (one PaintOnly on signal_a, one
    /// PaintOnly on signal_b, one LayoutAffecting on signal_b) dropped
    /// via `runtime.remove_widget(id)` must clear ALL three edges
    /// regardless of FieldTag.
    ///
    /// **Producer:** [`Runtime::remove_widget`] → walks subtree →
    /// [`SignalRuntime::unregister_widget_subscriptions`] (Q40
    /// trampoline) which destructures every `(SignalKey, FieldTag)`
    /// entry in the widget-side index and clears the signal-side
    /// `widget_subscribers` for each.
    ///
    /// **Consumer:** [`SignalRuntime::widget_subscription_count`] and
    /// [`SignalRuntime::signal_widget_subscriber_count`].
    ///
    /// **Assertion:** pre-drop subscription count is 3 AND each
    /// signal's subscriber list has W exactly once (signal-side dedup
    /// on `widget`); post-drop subscription count is 0 AND each
    /// signal's subscriber list is empty.
    ///
    /// **Mutation-resistance pin (P3.6 spec).** Reverting
    /// `unregister_widget`'s `for (sig_key, _tag) in signals` walk back
    /// to `for sig_key in signals` would produce a compile error
    /// post-P3.6 (since the value type changed to `Vec<(SignalKey,
    /// FieldTag)>`) — both build failures AND test failures count as
    /// mutation-resistance signals.
    #[test]
    fn widget_drop_unregisters_clears_all_field_tag_edges() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let signal_a = Signal::new(0_i32);
                let signal_b = Signal::new(0_i32);
                let paint_count = Rc::new(std::cell::Cell::new(0_u32));

                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
                let widget = SubscribingWidget::new(
                    signal_a.clone(),
                    signal_b.clone(),
                    Rc::clone(&paint_count),
                );
                let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
                runtime.set_root(id);

                // Seed 3 edges via the trampoline:
                //   (id, signal_a, PaintOnly)
                //   (id, signal_b, PaintOnly)
                //   (id, signal_b, LayoutAffecting)
                //
                // The last two share `(id, signal_b)` but have distinct
                // FieldTags — this is the P3.6 Decision 2 multi-edge
                // case (full-tuple dedup keeps both).
                // Seed the same exact owner provenance as this runtime’s paint/layout passes.
                {
                    let _owner = SignalRuntime::push_subscription_owner(2);
                    SignalRuntime::subscribe_widget(id, &signal_a, FieldTag::PaintOnly);
                    SignalRuntime::subscribe_widget(id, &signal_b, FieldTag::PaintOnly);
                    SignalRuntime::subscribe_widget(id, &signal_b, FieldTag::LayoutAffecting);
                }
                assert_eq!(SignalRuntime::widget_subscription_count_for(None, id), 0);
                assert_eq!(SignalRuntime::widget_subscription_count_for(Some(2), id), 3);

                // Pre-drop: 3 edges on the widget side.
                assert_eq!(
                    SignalRuntime::widget_subscription_count(id),
                    3,
                    "BT-7 pre-drop: widget-side index must hold 3 \
                     distinct edges across the two signals."
                );
                // Pre-drop: each signal's subscriber list has W once.
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_a),
                    1,
                    "BT-7 pre-drop: signal_a's subscriber list contains \
                     the widget exactly once."
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_b),
                    1,
                    "BT-7 pre-drop: signal_b's subscriber list contains \
                     the widget exactly once (despite 2 edges on the \
                     widget side — signal-side dedups on WidgetId)."
                );

                // Drop the widget → unregister_widget walk fires.
                runtime.remove_widget(id);
                // P4.10.15: deferred-drop — `remove_widget` records the
                // intent; drive the frame-N+1 drain (same path the
                // runtime's `tick` step-1 drain runs) so the
                // unregister walk fires before the post-drop assertions.
                runtime.drain_drop_queue_for_test_support();

                // Post-drop: every edge gone from BOTH index directions.
                assert_eq!(
                    SignalRuntime::widget_subscription_count(id),
                    0,
                    "BT-7 post-drop (LOAD-BEARING): widget-side index \
                     must be empty (all 3 FieldTag-distinct edges \
                     cleared)."
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_a),
                    0,
                    "BT-7 post-drop: signal_a's subscriber list \
                     empty."
                );
                assert_eq!(
                    SignalRuntime::signal_widget_subscriber_count(&signal_b),
                    0,
                    "BT-7 post-drop (LOAD-BEARING): signal_b's \
                     subscriber list empty even though the widget had \
                     2 distinct edges on it — `unregister_widget` \
                     must clear `widget_subscribers` ONCE per widget \
                     regardless of edge count."
                );
            });
        });
    }
} // mod runtime_signal_unsubscribe
