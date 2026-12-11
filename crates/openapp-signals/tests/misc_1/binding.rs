use openapp_signals::{derived, ReadObserver, Signal, SignalBinding, SignalRuntime};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn pair() -> (Signal<(i32, i32)>, SignalBinding<i32>, SignalBinding<i32>) {
    let source = Signal::new((1, 2));
    let left = source.project(|value| value.0, |value, field| value.0 = field);
    let right = source.project(|value| value.1, |value, field| value.1 = field);
    (source, left, right)
}

#[test]
fn fields_read_latest_source_and_write_without_settlement() {
    let (source, left, right) = pair();
    source.set((10, 20));
    assert_eq!((left.get(), right.peek()), (10, 20));
    assert!(left.set_if_changed(11));
    assert!(right.update_if_changed(|value| *value += 2));
    assert_eq!(source.peek(), (11, 22));
    assert_eq!((left.peek(), right.get()), (11, 22));
}

#[test]
fn tracked_reads_subscribe_and_peeks_do_not() {
    let (source, left, _) = pair();
    let tracked = ReadObserver::new();
    let peeked = ReadObserver::new();
    tracked.track(|| left.get());
    peeked.track(|| left.peek());
    tracked.acknowledge(tracked.revision());
    peeked.acknowledge(peeked.revision());
    source.set((7, 8));
    assert!(tracked.is_dirty());
    assert!(!peeked.is_dirty());
}

#[test]
fn no_op_field_updates_do_not_notify_or_queue_work() {
    let (source, left, _) = pair();
    let observer = ReadObserver::new();
    observer.track(|| source.get());
    observer.acknowledge(observer.revision());
    SignalRuntime::flush();
    assert!(!left.set_if_changed(1));
    assert!(!left.update_if_changed(|_| {}));
    assert!(!observer.is_dirty());
    assert!(!SignalRuntime::has_pending());
}

#[test]
fn nested_and_cloned_projections_share_one_source() {
    let source = Signal::new(((1, 2), 3));
    let inner = source.project(|value| value.0, |value, field| value.0 = field);
    let leaf = inner.project(|value| value.1, |value, field| value.1 = field);
    let alias = leaf.clone();
    let observed = derived(move || alias.get() * 2);
    source.set(((4, 5), 6));
    leaf.set_if_changed(9);
    assert_eq!(source.peek(), ((4, 9), 6));
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), 18);
}

#[test]
fn changed_field_snapshot_preserves_nested_sibling_writes() {
    let (source, left, right) = pair();
    assert!(left.update_if_changed(|value| {
        right.set_if_changed(20);
        *value = 10;
    }));
    assert_eq!(source.peek(), (10, 20));
    assert!(!left.update_if_changed(|_| {
        left.set_if_changed(30);
    }));
    assert_eq!(source.peek(), (30, 20));
    assert!(left.update_if_changed(|value| {
        left.set_if_changed(40);
        *value = 50;
    }));
    assert_eq!(source.peek(), (50, 20));
}

#[test]
fn panic_does_not_write_back_or_erase_independent_writes() {
    let (source, left, right) = pair();
    let result = catch_unwind(AssertUnwindSafe(|| {
        left.update_if_changed(|value| {
            *value = 99;
            right.set_if_changed(20);
            panic!("aborted field edit")
        })
    }));
    assert!(result.is_err());
    assert_eq!(source.peek(), (1, 20));
}

