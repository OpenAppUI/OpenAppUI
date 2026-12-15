//! Model reads must participate in ordinary signal tracking without mounted views.
use openapp_model::{ListModel, TableModel};
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widgets_testkit::on_main;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn vec_model_read_updates_existing_derived_without_widget_subscription() {
    on_main(|| {
        let model = Rc::new(openapp_model::VecModel::from(vec![10, 20]));
        let observed = derived({
            let model = model.clone();
            move || (model.len(), model.item(0))
        });
        assert_eq!(observed.get(), (2, Some(10)));
        model.update(0, 42);
        model.push(30);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (3, Some(42)));
    });
}

#[test]
fn conditional_model_reads_detach_inactive_model() {
    on_main(|| {
        let first = Rc::new(openapp_model::VecModel::from(vec![10]));
        let second = Rc::new(openapp_model::VecModel::from(vec![20]));
        let choose_first = Signal::new(true);
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let first = first.clone();
            let second = second.clone();
            let choose_first = choose_first.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                if choose_first.get() {
                    first.item(0)
                } else {
                    second.item(0)
                }
            }
        });
        assert_eq!(observed.get(), Some(10));
        first.update(0, 11);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), Some(11));
        choose_first.set(false);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), Some(20));
        let count = calls.get();
        first.update(0, 12);
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), count, "inactive model dependency is retired");
        second.update(0, 21);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), Some(21));
    });
}

#[test]
fn proxy_chain_publishes_final_indices_to_existing_derived() {
    on_main(|| {
        let source = Rc::new(openapp_model::VecModel::from(vec![1, 2, 3]));
        let mapped = openapp_model::MappedListModel::new(source.clone(), |value: &i32| value * 10);
        let filtered = Rc::new(openapp_model::FilteredListModel::new(
            mapped,
            |value: &i32| *value >= 20,
        ));
        let observed = derived({
            let model = filtered.clone();
            move || {
                (0..model.len())
                    .filter_map(|i| model.item(i))
                    .collect::<Vec<_>>()
            }
        });
        assert_eq!(observed.get(), vec![20, 30]);
        source.update(0, 4);
        source.remove(1);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), vec![40, 30]);
    });
}

struct MutableTable {
    values: RefCell<Vec<i32>>,
    changes: openapp_model::Notifier<openapp_model::TableChange>,
}
impl TableModel for MutableTable {
    type Item = i32;
    type ColumnId = u32;
    fn row_count_untracked(&self) -> usize {
        self.values.borrow().len()
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u32>] {
        &[]
    }
    fn cell_untracked(&self, row: usize, _: u32) -> Option<i32> {
        self.values.borrow().get(row).copied()
    }
}

impl openapp_model::ModelPublisher for MutableTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.changes.clone()
    }
}

#[test]
fn custom_table_notifier_publishes_to_normal_tracked_model_reads() {
    on_main(|| {
        let model = Rc::new(MutableTable {
            values: RefCell::new(vec![10]),
            changes: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        });
        let observed = derived({
            let model = model.clone();
            move || (model.row_count(), model.cell(0, 0))
        });
        assert_eq!(observed.get(), (1, Some(10)));
        model.values.borrow_mut()[0] = 99;
        model
            .changes
            .notify(&openapp_model::TableChange::RowsUpdated { start: 0, len: 1 });
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (1, Some(99)));
    });
}

#[test]
fn coalescing_observation_waits_for_outer_publication_without_tracking_source() {
    on_main(|| {
        let source = Rc::new(openapp_model::VecModel::from(vec![1, 2]));
        let model = Rc::new(openapp_model::CoalescingListModel::new(source.clone()));
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let model = model.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                (model.len(), model.item(0))
            }
        });
        assert_eq!(observed.get(), (2, Some(1)));
        let baseline = calls.get();
        source.update(0, 9);
        source.push(3);
        assert_eq!(model.len(), 3, "data remains immediately readable");
        SignalRuntime::settle_derived();
        assert_eq!(
            calls.get(),
            baseline,
            "outer observer must not subscribe through to source"
        );
        assert_eq!(observed.get(), (2, Some(1)));
        model.flush();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (3, Some(9)));
    });
}

#[test]
fn item_update_does_not_publish_unchanged_list_extent() {
    on_main(|| {
        let model = Rc::new(openapp_model::VecModel::from(vec![1, 2]));
        let calls = Rc::new(Cell::new(0));
        let extent = derived({
            let model = model.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                model.len()
            }
        });
        assert_eq!(extent.get(), 2);
        let baseline = calls.get();
        model.update(0, 9);
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), baseline);
        model.push(3);
        SignalRuntime::settle_derived();
        assert_eq!(extent.get(), 3);
    });
}

#[test]
fn mounted_virtual_list_rebuilds_prepared_rows_after_model_content_publication() {
    on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let rows = Rc::new(RefCell::new(Vec::new()));
        let (widget, model) = runtime.scope_run(|| {
            let model = Rc::new(openapp_model::VecModel::from(vec![1, 2, 3]));
            let built = rows.clone();
            let widget = openapp_widgets::VirtualList::new(model.clone(), move |value, _| {
                built.borrow_mut().push(*value);
                openapp_widgets::text(value.to_string())
            })
            .row_height(24.0);
            (widget, model)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(openapp_geo::Size {
            width: 200.0,
            height: 48.0,
        });
        runtime.prepare_geometry();
        rows.borrow_mut().clear();
        model.update(0, 9);
        // Card `w6-05b2-i` re-point. A row is a MOUNTED node now:
        // the content publication moves the model's revision, the frame's
        // layout reads it and re-mints the band (the row commit).
        openapp_signals::SignalRuntime::flush();
        runtime.drain_pending_signal_dirty();
        runtime.layout(openapp_geo::Size {
            width: 200.0,
            height: 48.0,
        });
        runtime.prepare_geometry();
        assert_eq!(
            rows.borrow().first(),
            Some(&9),
            "same-bounds prepared cache must rebuild from tracked content publication"
        );
        assert!(
            rows.borrow().len() <= 3,
            "the re-mint stays bounded by the band (the visible rows and the overscan)"
        );
    });
}

