use openapp_signals::{AggregateBinding, AggregateValue, EditSession, EditSessionError, Signal};

#[derive(Clone, Debug, PartialEq)]
struct Object {
    id: u32,
    width: f32,
    visible: bool,
}

#[test]
fn aggregate_preview_reorder_cancel_and_history_preserve_siblings() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new(vec![
            Object {
                id: 1,
                width: 10.,
                visible: true,
            },
            Object {
                id: 2,
                width: 20.,
                visible: false,
            },
            Object {
                id: 3,
                width: 30.,
                visible: true,
            },
        ]);
        let keys = Signal::new(vec![1, 2, 1]);
        let property = AggregateBinding::new(
            rows.clone(),
            keys.read_only(),
            |r| r.id,
            |r| r.width,
            |r, v| r.width = v,
        );
        assert_eq!(property.get(), AggregateValue::Mixed);
        let edit = property.begin_edit();
        edit.preview_with(|width| width + 5.).unwrap();
        edit.preview_with(|width| width + 7.).unwrap();
        assert_eq!(rows.peek()[0].width, 17.);
        assert_eq!(rows.peek()[1].width, 27.);
        edit.preview(50.).unwrap();
        rows.update(|r| {
            r.reverse();
            r.iter_mut().find(|r| r.id == 1).unwrap().visible = false;
        });
        keys.set(vec![3]);
        edit.cancel().unwrap();
        let current = rows.peek();
        assert_eq!(
            current.iter().find(|r| r.id == 1).unwrap(),
            &Object {
                id: 1,
                width: 10.,
                visible: false
            }
        );
        assert_eq!(current.iter().find(|r| r.id == 2).unwrap().width, 20.);
        assert_eq!(property.get(), AggregateValue::Uniform(30.));
        let edit = property.begin_edit();
        edit.preview(90.).unwrap();
        let change = edit.accept().unwrap().unwrap();
        change.undo().unwrap();
        assert_eq!(property.get(), AggregateValue::Uniform(30.));
        change.redo().unwrap();
        assert_eq!(property.get(), AggregateValue::Uniform(90.));
    });
}

#[test]
fn conflicts_never_restore_deleted_objects_or_overwrite_other_writers() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new(1);
        let edit = EditSession::new(value.clone());
        edit.preview(2).unwrap();
        value.set(3);
        assert_eq!(edit.cancel(), Err(EditSessionError::Conflict));
        assert_eq!(value.peek(), 3);
        let rows = Signal::new(vec![Object {
            id: 1,
            width: 10.,
            visible: true,
        }]);
        let keys = Signal::new(vec![1]);
        let property = AggregateBinding::new(
            rows.clone(),
            keys.read_only(),
            |r| r.id,
            |r| r.width,
            |r, v| r.width = v,
        );
        let edit = property.begin_edit();
        edit.preview(20.).unwrap();
        rows.set(vec![]);
        assert_eq!(edit.cancel(), Err(EditSessionError::Conflict));
        assert!(rows.peek().is_empty());
        assert_eq!(property.get(), AggregateValue::Empty);
    });
}

#[test]
fn projected_edit_preserves_concurrent_sibling_changes_and_finishes_once() {
    openapp_test_worker::on_main(|| {
        let state = Signal::new((1, 2));
        let edit = EditSession::new(state.project(|s| s.0, |s, v| s.0 = v));
        edit.preview(8).unwrap();
        state.update(|s| s.1 = 9);
        edit.cancel().unwrap();
        assert_eq!(state.peek(), (1, 9));
        assert_eq!(edit.preview(5), Err(EditSessionError::Finished));
        let noop = EditSession::new(state.clone());
        assert!(noop.accept().unwrap().is_none());
    });
}

