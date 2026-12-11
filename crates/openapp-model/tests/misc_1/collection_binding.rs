use openapp_model::{
    EditError, EditStore, ListChange, ListModel, ModelChannels, ModelPublisher, TableModel,
    VecModel,
};
use openapp_signals::{derived, SignalRuntime};
use openapp_test_worker::on_main;
use std::{cell::RefCell, rc::Rc};
#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: u64,
    name: String,
    count: u32,
}
fn item(id: u64) -> Item {
    Item {
        id,
        name: format!("Item {id}"),
        count: 0,
    }
}
#[test]
fn model_binding_tracks_and_publishes_one_precise_update_at_latest_position() {
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1), item(2)]));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let observed = changes.clone();
        let _subscription =
            model.subscribe(move |change: &ListChange| observed.borrow_mut().push(change.clone()));
        let binding = model.keyed(|i| i.id).item(1);
        let name = binding
            .present_or(item(1))
            .project(|i| i.name.clone(), |i, v| i.name = v);
        let tracked = name.clone();
        let text = derived(move || tracked.get());
        model.move_item(0, 1);
        changes.borrow_mut().clear();
        assert!(name.set_if_changed("Edited".into()));
        assert_eq!(
            *changes.borrow(),
            vec![ListChange::Updated { start: 1, len: 1 }]
        );
        assert_eq!(model.item(0), Some(item(2)));
        assert_eq!(model.item(1).unwrap().name, "Edited");
        SignalRuntime::flush();
        assert_eq!(text.peek(), "Edited");
        changes.borrow_mut().clear();
        assert!(!name.set_if_changed("Edited".into()));
        assert!(changes.borrow().is_empty());
        assert!(!binding.set_if_changed(None));
        assert!(!binding.set_if_changed(Some(item(3))));
        model.remove(1);
        changes.borrow_mut().clear();
        assert!(!name.set_if_changed("late".into()));
        assert!(name.begin_edit().is_none());
        assert!(changes.borrow().is_empty());
        model.push(item(1));
        model.push(item(1));
        assert!(binding.peek().is_none());
        assert!(!name.set_if_changed("ambiguous".into()));
    });
}
#[test]
fn owner_lease_is_exclusive_and_undo_cannot_revive_expired_item_writers() {
    on_main(|| {
        let store = EditStore::new(vec![item(1), item(2)], 8);
        let address = store.binding("Rename").item_by_key(1, |i| i.id);
        let name = address
            .present_or(item(1))
            .project(|i| i.name.clone(), |i, v| i.name = v);
        let edit = name.begin_edit().unwrap();
        let late = edit.binding().clone();
        late.set_if_changed("Preview".into());
        assert_eq!(
            store.edit("Delete", |items| {
                items.remove(0);
            }),
            Err(EditError::Busy)
        );
        edit.cancel();
        assert_eq!(store.value_signal().peek(), vec![item(1), item(2)]);
        let edit = name.begin_edit().unwrap();
        edit.binding().set_if_changed("One".into());
        edit.binding().set_if_changed("Two".into());
        edit.commit();
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![item(1), item(2)]);
        assert!(!store.undo().unwrap());
        store
            .edit("Delete", |items| {
                items.remove(0);
            })
            .unwrap();
        assert!(address.peek().is_none());
        assert!(!name.set_if_changed("deleted".into()));
        store.undo().unwrap();
        assert_eq!(address.peek(), Some(item(1)));
        assert!(!late.set_if_changed("expired".into()));
        assert!(name.set_if_changed("Restored entity".into()));
    });
}
#[test]
fn model_field_projection_preserves_reentrant_sibling_updates_and_deletion() {
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1), item(2)]));
        let name = model
            .keyed(|i| i.id)
            .item(1)
            .present_or(item(1))
            .project(|i| i.name.clone(), |i, v| i.name = v);
        assert!(name.update_if_changed(|value| {
            model.update(
                0,
                Item {
                    count: 42,
                    ..item(1)
                },
            );
            *value = "nested".into();
        }));
        assert_eq!(model.item(0).unwrap().count, 42);
        assert!(!name.update_if_changed(|value| {
            model.remove(0);
            *value = "late".into();
        }));
        assert_eq!(model.item(0), Some(item(2)));
    });
}

