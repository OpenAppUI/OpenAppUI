//! **Card T1 — A1-03: the pending widget-dirty queue's cross-window skip keys
//! on a bare `WidgetId`, so window A's never-subscribed widget's `mark_dirty`
//! is DROPPED when another window's colliding id is subscribed.**
//! `Runtime::apply_pending_signal_dirty` (`runtime.rs:5783`) decides skipping
//! solely via `SignalRuntime::widget_owned_by_other(widget_id, this_owner)` —
//! which is TRUE whenever THIS owner holds no subscription for the id and ANY
//! OTHER owner does. `WidgetId`s collide across per-window arenas (each starts
//! at `WidgetId(1)`), so a widget that dirties itself via `Widget::mark_dirty`
//! (the direct `enqueue_pending_widget_dirty` path Tree / ReorderableColumn /
//! InlineFilePicker use) has its legitimate in-arena apply skipped — contra the
//! signals rustdoc, which claims a widget "owned by NO owner … still fires".
//!
//! # Driven through the real machinery
//!
//! Both the enqueue (`SignalRuntime::enqueue_pending_widget_dirty` under a real
//! `push_subscription_owner` scope — byte-identical to the widget path) and the
//! apply (`Runtime::apply_pending_signal_dirty`, the production per-frame drain)
//! are the production entry points. The colliding subscription is established by
//! the production `subscribe_widget` under window B's owner. The observable is
//! window A's arena `dirty_bits_for(id).paint_dirty()`.
//!
//! # Teeth (in-test GREEN control)
//!
//! Phase 1 runs the SAME enqueue+apply on window A while NO other owner
//! subscribes the colliding id — and window A's widget IS marked paint-dirty,
//! proving the enqueue/apply/observable pipeline works. Phase 2 introduces
//! window B's colliding subscription and the identical mark is dropped.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use crate::harness::{on_main, SubscribingLeaf};

/// A plain leaf that does NOT subscribe any signal — window A's mark_dirty-only
/// widget.
struct PlainLeaf;
impl Renderable for PlainLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn win(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

fn tick(rt: &mut Runtime) {
    let mut p = openapp_paint::test_support::MockPainter::default();
    rt.tick(
        &[],
        Size {
            width: 200.0,
            height: 200.0,
        },
        &mut p,
    );
}

fn paint_dirty_of(rt: &Runtime, id: openapp_geo::WidgetId) -> bool {
    rt.arena()
        .dirty_bits_for(id)
        .map(|b| b.paint_dirty())
        .unwrap_or(false)
}

#[test]
fn a1_03_mark_dirty_only_widget_not_dropped_by_colliding_owner() {
    on_main(|| {
        // ── Window A: a plain (never-subscribing) leaf root. ──
        let mut a = Runtime::new(win(9301));
        let a_id = {
            let (id, _h) = a.arena_mut().insert(Box::new(PlainLeaf));
            id
        };
        a.set_root(a_id);
        let owner_a = 9301u64;

        // Drain the initial-build dirt so the phase-1 transition is honest.
        tick(&mut a);
        SignalRuntime::clear_pending_widget_dirty();
        assert!(
            !paint_dirty_of(&a, a_id),
            "premise: window A's widget is clean after a warmup frame"
        );

        // ── PHASE 1 (GREEN CONTROL): no other owner subscribes A's id. ──
        {
            let _g = SignalRuntime::push_subscription_owner(owner_a);
            SignalRuntime::enqueue_pending_widget_dirty(a_id, FieldTag::PaintOnly);
        }
        a.apply_pending_signal_dirty();
        assert!(
            paint_dirty_of(&a, a_id),
            "control: with NO other owner subscribing the colliding id, window A's mark_dirty MUST \
             apply to A's arena (widget_owned_by_other is false). If this is false the \
             enqueue/apply/observable pipeline is broken and the bug arm would be a false RED."
        );
        // Reset for phase 2.
        SignalRuntime::clear_pending_widget_dirty();
        tick(&mut a);
        assert!(
            !paint_dirty_of(&a, a_id),
            "premise: window A clean again before the bug phase"
        );

        // ── PHASE 2 (RED): window B subscribes the COLLIDING id to a signal. ──
        let s: Signal<u32> = Signal::new(0);
        let mut b = Runtime::new(win(9302));
        let b_id = {
            let (id, _h) = b
                .arena_mut()
                .insert(Box::new(SubscribingLeaf::new(s.clone())));
            id
        };
        b.set_root(b_id);
        // Paint B so its leaf subscribes (owner_b, b_id) → s under B's owner.
        tick(&mut b);
        assert_ne!(
            a_id.raw(),
            b_id.raw(),
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        assert!(
            SignalRuntime::widget_subscription_count_for(Some(9302), b_id) >= 1,
            "premise: window B holds an owner-scoped subscription for the colliding id"
        );

        // Clear any residue, re-quiesce A, then repeat A's EXACT mark_dirty.
        SignalRuntime::clear_pending_widget_dirty();
        tick(&mut a);
        assert!(
            !paint_dirty_of(&a, a_id),
            "premise: A clean before the repeat mark"
        );

        {
            let _g = SignalRuntime::push_subscription_owner(owner_a);
            SignalRuntime::enqueue_pending_widget_dirty(a_id, FieldTag::PaintOnly);
        }
        a.apply_pending_signal_dirty();

        // RED at HEAD: A's own mark_dirty was DROPPED because window B subscribes
        // the colliding WidgetId, so widget_owned_by_other(id, owner_a) returned
        // true and apply skipped the entry.
        assert!(
            paint_dirty_of(&a, a_id),
            "A1-03 BINDING: window A's own Widget::mark_dirty on its widget (id {a_id:?}) was \
             DROPPED. apply_pending_signal_dirty (runtime.rs:5783) skips via \
             widget_owned_by_other(id, owner_a), which is TRUE because window B subscribes the \
             COLLIDING id {b_id:?} while A does not — so A's legitimate in-arena paint mark never \
             lands, contradicting the signals rustdoc's claim that a widget owned by no owner \
             still fires. Phase 1 (no colliding owner) DID mark A dirty, proving the pipeline. The \
             pending queue needs an owner column so the skip keys on (owner, id), not a bare id."
        );
    });
}