#[test]
fn widget_bindings_share_session_completion_and_reject_conflicts() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new((10, 20));
        let edit = EditSession::new(value.project(|v| v.0, |v, next| v.0 = next));
        let alias = edit.clone();
        let binding = alias.binding();
        assert!(binding.set_if_changed(30));
        value.update(|v| v.1 = 40);
        let change = edit.accept().unwrap().unwrap();
        assert!(alias.finished_signal().peek());
        assert!(!binding.set_if_changed(50));
        assert_eq!(
            alias.error_signal().peek(),
            Some(EditSessionError::Finished)
        );
        change.undo().unwrap();
        assert_eq!(value.peek(), (10, 40));
        change.redo().unwrap();
        assert_eq!(value.peek(), (30, 40));

        let edit = EditSession::new(value.clone());
        value.set((90, 40));
        assert!(!edit.binding().set_if_changed((80, 40)));
        assert_eq!(edit.error_signal().peek(), Some(EditSessionError::Conflict));
        assert_eq!(value.peek(), (90, 40));
    });
}

#[test]
fn aggregate_editor_binding_keeps_keys_and_distinguishes_uniform_absence() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new(vec![(1, None::<i32>), (2, None), (3, Some(9))]);
        let selected = Signal::new(vec![1, 2]);
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            |row| row.0,
            |row| row.1,
            |row, value| row.1 = value,
        );
        assert_eq!(property.get(), AggregateValue::Uniform(None));
        let edit = property.begin_edit();
        assert!(edit.binding().set_if_changed(Some(Some(7))));
        assert!(!edit.binding().set_if_changed(None));
        selected.set(vec![3]);
        edit.binding().set_if_changed(Some(None));
        assert_eq!(rows.peek(), vec![(1, None), (2, None), (3, Some(9))]);
        assert!(edit.accept().unwrap().is_none());
        selected.set(vec![]);
        assert_eq!(property.peek(), AggregateValue::Empty);
        assert!(!property.uniform_binding().set_if_changed(Some(Some(8))));
    });
}

#[test]
fn owner_refusal_does_not_accept_preview_cancel_or_history_write() {
    openapp_test_worker::on_main(|| {
        use openapp_signals::SignalBinding;
        use std::{cell::Cell, rc::Rc};
        let value = Signal::new(10);
        let allowed = Rc::new(Cell::new(true));
        let writer = value.clone();
        let guard = allowed.clone();
        let binding = SignalBinding::with_writer(value.read_only(), move |next| {
            guard.get() && writer.set_if_changed(next)
        });
        let edit = EditSession::new(binding.clone());
        allowed.set(false);
        assert_eq!(edit.preview(20), Err(EditSessionError::Rejected));
        assert_eq!(edit.error_signal().peek(), Some(EditSessionError::Rejected));
        assert_eq!(value.peek(), 10);
        allowed.set(true);
        edit.preview(20).unwrap();
        allowed.set(false);
        assert_eq!(edit.cancel(), Err(EditSessionError::Rejected));
        assert!(!edit.finished_signal().peek());
        allowed.set(true);
        let change = edit.accept().unwrap().unwrap();
        allowed.set(false);
        assert_eq!(change.undo(), Err(EditSessionError::Rejected));
        assert_eq!(value.peek(), 20);
        allowed.set(true);
        change.undo().unwrap();
        assert_eq!(value.peek(), 10);
    });
}

#[test]
fn steady_previews_resolve_only_selected_identity_hints() {
    openapp_test_worker::on_main(|| {
        use std::{cell::Cell, rc::Rc};
        // Deliberately lacks Hash/Ord: the optimization must retain Eq-only keys.
        #[derive(Clone, PartialEq, Eq)]
        struct Key(u32);
        let rows = Signal::new((0..1000).map(|id| (id, 0)).collect::<Vec<_>>());
        let selected = Signal::new((900..1000).map(Key).collect::<Vec<_>>());
        let calls = Rc::new(Cell::new(0));
        let counter = calls.clone();
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            move |row| {
                counter.set(counter.get() + 1);
                Key(row.0)
            },
            |row| row.1,
            |row, value| row.1 = value,
        );
        let edit = property.begin_edit();
        calls.set(0);
        edit.preview(7).unwrap();
        // A budget, not an exact implementation count: prevents quadratic lookup
        // from returning while allowing extra validation of selected identities.
        assert!(calls.get() <= 20 * 100, "{} selector calls", calls.get());
        assert!(rows
            .peek()
            .iter()
            .all(|&(id, value)| value == if id >= 900 { 7 } else { 0 }));
        edit.cancel().unwrap();
    });
}