#[test]
fn reentrant_equality_cannot_redirect_a_model_write_to_a_stale_index() {
    use std::cell::Cell;
    #[derive(Clone)]
    struct Reentrant {
        id: u64,
        name: String,
        comparisons: Rc<Cell<usize>>,
        #[allow(clippy::type_complexity)]
        hook: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    }
    impl PartialEq for Reentrant {
        fn eq(&self, other: &Self) -> bool {
            let count = self.comparisons.get() + 1;
            self.comparisons.set(count);
            if count == 2 {
                let hook = self.hook.borrow_mut().take();
                if let Some(hook) = hook {
                    hook();
                }
            }
            self.id == other.id && self.name == other.name
        }
    }
    on_main(|| {
        let comparisons = Rc::new(Cell::new(0));
        let hook = Rc::new(RefCell::new(None));
        let first = Reentrant {
            id: 1,
            name: "first".into(),
            comparisons,
            hook: hook.clone(),
        };
        let second = Reentrant {
            id: 2,
            name: "second".into(),
            ..first.clone()
        };
        let model = Rc::new(VecModel::from(vec![first.clone(), second]));
        let weak = Rc::downgrade(&model);
        *hook.borrow_mut() = Some(Box::new(move || weak.upgrade().unwrap().move_item(0, 1)));
        let binding = model.keyed(|i| i.id).item(1);
        assert!(!binding.set_if_changed(Some(Reentrant {
            name: "candidate".into(),
            ..first
        })));
        assert_eq!(model.item(0).unwrap().name, "second");
        assert_eq!(model.item(1).unwrap().name, "first");
    });
}

#[test]
fn shared_index_avoids_collection_scans_and_clones_for_reads_and_field_edits() {
    use std::cell::Cell;
    #[derive(Debug)]
    struct Counted {
        id: u64,
        value: u64,
        clones: Rc<Cell<usize>>,
    }
    impl Clone for Counted {
        fn clone(&self) -> Self {
            self.clones.set(self.clones.get() + 1);
            Self {
                id: self.id,
                value: self.value,
                clones: self.clones.clone(),
            }
        }
    }
    impl PartialEq for Counted {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id && self.value == other.value
        }
    }
    on_main(|| {
        let clones = Rc::new(Cell::new(0));
        let calls = Rc::new(Cell::new(0));
        let model = Rc::new(VecModel::from(
            (0..10_000)
                .map(|id| Counted {
                    id,
                    value: 0,
                    clones: clones.clone(),
                })
                .collect::<Vec<_>>(),
        ));
        let observed = calls.clone();
        let keyed = model.keyed(move |item| {
            observed.set(observed.get() + 1);
            item.id
        });
        let binding = keyed.item(42);
        assert_eq!(calls.get(), 0, "unused indexes are lazy");
        assert_eq!(binding.peek().unwrap().id, 42);
        assert_eq!(calls.get(), 10_000);
        clones.set(0);
        calls.set(0);
        for id in 0..1_000 {
            assert_eq!(keyed.clone().item(id).peek().unwrap().id, id);
        }
        assert_eq!(calls.get(), 0, "all bindings share one index");
        assert_eq!(clones.get(), 1_000, "only the addressed items are cloned");
        clones.set(0);
        assert!(binding.set_if_changed(Some(Counted {
            id: 42,
            value: 9,
            clones: clones.clone()
        })));
        assert!(
            calls.get() <= 2,
            "ordinary edits must not rescan: {}",
            calls.get()
        );
        assert!(
            clones.get() <= 4,
            "ordinary edits must not clone the collection"
        );
        calls.set(0);
        assert_eq!(keyed.item(42).peek().unwrap().value, 9);
        assert_eq!(calls.get(), 0, "payload edits keep the index warm");
        model.move_item(42, 999);
        assert_eq!(calls.get(), 0, "structural rebuild stays lazy");
        assert_eq!(binding.peek().unwrap().value, 9);
        assert_eq!(calls.get(), 10_000);
        assert_eq!(keyed.item(43).peek().unwrap().id, 43);
        assert_eq!(calls.get(), 10_000, "one rebuild shared across addresses");
    });
}

#[test]
fn shared_index_handles_identity_changes_duplicates_and_all_structural_mutators() {
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1), item(2), item(3)]));
        let keyed = model.keyed(|i| i.id);
        let one = keyed.item(1);
        assert_eq!(one.peek(), Some(item(1)));
        model.update(1, item(1));
        assert!(
            one.peek().is_none(),
            "duplicate introduced by direct owner update"
        );
        assert!(one.begin_edit().is_none());
        model.update(0, item(4));
        assert_eq!(
            one.peek(),
            Some(item(1)),
            "duplicate resolution restores unique address"
        );
        model.insert(0, item(5));
        assert_eq!(one.peek(), Some(item(1)));
        model.remove(1);
        assert_eq!(one.peek(), Some(item(1)));
        model.move_item(1, 0);
        assert_eq!(one.peek(), Some(item(1)));
        model.truncate(1);
        assert_eq!(one.peek(), Some(item(1)));
        assert!(keyed.item(3).peek().is_none());
        model.clear();
        assert!(one.peek().is_none());
        model.push(item(1));
        assert_eq!(one.peek(), Some(item(1)));
    });
}