#[test]
fn bindings_allocate_no_reactive_nodes_and_release_their_source() {
    SignalRuntime::flush();
    let before = (
        SignalRuntime::signal_count(),
        SignalRuntime::derived_count(),
        SignalRuntime::effect_count(),
    );
    let source = Signal::new((1, 2));
    let weak = source.downgrade();
    let after_source = (
        SignalRuntime::signal_count(),
        SignalRuntime::derived_count(),
        SignalRuntime::effect_count(),
    );
    let left = source.project(|value| value.0, |value, field| value.0 = field);
    let nested = left.project(|value| *value, |value, field| *value = field);
    assert_eq!(
        (
            SignalRuntime::signal_count(),
            SignalRuntime::derived_count(),
            SignalRuntime::effect_count()
        ),
        after_source
    );
    drop(source);
    drop(left);
    assert!(weak.upgrade().is_some());
    assert_eq!(nested.peek(), 1);
    drop(nested);
    SignalRuntime::flush();
    assert!(weak.upgrade().is_none());
    assert_eq!(
        (
            SignalRuntime::signal_count(),
            SignalRuntime::derived_count(),
            SignalRuntime::effect_count()
        ),
        before
    );
}

#[test]
fn projection_and_equality_can_read_signals_without_borrow_conflicts() {
    #[derive(Clone, PartialEq)]
    struct Parent {
        value: i32,
    }
    let source = Signal::new(Parent { value: 1 });
    let other = Signal::new(3);
    let read = other.clone();
    let write = other.clone();
    let field = source.project(
        move |value| {
            let _ = read.peek();
            value.value
        },
        move |value, field| {
            let _ = write.peek();
            value.value = field
        },
    );
    assert!(field.set_if_changed(5));
    assert_eq!(field.get(), 5);
}

#[test]
fn field_macro_evaluates_source_once_and_preserves_nested_siblings() {
    #[derive(Clone, PartialEq)]
    struct Inner {
        value: String,
        sibling: i32,
    }
    #[derive(Clone, PartialEq)]
    struct Model {
        inner: Inner,
        other: bool,
    }
    let model = Signal::new(Model {
        inner: Inner {
            value: "old".into(),
            sibling: 1,
        },
        other: false,
    });
    let evaluations = std::cell::Cell::new(0);
    let binding = openapp_signals::field!(
        {
            evaluations.set(evaluations.get() + 1);
            model.clone()
        },
        inner.value
    );
    assert_eq!(evaluations.get(), 1);
    model.update(|m| {
        m.inner.sibling = 2;
        m.other = true;
    });
    binding.set_if_changed("new".into());
    assert_eq!(binding.peek(), "new");
    assert_eq!(model.peek().inner.sibling, 2);
    assert!(model.peek().other);
    assert_eq!(evaluations.get(), 1);
}

#[test]
fn projected_read_only_filters_siblings_but_whole_signal_keeps_write_notifications() {
    let (source, left, _) = pair();
    let projected = left.read_only();
    let field_calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let whole_calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let field_count = field_calls.clone();
    let whole_count = whole_calls.clone();
    let whole = SignalBinding::from(source.clone()).read_only();
    let _field = openapp_signals::guarded_effect(move || {
        projected.get();
        field_count.set(field_count.get() + 1);
    });
    let _whole = openapp_signals::guarded_effect(move || {
        whole.get();
        whole_count.set(whole_count.get() + 1);
    });
    SignalRuntime::flush();
    let before = (field_calls.get(), whole_calls.get());
    source.update(|p| p.1 += 1);
    SignalRuntime::flush();
    assert_eq!(field_calls.get(), before.0);
    assert!(whole_calls.get() > before.1);
    left.set_if_changed(42);
    SignalRuntime::flush();
    assert_eq!(field_calls.get(), before.0 + 1);
}

#[test]
fn explicit_owner_writer_uses_one_live_read_source_and_can_reject_writes() {
    let source = Signal::new((1, 2));
    let writable = Signal::new(true);
    let owner = source.clone();
    let allowed = writable.clone();
    let binding = SignalBinding::with_writer(source.read_only(), move |value| {
        allowed.peek() && owner.set_if_changed(value)
    });
    let whole = binding.read_only();
    let tracked = ReadObserver::new();
    let peeked = ReadObserver::new();
    tracked.track(|| binding.get());
    peeked.track(|| binding.peek());
    tracked.acknowledge(tracked.revision());
    peeked.acknowledge(peeked.revision());
    source.set((10, 20));
    assert_eq!(
        whole.peek(),
        (10, 20),
        "whole-source reads must not wait for a derived flush"
    );
    SignalRuntime::flush();
    assert!(tracked.is_dirty());
    assert!(!peeked.is_dirty());
    let left = binding.project(|value| value.0, |value, left| value.0 = left);
    assert!(left.set_if_changed(30));
    assert_eq!(source.peek(), (30, 20));
    writable.set(false);
    assert!(!left.set_if_changed(99));
    assert_eq!(source.peek(), (30, 20));
}