/// PR #230 note 8: live reads and writes of an AggregateBinding resolve the
/// selection once per read (deduplicated keys, validated position hints, one
/// pass over the rows for misses) instead of testing every row against every
/// selected key. Keys stay Eq-only. Budgets bound selector calls AND key
/// comparisons of a steady read for 1000 rows x 100 selected keys.
#[test]
fn steady_live_reads_resolve_only_selected_identity_hints() {
    openapp_test_worker::on_main(|| {
        use std::{cell::Cell, rc::Rc};
        thread_local! {
            static COMPARISONS: Cell<usize> = const { Cell::new(0) };
        }
        // Deliberately lacks Hash/Ord; counts every equality test.
        #[derive(Clone, Debug)]
        struct Key(u32);
        impl PartialEq for Key {
            fn eq(&self, other: &Self) -> bool {
                COMPARISONS.with(|n| n.set(n.get() + 1));
                self.0 == other.0
            }
        }
        impl Eq for Key {}
        let comparisons = || COMPARISONS.with(Cell::get);
        let rows = Signal::new((0..1000).map(|id| (id, 0)).collect::<Vec<_>>());
        // The selection sits at the end of the rows and repeats every key.
        let selected = Signal::new((900..1000).chain(900..1000).map(Key).collect::<Vec<_>>());
        let calls = Rc::new(Cell::new(0));
        let counter = calls.clone();
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            move |row: &(u32, i32)| {
                counter.set(counter.get() + 1);
                Key(row.0)
            },
            |row| row.1,
            |row, value| row.1 = value,
        );
        assert_eq!(property.get(), AggregateValue::Uniform(0));
        let budget = 20 * 100;
        calls.set(0);
        COMPARISONS.with(|n| n.set(0));
        assert_eq!(property.get(), AggregateValue::Uniform(0));
        assert!(calls.get() <= budget, "{} selector calls", calls.get());
        assert!(comparisons() <= budget, "{} key comparisons", comparisons());
        calls.set(0);
        COMPARISONS.with(|n| n.set(0));
        assert!(property.set(4));
        assert!(calls.get() <= budget, "set: {} selector calls", calls.get());
        assert!(
            comparisons() <= budget,
            "set: {} key comparisons",
            comparisons()
        );
        assert!(rows
            .peek()
            .iter()
            .all(|&(id, value)| value == if id >= 900 { 4 } else { 0 }));
        // Hints are revalidated: a reorder still reads and writes the same objects.
        rows.update(|rows| rows.reverse());
        assert_eq!(property.get(), AggregateValue::Uniform(4));
        rows.update(|rows| rows[0].1 = 9);
        assert_eq!(property.get(), AggregateValue::Mixed);
        assert!(property.set(1));
        assert!(rows
            .peek()
            .iter()
            .all(|&(id, value)| value == if id >= 900 { 1 } else { 0 }));
        selected.set(Vec::new());
        assert_eq!(property.get(), AggregateValue::Empty);
    });
}

#[test]
fn cached_selection_addresses_survive_structural_changes_and_history() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new(vec![(1, 10), (2, 20), (3, 30)]);
        let selected = Signal::new(vec![3, 1, 3]);
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            |r| r.0,
            |r| r.1,
            |r, v| r.1 = v,
        );
        let edit = property.begin_edit();
        edit.preview_with(|v| v + 1).unwrap();
        rows.update(|rows| {
            rows.insert(0, (4, 40));
            rows.retain(|r| r.0 != 2);
            rows.reverse();
        });
        edit.preview_with(|v| v + 2).unwrap();
        assert_eq!(rows.peek(), vec![(3, 32), (1, 12), (4, 40)]);
        let change = edit.accept().unwrap().unwrap();
        rows.update(|rows| rows.rotate_left(1));
        change.undo().unwrap();
        assert_eq!(rows.peek(), vec![(1, 10), (4, 40), (3, 30)]);
        rows.update(|rows| rows.reverse());
        change.redo().unwrap();
        assert_eq!(rows.peek(), vec![(3, 32), (4, 40), (1, 12)]);
        // An unrelated replacement at the cached position cannot be edited.
        rows.update(|rows| rows[0] = (5, 50));
        assert_eq!(change.undo(), Err(EditSessionError::Conflict));
        assert_eq!(rows.peek(), vec![(5, 50), (4, 40), (1, 12)]);
    });
}

