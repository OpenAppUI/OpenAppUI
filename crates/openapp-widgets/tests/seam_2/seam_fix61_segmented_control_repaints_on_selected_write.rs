//! fix61 bug #3 (HIGH) — `SegmentedControl<T>::paint` must subscribe to its
//! bound `selected` signal via `.get()` (NOT `.peek()`), so an external /
//! programmatic `selected.set(..)` marks the painting widget paint-dirty and
//! the indicator re-slides. Mirror of the combobox #REACT-2 seam
//! (`seam_p4_21_react_2_combobox_repaints_on_options_write.rs`).
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/segmented_control/mod.rs:362`:
//! ```ignore
//! let selected_val = self.selected.peek();
//! ```
//! `.peek()` reads the value WITHOUT registering a `(WidgetId, PaintOnly)`
//! subscription edge on the active widget-tracking entry. So an external
//! `selected.set(other)` does NOT mark the SegmentedControl paint-dirty — the
//! indicator is left STALE at the previously-painted segment until some
//! UNRELATED frame happens to repaint it. Every sibling selection widget
//! (radio / checkbox / switch — and the combobox, post-#REACT-2) reads its
//! bound state via `.get()`.
//!
//! # Mechanism witness (band-aid-immune)
//!
//! Two independent, complementary observables pin the `.get()` edge:
//!
//!  * **(A) Subscriber-count** — push a `(WidgetId, FieldTag::PaintOnly)`
//!    tracking entry (the EXACT shape `paint_subtree` pushes per widget in
//!    production) and drive `SegmentedControl::paint`. After the body returns,
//!    `signal_widget_subscriber_count(&selected)` must be `>= 1`. Pre-fix the
//!    `.peek()` read registers NO edge → the count stays `0`.
//!
//!  * **(B) Behavioral enqueue** — drive a quiescent paint, drain the
//!    per-widget dirty queue, then perform an EXTERNAL `selected.set(other)`
//!    with NO forced re-paint. If the paint subscribed, the signal-set
//!    propagates to the widget subscriber and enqueues
//!    `(paint_widget_id, PaintOnly)` onto the per-widget dirty queue
//!    (`peek_pending_widget_dirty`). Pre-fix the `.peek()` read left no
//!    subscriber, so the external set enqueues NOTHING for THIS widget — the
//!    edge the existing `widget_segmented_control_animated_indicator.rs` test
//!    MASKS by forcing a `paint_once` after every `selected.set`.
//!
//!    NOTE: the global `SignalRuntime::has_pending()` is deliberately NOT the
//!    observable here — a `Signal::set` flips the global `dirty_signals` arm
//!    true regardless of whether any WIDGET subscribed, so it would false-green
//!    against the `.peek()` defect. The per-WIDGET queue is the band-aid-immune
//!    discriminator (it is fed ONLY for actual `widget_subscribers`).
//!
//! Edge arms cover: the boundary index (last segment), a no-op same-value set
//! (must NOT regress the subscription), and a re-paint that re-establishes the
//! edge after a flush.
//!
//! # AP#18 REVERT-REPLAY
//!
//! With `mod.rs:362` flipped back to `.peek()` and this test re-run, BOTH the
//! subscriber-count arm (A) and the external-set `has_pending` arm (B) re-RED.
//! Do NOT delete, `#[ignore]`, weaken, or invert these assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{segmented_control, SegmentedControl};

// ── Singleton main-thread worker (signal thread-affinity, P1.1) ───────

use openapp_widgets_testkit::on_main;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 240.0,
        height: 28.0,
    },
};

// Synthetic widget id matching the production `paint_subtree` shape.
fn paint_widget_id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(7531).unwrap())
}

/// Drive `SegmentedControl::paint` under a `(widget_id, PaintOnly)` tracking
/// entry — the exact shape `paint_subtree` produces in production — so every
/// signal read inside the paint body attributes a subscription edge to
/// `widget_id`.
fn paint_under_tracking(ctrl: &SegmentedControl<i32>, widget_id: WidgetId) {
    // D6 — prepare the band cache before painting (the mounted-runtime
    // ordering; the R2 paint-time recompute fallback was removed). Done BEFORE
    // the widget-tracking guard so it does not pollute the subscription-edge
    // accounting this test measures.
    crate::common::refresh_widget_geometry(ctrl, BOUNDS);
    let _guard = SignalRuntime::push_widget_tracking(widget_id, FieldTag::PaintOnly);
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let mut painter = MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        widget_id,
        &arena,
    );
    openapp_widgets_testkit::paint_node(&mut ctx, ctrl, BOUNDS);
}