#[test]
fn plain_gesture_keeps_immediate_values_but_revokes_escaped_writers() {
    let source = Signal::new((1, 2));
    let binding = SignalBinding::from(source.clone());
    let edit = binding
        .begin_edit()
        .unwrap()
        .project(|v| v.0, |v, x| v.0 = x);
    let escaped = edit.binding().clone();
    assert!(escaped.set_if_changed(3));
    edit.cancel();
    assert_eq!(
        source.peek(),
        (3, 2),
        "ordinary bindings keep their last value"
    );
    assert!(!escaped.set_if_changed(4));
    assert!(
        binding.set_if_changed((5, 6)),
        "base writer remains independent"
    );
    let edit = binding.begin_edit().unwrap();
    let escaped = edit.binding().clone();
    edit.commit();
    assert!(!escaped.set_if_changed((7, 8)));
}

#[test]
fn whole_binding_supports_clone_only_payloads_without_an_extra_cell() {
    #[derive(Clone)]
    struct Row {
        id: u64,
        callback: std::rc::Rc<dyn Fn()>,
    }
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let callback = {
        let calls = calls.clone();
        std::rc::Rc::new(move || calls.set(calls.get() + 1))
    };
    let source = Signal::new_shared_payload(vec![Row { id: 1, callback }]);
    let binding = SignalBinding::from(&source);
    let mut rows = binding.peek();
    rows[0].id = 2;
    binding.set(rows);
    assert_eq!(source.peek()[0].id, 2);
    (source.peek()[0].callback)();
    assert_eq!(calls.get(), 1);
    openapp_signals::SignalSetFallback::set(&source, Vec::new());
    assert!(binding.peek().is_empty());
}

#[test]
fn endpoint_identity_preserves_aliases_without_equating_unrelated_writers() {
    use std::collections::HashSet;
    let (source, left, right) = pair();
    assert_eq!(
        SignalBinding::from(&source).id(),
        SignalBinding::from(source.clone()).id()
    );
    assert_eq!(left.id(), SignalBinding::from(&left).id());
    assert_ne!(left.id(), right.id());
    assert_ne!(left.id(), source.project(|v| v.0, |v, x| v.0 = x).id());
    let ids = HashSet::from([left.id(), left.clone().id(), right.id()]);
    assert_eq!(ids.len(), 2);
    left.set(12);
    assert!(
        ids.contains(&left.id()),
        "value changes do not change ownership"
    );
    let edit = left.begin_edit().unwrap();
    assert_ne!(
        left.id(),
        edit.binding().id(),
        "revocable writer has its own lifetime"
    );
    let stale = edit.binding().clone();
    edit.cancel();
    stale.set(99);
    assert_eq!(source.peek(), (12, 2));
}

#[test]
fn unconditional_set_still_respects_owner_refusal_and_field_projection() {
    let source = Signal::new((1, 2));
    let writer = source.clone();
    let binding = SignalBinding::with_writer(source.read_only(), move |v| {
        if v.0 < 0 {
            return false;
        }
        writer.set(v);
        true
    });
    let left = binding.project(|v| v.0, |v, x| v.0 = x);
    source.set((1, 9));
    left.set(3);
    assert_eq!(source.peek(), (3, 9));
    left.set(-1);
    assert_eq!(source.peek(), (3, 9));
}