#[test]
fn reads_before_index_listener_and_during_nested_notifications_use_live_positions() {
    use std::cell::Cell;
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1), item(2), item(3)]));
        let address = Rc::new(RefCell::new(
            None::<openapp_signals::SignalBinding<Option<Item>>>,
        ));
        let seen = address.clone();
        let weak = Rc::downgrade(&model);
        let nested = Rc::new(Cell::new(false));
        let guard = nested.clone();
        // Register before the index. Its cached revision is stale here.
        let _sub = model.subscribe(move |_| {
            let binding = seen.borrow().as_ref().unwrap().clone();
            if !guard.replace(true) {
                weak.upgrade().unwrap().move_item(0, 2);
            }
            assert_eq!(binding.peek().unwrap().id, 1);
        });
        let keyed = model.keyed(|i| i.id);
        let binding = keyed.item(1);
        assert_eq!(binding.peek(), Some(item(1)));
        *address.borrow_mut() = Some(binding.clone());
        model.move_item(0, 1);
        assert_eq!(binding.peek(), Some(item(1)));
        assert!(binding.set_if_changed(Some(Item {
            name: "correct".into(),
            ..item(1)
        })));
        assert_eq!(model.item(0).unwrap().name, "correct");
        assert_eq!(model.item(1), Some(item(3)));
        // Explicitly release this test listener's holder (not part of index ownership).
        address.borrow_mut().take();
    });
}

#[test]
fn shared_index_drops_with_last_binding_and_never_revives_expired_writers() {
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1)]));
        let notifier = model.notifier();
        assert_eq!(notifier.listener_count(), 0);
        let weak = Rc::downgrade(&model);
        let keyed = model.keyed(|i| i.id);
        let binding = keyed.item(1);
        assert_eq!(notifier.listener_count(), 1);
        let edit = binding.begin_edit().unwrap();
        let late = edit.binding().clone();
        edit.cancel();
        model.clear();
        model.push(item(1));
        assert!(!late.set_if_changed(Some(Item {
            name: "late".into(),
            ..item(1)
        })));
        drop(late);
        drop(keyed);
        drop(model);
        assert!(weak.upgrade().is_some(), "address retains its owner");
        assert_eq!(binding.peek(), Some(item(1)));
        drop(binding);
        assert_eq!(
            notifier.listener_count(),
            0,
            "last address unregisters immediately"
        );
        assert!(
            weak.upgrade().is_none(),
            "subscription must not form a reference cycle"
        );
    });
}

#[test]
fn reentrant_key_extraction_never_installs_a_stale_index() {
    use std::cell::Cell;
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1), item(2)]));
        let weak = Rc::downgrade(&model);
        let once = Cell::new(true);
        // Key functions are required to be pure; even a violation must not
        // install stale coordinates or redirect a write.
        let keyed = model.keyed(move |i| {
            if once.replace(false) {
                weak.upgrade().unwrap().remove(0);
            }
            i.id
        });
        assert!(keyed.item(1).peek().is_none());
        assert_eq!(keyed.item(2).peek(), Some(item(2)));
        assert!(!keyed.item(1).set_if_changed(Some(item(1))));
        assert_eq!(model.item(0), Some(item(2)));
    });
}

#[test]
fn panicking_key_extraction_leaves_index_rebuildable() {
    use std::{
        cell::Cell,
        panic::{catch_unwind, AssertUnwindSafe},
    };
    on_main(|| {
        let model = Rc::new(VecModel::from(vec![item(1)]));
        let fail = Rc::new(Cell::new(false));
        let flag = fail.clone();
        let keyed = model.keyed(move |i| {
            assert!(!flag.replace(false), "key callback failed");
            i.id
        });
        let binding = keyed.item(1);
        assert_eq!(binding.peek(), Some(item(1)));
        model.insert(0, item(2));
        fail.set(true);
        assert!(catch_unwind(AssertUnwindSafe(|| binding.peek())).is_err());
        assert_eq!(binding.peek(), Some(item(1)));
        assert!(binding.set_if_changed(Some(Item {
            name: "right row".into(),
            ..item(1)
        })));
        assert_eq!(model.item(0), Some(item(2)));
        assert_eq!(model.item(1).unwrap().name, "right row");
    });
}

