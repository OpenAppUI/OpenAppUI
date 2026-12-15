use openapp_geo::WidgetId;
use openapp_signals::{derived, FieldTag, Signal, SignalRuntime};
use std::num::NonZeroU64;

fn id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(713).unwrap())
}

#[test]
fn actual_writes_advance_revision_but_queue_reads_and_clear_do_not() {
    let id = id();
    let source = Signal::new(1_i32);
    {
        let _owner = SignalRuntime::push_subscription_owner(10);
        SignalRuntime::subscribe_widget(id, &source, FieldTag::PaintOnly);
    }
    assert_eq!(SignalRuntime::widget_invalidation_revision(Some(10), id), 0);
    source.set(2);
    let revision = SignalRuntime::widget_invalidation_revision(Some(10), id);
    assert!(revision > 0);
    SignalRuntime::peek_pending_widget_dirty();
    SignalRuntime::peek_pending_widget_dirty();
    SignalRuntime::clear_pending_widget_dirty();
    assert_eq!(
        SignalRuntime::widget_invalidation_revision(Some(10), id),
        revision
    );
    source.set(3);
    assert!(SignalRuntime::widget_invalidation_revision(Some(10), id) > revision);
    SignalRuntime::unregister_widget_subscriptions(Some(10), id);
    assert_eq!(SignalRuntime::widget_invalidation_revision(Some(10), id), 0);
}

#[test]
fn colliding_windows_and_unattributed_enqueues_have_distinct_revisions() {
    let id = id();
    let a = Signal::new(1_i32);
    let b = Signal::new(2_i32);
    for (owner, source) in [(10, &a), (20, &b)] {
        let _guard = SignalRuntime::push_subscription_owner(owner);
        SignalRuntime::subscribe_widget(id, source, FieldTag::PaintOnly);
    }
    a.set(3);
    let a_revision = SignalRuntime::widget_invalidation_revision(Some(10), id);
    assert!(a_revision > 0);
    assert_eq!(SignalRuntime::widget_invalidation_revision(Some(20), id), 0);
    SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::PaintOnly);
    let broadcast = SignalRuntime::widget_invalidation_revision(Some(10), id);
    assert!(broadcast > a_revision);
    assert_eq!(
        SignalRuntime::widget_invalidation_revision(Some(20), id),
        broadcast
    );
    b.set(4);
    assert!(SignalRuntime::widget_invalidation_revision(Some(20), id) > broadcast);
    assert_eq!(
        SignalRuntime::widget_invalidation_revision(Some(10), id),
        broadcast
    );
    SignalRuntime::unregister_widget_subscriptions(None, id);
    SignalRuntime::forget_owner(10);
    assert_eq!(SignalRuntime::widget_invalidation_revision(Some(10), id), 0);
    assert!(SignalRuntime::widget_invalidation_revision(Some(20), id) > 0);
}

#[test]
fn equal_derived_result_does_not_invalidate_its_widget_consumer() {
    let id = id();
    let source = Signal::new(2_i32);
    let parity = derived({
        let source = source.clone();
        move || source.get() % 2
    });
    {
        let _owner = SignalRuntime::push_subscription_owner(10);
        SignalRuntime::subscribe_widget(id, &parity, FieldTag::PaintOnly);
    }
    source.set(4);
    SignalRuntime::settle_derived();
    assert_eq!(SignalRuntime::widget_invalidation_revision(Some(10), id), 0);
    source.set(5);
    SignalRuntime::settle_derived();
    assert!(SignalRuntime::widget_invalidation_revision(Some(10), id) > 0);
}

#[test]
fn layout_revision_ignores_paint_writes_and_queue_replay() {
    let id = id();
    let paint = Signal::new(0_i32);
    let layout = Signal::new(0_i32);
    let _owner = SignalRuntime::push_subscription_owner(30);
    SignalRuntime::subscribe_widget(id, &paint, FieldTag::PaintOnly);
    SignalRuntime::subscribe_widget(id, &layout, FieldTag::LayoutAffecting);
    paint.set(1);
    assert!(SignalRuntime::widget_invalidation_revision(Some(30), id) > 0);
    assert_eq!(
        SignalRuntime::widget_layout_invalidation_revision(Some(30), id),
        0
    );
    layout.set(1);
    let revision = SignalRuntime::widget_layout_invalidation_revision(Some(30), id);
    assert!(revision > 0);
    paint.set(2);
    SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::PaintOnly);
    SignalRuntime::peek_pending_widget_dirty();
    SignalRuntime::clear_pending_widget_dirty();
    assert_eq!(
        SignalRuntime::widget_layout_invalidation_revision(Some(30), id),
        revision
    );
    SignalRuntime::enqueue_pending_widget_dirty(id, FieldTag::LayoutAffecting);
    assert!(SignalRuntime::widget_layout_invalidation_revision(Some(30), id) > revision);
    SignalRuntime::forget_owner(30);
    assert_eq!(
        SignalRuntime::widget_layout_invalidation_revision(Some(30), id),
        0
    );
}