#[test]
fn previously_missing_selection_keys_are_rechecked() {
    openapp_test_worker::on_main(|| {
        let rows = Signal::new(vec![(1, 10)]);
        let selected = Signal::new(vec![1, 2]);
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            |r| r.0,
            |r| r.1,
            |r, v| r.1 = v,
        );
        let edit = property.begin_edit();
        edit.preview(11).unwrap();
        rows.update(|rows| rows.push((2, 20)));
        assert_eq!(edit.preview(12), Err(EditSessionError::Conflict));
        assert_eq!(rows.peek(), vec![(1, 11), (2, 20)]);
    });
}

#[test]
fn preview_reuses_verified_snapshots_without_rereading_for_widget_result() {
    openapp_test_worker::on_main(|| {
        use openapp_signals::SignalBinding;
        use std::{cell::Cell, rc::Rc};
        let source = Signal::new(vec![1_u32; 1024]);
        let reads = Rc::new(Cell::new(0));
        let count = reads.clone();
        let tracked = source.clone();
        let untracked = source.clone();
        let writer = source.clone();
        let binding = SignalBinding::with_accessors(
            move || tracked.get(),
            move || {
                count.set(count.get() + 1);
                untracked.peek()
            },
            move |value| writer.set_if_changed(value),
        );
        let edit = EditSession::new(binding);
        reads.set(0);
        edit.preview(vec![2; 1024]).unwrap();
        assert!(reads.get() <= 4, "{} owned snapshots", reads.get());
        reads.set(0);
        let widget = edit.binding();
        assert!(widget.set_if_changed(vec![3; 1024]));
        assert!(reads.get() <= 5, "{} owned snapshots", reads.get());
        assert!(!widget.set_if_changed(vec![3; 1024]));
        assert_eq!(source.peek(), vec![3; 1024]);
        edit.cancel().unwrap();
        assert_eq!(source.peek(), vec![1; 1024]);
    });
}

#[test]
fn accepted_history_keeps_the_actual_owner_normalized_value() {
    openapp_test_worker::on_main(|| {
        use openapp_signals::SignalBinding;
        #[derive(Clone, Debug)]
        struct Value {
            number: u32,
            spelling: String,
        }
        impl PartialEq for Value {
            fn eq(&self, other: &Self) -> bool {
                self.number == other.number
            }
        }
        let source = Signal::new(Value {
            number: 1,
            spelling: "canonical 1".into(),
        });
        let writer = source.clone();
        let binding = SignalBinding::with_writer(source.read_only(), move |value: Value| {
            writer.set_if_changed(Value {
                number: value.number,
                spelling: format!("canonical {}", value.number),
            })
        });
        let edit = EditSession::new(binding);
        edit.preview(Value {
            number: 2,
            spelling: "draft two".into(),
        })
        .unwrap();
        assert!(edit.binding().set_if_changed(Value {
            number: 3,
            spelling: "draft three".into()
        }));
        let change = edit.accept().unwrap().unwrap();
        assert_eq!(change.after().spelling, "canonical 3");
        change.undo().unwrap();
        assert_eq!(source.peek().spelling, "canonical 1");
        change.redo().unwrap();
        assert_eq!(source.peek().spelling, "canonical 3");
    });
}