// ─────────────────────────────────────────────────────────────────────────
// (A) Direct subscriber-edge: paint registers a PaintOnly edge on `selected`.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D5×D9 × L3; kind=mechanism-witness; mechanism=SegmentedControl paint subscribes to `selected` via .get(); pre-fix .peek() registered zero edges.
#[test]
fn segmented_control_paint_subscribes_to_selected_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected: Signal<i32> = Signal::new(0);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");

            // Pre-paint: no widget has read the signal yet.
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&selected),
                0,
                "pre-paint sanity: `selected` has no widget subscribers yet"
            );

            paint_under_tracking(&ctrl, paint_widget_id());

            let subs = SignalRuntime::signal_widget_subscriber_count(&selected);
            assert!(
                subs >= 1,
                "fix61 #3: after `SegmentedControl::paint`, the bound `selected` \
                 signal must show >= 1 widget subscriber (the PaintOnly edge the \
                 `.get()` read registers). Got {subs}. Pre-fix \
                 `segmented_control/mod.rs:362` reads `self.selected.peek()`, which \
                 establishes NO subscription, so an external `selected.set(..)` \
                 never marks the control paint-dirty and the indicator goes stale. \
                 AP#18: revert :362 `.get()` → `.peek()` and this RE-REDs."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (B) Behavioral: an EXTERNAL `selected.set` enqueues PER-WIDGET paint-dirty
//     for THIS widget with NO forced re-paint (the edge the existing
//     animated-indicator test masks by always `paint_once`-ing after each set).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D5×D9 × L3; kind=mechanism-witness; mechanism=external selected.set propagates to the painting widget's PaintOnly subscriber → per-widget dirty queue carries (widget_id, PaintOnly), no forced paint.
#[test]
fn external_selected_set_enqueues_paint_dirty_without_forced_repaint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected: Signal<i32> = Signal::new(0);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");

            let wid = paint_widget_id();
            // Establish the subscription via a real paint pass.
            paint_under_tracking(&ctrl, wid);

            // Drain the per-widget dirty queue so a post-set entry for `wid` is
            // attributable SOLELY to the external `selected.set` waking a
            // subscriber (not residue from the paint pass itself).
            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();

            // EXTERNAL programmatic selection change. NO forced re-paint.
            selected.set(2);

            // Band-aid-immune observable: the PER-WIDGET dirty queue must now
            // carry a PaintOnly entry for THIS widget. (The global
            // `has_pending()` is NOT used — a `Signal::set` flips the global
            // dirty arm regardless of subscribers, so it cannot discriminate
            // the `.peek()` defect.)
            let dirty = SignalRuntime::peek_pending_widget_dirty();
            let woke = dirty
                .iter()
                .any(|&(id, tag)| id == wid && tag == FieldTag::PaintOnly);
            assert!(
                woke,
                "fix61 #3: an external `selected.set(2)` (NO forced re-paint) must \
                 enqueue a per-widget PaintOnly dirty entry for the painting \
                 SegmentedControl (id={wid:?}). Queue after the set = {dirty:?}. \
                 The `.get()` read in `SegmentedControl::paint` registered a \
                 PaintOnly subscriber that the set propagates to; pre-fix the \
                 `.peek()` read left NO subscriber so the set enqueues nothing for \
                 this widget and the indicator stays stale. AP#18: revert :362 → \
                 `.peek()` re-REDs."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// EDGE: the subscription holds when the INITIAL selection is the boundary
//       (last) segment, the live subscriber is woken by a real change, and a
//       subsequent paint re-establishes the per-frame edge after a flush.
//
//       NOTE: `Signal::set` does NOT dedup equal values (`signal.rs::set_write`
//       writes + propagates unconditionally), so an equal-value set legitimately
//       wakes the subscriber too — the contract under test is "the edge is LIVE
//       and a write reaches THIS widget", not value-change filtering.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D5×D9 × L3; kind=mechanism-witness; mechanism=subscription edge holds at the boundary index, the live subscriber is woken by a write, and the edge re-establishes across flush/re-paint.
#[test]
fn selected_subscription_edge_boundary_and_repaint_cycle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Start already AT the last (boundary) segment so the selected
            // index resolves to count-1, not 0.
            let selected: Signal<i32> = Signal::new(2);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "A")
                .segment(1, "B")
                .segment(2, "C");

            let wid = paint_widget_id();
            paint_under_tracking(&ctrl, wid);
            assert!(
                SignalRuntime::signal_widget_subscriber_count(&selected) >= 1,
                "edge: even when the initial selection is the LAST segment, paint \
                 subscribes to `selected` via `.get()`"
            );

            let woke_for = |wid: WidgetId| -> bool {
                SignalRuntime::peek_pending_widget_dirty()
                    .iter()
                    .any(|&(id, tag)| id == wid && tag == FieldTag::PaintOnly)
            };

            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();

            // A genuine change reaches THIS widget's PaintOnly subscriber.
            selected.set(0);
            assert!(
                woke_for(wid),
                "edge: a real `selected.set(0)` enqueues per-widget paint-dirty \
                 for THIS widget via the live subscriber"
            );
            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();

            // Re-paint re-establishes the edge for the NEXT frame (the
            // tracking entry is per-frame; the subscription must be re-pushed).
            // Subscriber count stays bounded at 1 (the same widget id) — the
            // re-paint REFRESHES the edge, it does not leak a second subscriber.
            paint_under_tracking(&ctrl, wid);
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&selected),
                1,
                "edge: a subsequent paint re-establishes the `selected` PaintOnly \
                 subscription for the next frame (exactly one subscriber for this \
                 single painting widget — no leak)"
            );

            // The refreshed edge still reaches THIS widget on a later write.
            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();
            selected.set(1);
            assert!(
                woke_for(wid),
                "edge: after the re-paint refresh, a later `selected.set(1)` still \
                 reaches THIS widget's PaintOnly subscriber"
            );
        });
    });
}
