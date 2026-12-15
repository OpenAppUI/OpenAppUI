//! Model-owned publication acceptance, authored against the existing grid API.
//! Gates assert reactive reads, precise notifications and owner isolation.
use openapp_geo::Size;
use openapp_model::ModelChannels;
use openapp_model::{CellAddr, GridChange, SparseGridModel};
use openapp_signals::{derived, ReadObserver, SignalRuntime, SignalScope};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn control_precise_notifications_follow_committed_values_and_geometry_noops_are_silent() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<u32>::new());
        let changes = Rc::new(RefCell::new(Vec::new()));
        let out = changes.clone();
        let read = Rc::downgrade(&model);
        let _subscription = model.subscribe(move |change| {
            if matches!(change, GridChange::CellUpdated { .. }) {
                assert_eq!(read.upgrade().unwrap().cell(CellAddr::new(0, 0)), Some(7));
            }
            out.borrow_mut().push(change.clone());
        });
        model.set_cell(CellAddr::new(0, 0), 7);
        let content_version = model.model_version();
        model.set_col_width(0, 120.0);
        model.set_col_width(0, 120.0);
        assert_eq!(model.col_width(0), 120.0);
        assert_eq!(
            model.model_version(),
            content_version,
            "geometry retains existing content-version semantics"
        );
        assert_eq!(changes.borrow().len(), 2);
        assert!(matches!(
            changes.borrow()[0],
            GridChange::CellUpdated { row: 0, col: 0 }
        ));
        assert!(matches!(changes.borrow()[1], GridChange::GeometryChanged));
    });
}

#[test]
fn control_deep_clone_has_independent_content_and_geometry() {
    on_main(|| {
        let model = SparseGridModel::<u32>::new();
        model.set_cell(CellAddr::new(0, 0), 7);
        model.set_col_width(0, 120.0);
        let copy = model.deep_clone();
        copy.set_cell(CellAddr::new(0, 0), 9);
        copy.set_col_width(0, 200.0);
        assert_eq!(model.cell(CellAddr::new(0, 0)), Some(7));
        assert_eq!(model.col_width(0), 120.0);
    });
}

#[test]
fn retained_model_derived_cell_read_tracks_content_after_creation_scope_ends() {
    on_main(|| {
        let scope = SignalScope::new();
        let (model, value) = scope.run(|| {
            let model = Rc::new(SparseGridModel::<u32>::new());
            model.set_cell(CellAddr::new(0, 0), 7);
            let read = model.clone();
            let value = derived(move || read.cell(CellAddr::new(0, 0)));
            (model, value)
        });
        drop(scope);
        assert_eq!(value.get(), Some(7));
        model.set_cell(CellAddr::new(0, 0), 9);
        SignalRuntime::settle_derived();
        assert_eq!(value.get(), Some(9));
    });
}

#[test]
fn geometry_reads_track_effective_resize_without_content_invalidation() {
    on_main(|| {
        let model = SparseGridModel::<u32>::new();
        let geometry = ReadObserver::new();
        let content = ReadObserver::new();
        let rev = geometry.revision();
        geometry.track(|| model.with_resize_metadata(|cols, rows| (cols.len(), rows.len())));
        geometry.acknowledge(rev);
        let rev = content.revision();
        content.track(|| model.cell(CellAddr::new(0, 0)));
        content.acknowledge(rev);
        model.set_row_height(0, 36.0);
        assert!(
            geometry.is_dirty(),
            "resize metadata has an actual tracked publication edge"
        );
        assert!(
            !content.is_dirty(),
            "resize cannot dirty content-only readers"
        );
        let rev = geometry.revision();
        geometry.track(|| model.row_height(0));
        geometry.acknowledge(rev);
        model.set_row_height(0, 36.0);
        assert!(
            !geometry.is_dirty(),
            "same effective height produces no revision"
        );
        model.set_cell(CellAddr::new(0, 0), 3);
        assert!(content.is_dirty());
        assert!(
            !geometry.is_dirty(),
            "ordinary content writes cannot dirty resize-only readers"
        );
    });
}

#[test]
fn inserting_rows_updates_derived_address_reads() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<u32>::new());
        model.set_cell(CellAddr::new(0, 0), 7);
        let read = model.clone();
        let value = derived(move || read.cell(CellAddr::new(1, 0)));
        assert_eq!(value.get(), None);
        model.insert_rows(0, 1);
        assert_eq!(
            model.cell(CellAddr::new(1, 0)),
            Some(7),
            "actual structural edit moved content"
        );
        SignalRuntime::settle_derived();
        assert_eq!(value.get(), Some(7));
    });
}

struct ModelReader(Rc<SparseGridModel<u32>>);
impl openapp_widget::Renderable for ModelReader {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.0.cell(CellAddr::new(0, 0));
    }
}
impl openapp_widget::Widget for ModelReader {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn two_windows_subscribe_through_model_reads_and_closed_owner_retires() {
    on_main(|| {
        use openapp_platform::WindowId;
        use openapp_widget::Runtime;
        let model = Rc::new(SparseGridModel::<u32>::new());
        let first_id = WindowId::from_raw(std::num::NonZeroU64::new(0x6101).unwrap());
        let second_id = WindowId::from_raw(std::num::NonZeroU64::new(0x6102).unwrap());
        let mut first = Runtime::new(first_id);
        let mut second = Runtime::new(second_id);
        for runtime in [&mut first, &mut second] {
            let (root, _) = runtime.insert_dyn_scoped(Box::new(ModelReader(model.clone())));
            runtime.set_root(root);
            runtime.tick(
                &[],
                Size {
                    width: 100.0,
                    height: 100.0,
                },
                &mut openapp_widgets_testkit::MockPainter::new(),
            );
        }
        SignalRuntime::flush();
        model.set_cell(CellAddr::new(0, 0), 7);
        assert!(SignalRuntime::owner_has_pending_widget_dirty(
            first_id.raw().get()
        ));
        assert!(SignalRuntime::owner_has_pending_widget_dirty(
            second_id.raw().get()
        ));
        drop(first);
        assert!(!SignalRuntime::owner_has_pending_widget_dirty(
            first_id.raw().get()
        ));
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(second_id.raw().get()),
            "other window's owed work survives closure"
        );
        second.tick(
            &[],
            Size {
                width: 100.0,
                height: 100.0,
            },
            &mut openapp_widgets_testkit::MockPainter::new(),
        );
        model.set_cell(CellAddr::new(0, 0), 9);
        assert!(!SignalRuntime::owner_has_pending_widget_dirty(
            first_id.raw().get()
        ));
        assert!(SignalRuntime::owner_has_pending_widget_dirty(
            second_id.raw().get()
        ));
    });
}
