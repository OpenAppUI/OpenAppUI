use openapp_model::{EditError, EditStore};
use openapp_test_worker::on_main;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn previews_coalesce_and_cancel_serializes_other_writers() {
    on_main(|| {
        let store = EditStore::new(vec![(1, 10), (2, 20)], 8);
        let mut drag = store.begin("Move objects").unwrap();
        for _ in 0..10 {
            drag.preview(|objects| {
                for (_, x) in objects {
                    *x += 1;
                }
            });
        }
        assert_eq!(store.value_signal().peek(), vec![(1, 20), (2, 30)]);
        assert_eq!(store.edit("Delete", |m| m.clear()), Err(EditError::Busy));
        assert_eq!(store.undo(), Err(EditError::Busy));
        assert_eq!(store.redo(), Err(EditError::Busy));
        assert!(matches!(store.checkpoint(), Err(EditError::Busy)));
        assert!(!store.binding("Write").set_if_changed(vec![]));
        assert!(store.status_signal().peek().dirty);
        drag.cancel();
        assert_eq!(store.value_signal().peek(), vec![(1, 10), (2, 20)]);
        assert!(!store.status_signal().peek().dirty);
        let mut drag = store.begin("Move objects").unwrap();
        drag.preview(|m| {
            m[0].1 = 30;
            m[1].1 = 40;
        });
        drag.preview(|m| {
            m[0].1 = 31;
            m[1].1 = 41;
        });
        assert!(drag.commit());
        assert_eq!(
            store.status_signal().peek().undo_label.as_deref(),
            Some("Move objects")
        );
        assert!(store.undo().unwrap());
        assert_eq!(store.value_signal().peek(), vec![(1, 10), (2, 20)]);
        assert!(!store.undo().unwrap());
        store.redo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![(1, 31), (2, 41)]);
    });
}

#[test]
fn no_op_and_cancel_preserve_redo_but_branching_does_not_reuse_saved_identity() {
    on_main(|| {
        let store = EditStore::new(0, 8);
        store.edit("One", |v| *v = 1).unwrap();
        let saved = store.checkpoint().unwrap();
        store.acknowledge_saved(&saved).unwrap();
        store.undo().unwrap();
        {
            let mut t = store.begin("No-op").unwrap();
            t.preview(|v| *v = 2);
            t.preview(|v| *v = 0);
            assert!(!t.commit());
        }
        {
            let mut t = store.begin("Cancel").unwrap();
            t.preview(|v| *v = 3);
        }
        assert_eq!(
            store.status_signal().peek().redo_label.as_deref(),
            Some("One")
        );
        store.redo().unwrap();
        assert!(!store.status_signal().peek().dirty);
        store.undo().unwrap();
        store.edit("Branch", |v| *v = 2).unwrap();
        store.acknowledge_saved(&saved).unwrap();
        assert!(store.status_signal().peek().dirty);
        assert!(!store.redo().unwrap());
    });
}

#[test]
fn checkpoint_is_exact_and_foreign_or_delayed_saves_do_not_clean_new_edits() {
    on_main(|| {
        let store = EditStore::new(vec![1, 2, 3], 2);
        store
            .edit("Delete", |v| {
                v.remove(1);
            })
            .unwrap();
        let saving = store.checkpoint().unwrap();
        let worker = std::thread::spawn(move || {
            assert_eq!(saving.value(), &vec![1, 3]);
            saving // successful storage completion returns the exact token
        });
        store.edit("Insert", |v| v.push(4)).unwrap();
        let saving = worker.join().unwrap();
        store.acknowledge_saved(&saving).unwrap();
        assert_eq!(saving.value(), &vec![1, 3]);
        assert!(store.status_signal().peek().dirty);
        store.undo().unwrap();
        assert!(!store.status_signal().peek().dirty);
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![1, 2, 3]);
        assert!(store.status_signal().peek().dirty);
        let other = EditStore::new(vec![1], 2);
        assert_eq!(
            other.acknowledge_saved(&saving),
            Err(EditError::ForeignCheckpoint)
        );
        let mut preview = store.begin("Preview").unwrap();
        preview.preview(|v| v.clear());
        store.acknowledge_saved(&saving).unwrap();
        assert!(store.status_signal().peek().dirty);
        preview.cancel();
        assert!(store.status_signal().peek().dirty);
    });
}