#[test]
fn reused_index_preserves_selection_first_match_and_sparse_range_counts() {
    use openapp_model::{KeyOrder, OrderSnapshot};
    let order = OrderSnapshot::indexed(vec![Some(7), None, Some(9), Some(7)]);
    assert_eq!(order.position(&7), Some(0));
    assert_eq!(order.position(&9), Some(2));
    assert_eq!(order.position(&8), None);
    assert_eq!(order.key_at(1), None);
    assert_eq!(order.key_at(3), Some(7));
    assert_eq!(order.count_keys(0, 3), 3);
    assert_eq!(order.count_keys(1, 2), 1);
}

#[test]
fn typed_rows_share_index_guards_publication_and_lifecycle() {
    use openapp_model::{ModelRow, RowsModel, TableChange};
    use std::cell::Cell;
    #[derive(Clone, Debug, PartialEq, ModelRow)]
    struct Row {
        id: u32,
        name: String,
        count: u32,
    }
    on_main(|| {
        let rows = Rc::new(RowsModel::from(
            (0..1000)
                .map(|id| Row {
                    id,
                    name: id.to_string(),
                    count: 0,
                })
                .collect::<Vec<_>>(),
        ));
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let keyed = rows.keyed(move |r| {
            observed.set(observed.get() + 1);
            r.id
        });
        let address = keyed.item(1);
        let initial = address.peek().unwrap();
        assert_eq!(calls.get(), 1000);
        let name = address
            .present_or(initial.clone())
            .project(|r| r.name.clone(), |r, v| r.name = v);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let seen = changes.clone();
        let _sub = rows.subscribe(move |c| seen.borrow_mut().push(c.clone()));
        calls.set(0);
        assert!(name.set_if_changed("Edited".into()));
        assert!(
            calls.get() <= 2,
            "table payload edits keep the shared index warm"
        );
        assert_eq!(
            *changes.borrow(),
            vec![TableChange::RowsUpdated { start: 1, len: 1 }]
        );
        let tracked_rows = rows.clone();
        let tracked = derived(move || tracked_rows.row(1).unwrap().name);
        rows.move_row(1, 5).unwrap();
        assert_eq!(address.peek().unwrap().name, "Edited");
        assert!(name.update_if_changed(|value| {
            let mut latest = rows.row_untracked(5).unwrap();
            latest.count = 42;
            rows.update(5, latest).unwrap();
            *value = "Sibling preserved".into();
        }));
        assert_eq!(rows.row_untracked(5).unwrap().count, 42);
        SignalRuntime::flush();
        assert_eq!(tracked.peek(), "2");
        let edit = name.begin_edit().unwrap();
        let late = edit.binding().clone();
        edit.cancel();
        let removed = rows.remove(5).unwrap();
        assert!(!name.set_if_changed("missing".into()));
        assert!(name.begin_edit().is_none());
        rows.push(removed.clone());
        assert!(!late.set_if_changed("expired".into()));
        rows.push(removed);
        assert!(address.peek().is_none());
        rows.remove(rows.row_count() - 1).unwrap();
        assert!(address.peek().is_some());
        assert!(!address.set_if_changed(Some(Row {
            id: 9999,
            ..initial
        })));
        rows.clear();
        assert!(address.peek().is_none());
    });
}

#[test]
fn typed_row_moves_are_atomic_validated_and_publish_once() {
    use openapp_model::{ModelRow, RowsModel, TableChange};
    #[derive(Clone, Debug, PartialEq, ModelRow)]
    struct Row {
        id: u32,
    }
    on_main(|| {
        let rows = RowsModel::from(vec![Row { id: 1 }, Row { id: 2 }]);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let seen = changes.clone();
        let _sub = rows.subscribe(move |c| seen.borrow_mut().push(c.clone()));
        assert!(rows.move_row(0, 8).is_err());
        assert!(rows.move_row(8, 0).is_err());
        rows.move_row(0, 0).unwrap();
        assert!(changes.borrow().is_empty());
        assert_eq!(rows.row_untracked(0), Some(Row { id: 1 }));
        rows.move_row(0, 1).unwrap();
        assert_eq!(*changes.borrow(), vec![TableChange::Reset]);
        assert_eq!(rows.row_untracked(0), Some(Row { id: 2 }));
        assert_eq!(rows.row_untracked(1), Some(Row { id: 1 }));
    });
}