#[test]
fn repeated_preview_avoids_write_reads_but_still_checks_conflicts_and_completion() {
    openapp_test_worker::on_main(|| {
        use openapp_signals::SignalBinding;
        use std::{cell::Cell, rc::Rc};
        let source = Signal::new(1);
        let reads = Rc::new(Cell::new(0));
        let writes = Rc::new(Cell::new(0));
        let tracked = source.clone();
        let untracked = source.clone();
        let writer = source.clone();
        let read_count = reads.clone();
        let write_count = writes.clone();
        let binding = SignalBinding::with_accessors(
            move || tracked.get(),
            move || {
                read_count.set(read_count.get() + 1);
                untracked.peek()
            },
            move |value| {
                write_count.set(write_count.get() + 1);
                writer.set_if_changed(value)
            },
        );
        let edit = EditSession::new(binding);
        reads.set(0);
        edit.preview(1).unwrap();
        assert!(
            reads.get() <= 2,
            "{} snapshots for unchanged value",
            reads.get()
        );
        assert_eq!(writes.get(), 0);
        // Even a request matching the new external value must refuse the conflict.
        source.set(2);
        assert_eq!(edit.preview(2), Err(EditSessionError::Conflict));
        assert_eq!(edit.error_signal().peek(), Some(EditSessionError::Conflict));
        assert_eq!(writes.get(), 0);
        source.set(1);
        edit.preview(1).unwrap();
        assert_eq!(edit.error_signal().peek(), None);
        edit.cancel().unwrap();
        assert_eq!(writes.get(), 0);
        assert_eq!(edit.preview(1), Err(EditSessionError::Finished));
    });
}

#[test]
fn empty_bulk_edit_never_reads_or_clones_the_collection() {
    openapp_test_worker::on_main(|| {
        use openapp_signals::SignalBinding;
        use std::{cell::Cell, rc::Rc};
        let reads = Rc::new(Cell::new(0));
        let count = reads.clone();
        let rows = SignalBinding::with_accessors(
            || vec![(1, 10)],
            move || {
                count.set(count.get() + 1);
                vec![(1, 10)]
            },
            |_| panic!("an empty selection must never reach the owner writer"),
        );
        let selected = Signal::new(Vec::<i32>::new());
        let property =
            AggregateBinding::new(rows, selected.read_only(), |r| r.0, |r| r.1, |r, v| r.1 = v);
        assert!(!property.set(50));
        assert_eq!(reads.get(), 0);
        selected.set(vec![1]);
        assert_eq!(property.peek(), AggregateValue::Uniform(10));
        assert_eq!(reads.get(), 1);
    });
}

#[test]
fn aggregate_handles_share_the_original_snapshot_without_cloning_values() {
    openapp_test_worker::on_main(|| {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        struct Value {
            number: i32,
            clones: Arc<AtomicUsize>,
        }
        impl Clone for Value {
            fn clone(&self) -> Self {
                self.clones.fetch_add(1, Ordering::Relaxed);
                Self {
                    number: self.number,
                    clones: self.clones.clone(),
                }
            }
        }
        impl PartialEq for Value {
            fn eq(&self, other: &Self) -> bool {
                self.number == other.number
            }
        }
        let copies = Arc::new(AtomicUsize::new(0));
        let rows = Signal::new(vec![
            (
                1,
                Value {
                    number: 10,
                    clones: copies.clone(),
                },
            ),
            (
                2,
                Value {
                    number: 20,
                    clones: copies.clone(),
                },
            ),
        ]);
        let selected = Signal::new(vec![1, 2]);
        let property = AggregateBinding::new(
            rows.clone(),
            selected.read_only(),
            |r| r.0,
            |r| r.1.clone(),
            |r, v| r.1 = v,
        );
        let edit = property.begin_edit();
        copies.store(0, Ordering::Relaxed);
        let first = edit.clone();
        let second = first.clone();
        assert_eq!(copies.load(Ordering::Relaxed), 0);
        drop(edit);
        first
            .preview_with(|value| Value {
                number: value.number + 5,
                clones: value.clones.clone(),
            })
            .unwrap();
        second
            .preview_with(|value| Value {
                number: value.number + 7,
                clones: value.clones.clone(),
            })
            .unwrap();
        assert_eq!(
            rows.peek().iter().map(|r| r.1.number).collect::<Vec<_>>(),
            vec![17, 27]
        );
        let change = first.accept().unwrap().unwrap();
        assert!(second.finished_signal().peek());
        assert_eq!(
            change
                .before()
                .iter()
                .map(|(_, v)| v.number)
                .collect::<Vec<_>>(),
            vec![10, 20]
        );
        change.undo().unwrap();
        assert_eq!(
            rows.peek().iter().map(|r| r.1.number).collect::<Vec<_>>(),
            vec![10, 20]
        );
        change.redo().unwrap();
        assert_eq!(
            rows.peek().iter().map(|r| r.1.number).collect::<Vec<_>>(),
            vec![17, 27]
        );
    });
}