#[test]
fn capacity_and_zero_capacity_keep_dirty_tracking_correct() {
    on_main(|| {
        for capacity in [0, 1, 3] {
            let store = EditStore::new(0, capacity);
            for n in 1..=5 {
                store.edit("Set", |v| *v = n).unwrap();
            }
            let saved = store.checkpoint().unwrap();
            store.acknowledge_saved(&saved).unwrap();
            assert!(!store.status_signal().peek().dirty);
            for _ in 0..capacity {
                assert!(store.undo().unwrap());
            }
            assert!(!store.undo().unwrap());
            assert_eq!(store.value_signal().peek(), 5 - capacity as i32);
            for _ in 0..capacity {
                assert!(store.redo().unwrap());
            }
            assert!(!store.status_signal().peek().dirty);
        }
    });
}

#[test]
fn panic_cancels_lease_and_reentrant_edits_are_rejected() {
    on_main(|| {
        let store = EditStore::new(7, 8);
        let result = catch_unwind(AssertUnwindSafe(|| {
            store
                .edit("Panic", |v| {
                    *v = 99;
                    assert_eq!(store.edit("Nested", |v| *v = 10), Err(EditError::Busy));
                    panic!("abort edit");
                })
                .unwrap();
        }));
        assert!(result.is_err());
        assert_eq!(store.value_signal().peek(), 7);
        assert!(!store.status_signal().peek().busy);
        assert!(!store.status_signal().peek().dirty);
        assert!(store.edit("After panic", |v| *v = 8).unwrap());
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut t = store.begin("Drag").unwrap();
            t.preview(|v| *v = 20);
            t.preview(|_| panic!("abort preview"));
        }));
        assert!(result.is_err());
        assert_eq!(store.value_signal().peek(), 8);
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), 7);
    });
}

#[test]
fn projected_inspector_writes_preserve_siblings_and_can_be_undone_independently() {
    on_main(|| {
        let store = EditStore::new((10, 20), 8);
        let x = store.binding("X").project(|v| v.0, |v, x| v.0 = x);
        let y = store.binding("Y").project(|v| v.1, |v, y| v.1 = y);
        x.set_if_changed(30);
        y.set_if_changed(40);
        assert_eq!(store.value_signal().peek(), (30, 40));
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), (30, 20));
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), (10, 20));
        assert!(!x.set_if_changed(10));
        assert_eq!(
            store.status_signal().peek().redo_label.as_deref(),
            Some("X")
        );
    });
}

#[test]
fn compact_commands_validate_inverses_and_mix_with_snapshot_entries() {
    use openapp_model::UndoCommand;
    struct Add(i32);
    impl UndoCommand<Vec<i32>> for Add {
        fn apply(&self, value: &mut Vec<i32>) {
            value[0] += self.0;
        }
        fn undo(&self, value: &mut Vec<i32>) {
            value[0] -= self.0;
        }
    }
    struct Broken;
    impl UndoCommand<Vec<i32>> for Broken {
        fn apply(&self, value: &mut Vec<i32>) {
            value[0] += 5;
        }
        fn undo(&self, _: &mut Vec<i32>) {}
    }
    on_main(|| {
        let store = EditStore::new(vec![1, 2], 8);
        assert_eq!(
            store.execute("Broken", Broken),
            Err(EditError::InvalidCommand)
        );
        assert_eq!(store.value_signal().peek(), vec![1, 2]);
        assert!(!store.status_signal().peek().busy);
        store.execute("Add", Add(4)).unwrap();
        store.edit("Sibling", |v| v[1] = 8).unwrap();
        let mut drag = store.begin("Drag").unwrap();
        drag.preview(|v| v[0] = 11);
        drag.commit_with(Add(6)).unwrap();
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![5, 8]);
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![5, 2]);
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), vec![1, 2]);
        for _ in 0..3 {
            store.redo().unwrap();
        }
        assert_eq!(store.value_signal().peek(), vec![11, 8]);
    });
}

#[test]
fn projected_gesture_leases_reject_competing_and_late_writers() {
    on_main(|| {
        let store = EditStore::new((1, 2), 8);
        let x = store.binding("X").project(|v| v.0, |v, x| v.0 = x);
        let lease = x.begin_edit().unwrap();
        let late = lease.binding().clone();
        assert!(late.set_if_changed(5));
        assert!(late.set_if_changed(9));
        assert!(!x.set_if_changed(22));
        assert!(x.begin_edit().is_none());
        lease.commit();
        assert!(!late.set_if_changed(55));
        store.undo().unwrap();
        assert_eq!(store.value_signal().peek(), (1, 2));
        let lease = x.begin_edit().unwrap();
        lease.binding().set_if_changed(30);
        drop(lease);
        assert_eq!(store.value_signal().peek(), (1, 2));
        assert_eq!(
            store.status_signal().peek().redo_label.as_deref(),
            Some("X")
        );
    });
}
