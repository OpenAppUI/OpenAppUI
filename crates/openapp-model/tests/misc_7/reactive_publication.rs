use openapp_model::ModelChannels;
use openapp_model::{GridChange, ListChange, ListModel, Notifier, VecModel};
use openapp_signals::{derived, ReadObserver, SignalRuntime, SignalScope};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn unobserved_model_reads_and_writes_allocate_no_signal_cells() {
    let count = SignalRuntime::signal_count();
    let model = VecModel::from(vec![1, 2]);
    assert_eq!(model.len(), 2);
    assert_eq!(model.item(0), Some(1));
    model.push(3);
    assert_eq!(model.len(), 3);
    assert_eq!(SignalRuntime::signal_count(), count);
    assert!(!SignalRuntime::has_pending());
}

#[test]
fn content_and_geometry_publications_are_independent() {
    let n = Notifier::<GridChange>::new();
    let p = n.reactivity();
    let content = ReadObserver::new();
    let geometry = ReadObserver::new();
    content.track(|| p.track_content());
    geometry.track(|| p.track_geometry());
    content.acknowledge(content.revision());
    geometry.acknowledge(geometry.revision());
    n.notify(&GridChange::CellUpdated { row: 0, col: 0 });
    assert!(content.is_dirty());
    assert!(!geometry.is_dirty());
    content.acknowledge(content.revision());
    n.notify(&GridChange::GeometryChanged);
    assert!(!content.is_dirty());
    assert!(geometry.is_dirty());
}

#[test]
fn clones_share_channels_beyond_creator_scope_and_release_them_on_drop() {
    SignalRuntime::flush();
    let baseline = SignalRuntime::signal_count();
    let scope = SignalScope::new();
    let p = scope.run(Notifier::<ListChange>::new);
    let alias = p.clone();
    let observer = ReadObserver::new();
    let reads = p.reactivity();
    scope.run(|| observer.track(|| reads.track_content()));
    observer.acknowledge(observer.revision());
    drop(scope);
    drop(p);
    drop(reads);
    alias.notify(&ListChange::Updated { start: 0, len: 1 });
    assert!(observer.is_dirty());
    drop(observer);
    drop(alias);
    SignalRuntime::flush();
    assert_eq!(SignalRuntime::signal_count(), baseline);
}

#[test]
fn model_publishes_before_precise_listeners_and_preserves_reentrant_order() {
    let model = Rc::new(VecModel::from(vec![1]));
    let observer = Rc::new(ReadObserver::new());
    observer.track(|| model.len());
    observer.acknowledge(observer.revision());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _subscription = model.subscribe({
        let model = Rc::downgrade(&model);
        let observer = observer.clone();
        let seen = seen.clone();
        move |change: &ListChange| {
            assert!(observer.is_dirty(), "publication precedes precise delivery");
            let ListChange::Inserted { start, .. } = change else {
                panic!("unexpected event")
            };
            seen.borrow_mut().push(*start);
            if *start == 1 {
                model.upgrade().unwrap().push(3);
            }
        }
    });
    model.push(2);
    assert_eq!(*seen.borrow(), vec![1, 2]);
    assert_eq!(model.len(), 3);
}

#[test]
fn raw_read_does_not_leak_a_dependency_past_the_model_boundary() {
    let model = Rc::new(VecModel::from(vec![1]));
    let runs = Rc::new(Cell::new(0));
    let value = derived({
        let model = model.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            model.item_untracked(0)
        }
    });
    assert_eq!(value.get(), Some(1));
    let before = runs.get();
    model.push(2);
    SignalRuntime::settle_derived();
    assert_eq!(runs.get(), before);
}

#[test]
fn raw_range_item_does_not_track_length_through_its_helper() {
    let model = openapp_model::RangeModel::new(10..20);
    let observer = ReadObserver::new();
    let before = SignalRuntime::signal_count();
    observer.track(|| assert_eq!(model.item_untracked(2), Some(12)));
    assert_eq!(SignalRuntime::signal_count(), before);
}