#[test]
fn proxy_publication_lifetime_ends_without_a_followup_source_notification() {
    on_main(|| {
        let source = Rc::new(openapp_model::VecModel::from(vec![1, 2]));
        let other = Rc::new(openapp_model::VecModel::from(vec![3]));
        // Retain one independently observed proxy throughout the churn below.
        let survivor = Rc::new(openapp_model::MappedListModel::new(
            source.clone(),
            |value: &i32| *value,
        ));
        let survivor_value = derived({
            let survivor = survivor.clone();
            move || survivor.item(0)
        });
        assert_eq!(survivor_value.get(), Some(1));
        SignalRuntime::flush();
        let baseline = SignalRuntime::signal_count();
        for _ in 0..3 {
            let mapped = Rc::new(openapp_model::MappedListModel::new(
                source.clone(),
                |value: &i32| *value,
            ));
            let chained = Rc::new(openapp_model::ChainedListModel::new(
                mapped.clone(),
                other.clone(),
            ));
            let coalesced = Rc::new(openapp_model::CoalescingListModel::new(chained.clone()));
            let observed = derived({
                let mapped = mapped.clone();
                let chained = chained.clone();
                let coalesced = coalesced.clone();
                move || (mapped.len(), chained.len(), coalesced.len())
            });
            assert_eq!(observed.get(), (2, 3, 3));
            assert!(SignalRuntime::signal_count() > baseline);
            drop(observed);
            drop(coalesced);
            drop(chained);
            drop(mapped);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline,
                "tombstoned inner listeners must not retain retired proxy publication cells"
            );
        }
        source.update(0, 9);
        SignalRuntime::settle_derived();
        assert_eq!(survivor_value.get(), Some(9));
    });
}

#[test]
fn table_mints_bounded_rows_once_and_paint_reuses_them() {
    on_main(|| {
        #[derive(Clone)]
        struct Model {
            rows: Rc<RefCell<Vec<i32>>>,
            columns: Vec<openapp_model::ColumnSpec<u32>>,
            changes: openapp_model::Notifier<openapp_model::TableChange>,
        }
        impl TableModel for Model {
            type Item = i32;
            type ColumnId = u32;
            fn row_count_untracked(&self) -> usize {
                self.rows.borrow().len()
            }
            fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u32>] {
                &self.columns
            }
            fn cell_untracked(&self, row: usize, _: u32) -> Option<i32> {
                self.rows.borrow().get(row).copied()
            }
        }

        impl openapp_model::ModelPublisher for Model {
            type Change = openapp_model::TableChange;

            fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
                self.changes.clone()
            }
        }
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let built = Rc::new(RefCell::new(Vec::new()));
        let (widget, model) = runtime.scope_run(|| {
            let model = Model {
                rows: Rc::new(RefCell::new((0..1000).collect())),
                columns: vec![openapp_model::ColumnSpec::new(
                    0,
                    "Value",
                    openapp_model::ColumnWidth::Fixed(180.0),
                )],
                changes: openapp_model::Notifier::<openapp_model::TableChange>::new(),
            };
            let sink = built.clone();
            let widget = openapp_widgets::TableView::new(model.clone()).cell_template(
                move |_, _, value: &i32| {
                    sink.borrow_mut().push(*value);
                    openapp_widgets::container().body(openapp_widgets::text(value.to_string()))
                },
            );
            (widget, model)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(openapp_geo::Size {
            width: 200.0,
            height: 72.0,
        });
        runtime.prepare_geometry();
        assert!(!built.borrow().is_empty());
        assert!(
            built.borrow().len() <= 6,
            "cell construction remains bounded by the viewport, not 1000 rows"
        );
        let count = built.borrow().len();
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        runtime.paint(&mut painter);
        runtime.paint(&mut painter);
        assert_eq!(
            built.borrow().len(),
            count,
            "paint builds no cell: it paints the mounted rows"
        );
        built.borrow_mut().clear();
        model.rows.borrow_mut()[0] = 99;
        model
            .changes
            .notify(&openapp_model::TableChange::RowsUpdated { start: 0, len: 1 });
        // w6-05b2-ii — a table's rows are mounted nodes minted by the layout
        // pass: the frame's layout
        // re-mints the banded rows on the content publication.
        runtime.layout(openapp_geo::Size {
            width: 200.0,
            height: 72.0,
        });
        runtime.prepare_geometry();
        assert_eq!(
            built.borrow().first(),
            Some(&99),
            "content publication re-mints the table's mounted rows"
        );
        // The band is the visible rows plus the overscan (the first frame
        // mints the visible rows; later frames add the overscan), so the bound
        // is the viewport's, as above — never the 1000 rows.
        assert!(
            built.borrow().len() <= 6,
            "the re-mint stays bounded by the viewport's band, not 1000 rows: re-minted {:?}",
            built.borrow()
        );
    });
}
