//! Mounted TableView model-read dependencies retire with the runtime; no precise model listener is owned by the view.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_widget::Renderable;
use openapp_widgets::table_view;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// A test-local TableModel over the public TableSubstrate, Clone + Rc-backed so a
// witness can read `listener_count()` on the SAME registry the mounted TableView
// subscribes to (the TableSubstrate is the exact wiring a real table model
// performs — `table.rs:283`).
#[derive(Clone)]
struct LeakModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl LeakModel {
    fn new(rows: usize) -> Self {
        let columns = vec![ColumnSpec::new(Col::A, "A", ColumnWidth::Fixed(100.0))];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
    fn listener_count(&self) -> usize {
        self.notifier.listener_count()
    }
}
impl TableModel for LeakModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        if row < self.rows {
            Some(row)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for LeakModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

#[test]
fn bt5_model_read_dependencies_retire_on_widget_drop() {
    on_main(|| {
        let model = LeakModel::new(5);
        let owner = openapp_platform::WindowId::MAIN;
        let mut runtime = openapp_widget::Runtime::new(owner);
        let tv = runtime
            .scope_run(|| table_view(model.clone()).cell_template(|_, _, _: &usize| PlainCell));
        let (id, _) = runtime.insert_dyn_scoped(Box::new(tv));
        runtime.set_root(id);
        runtime.layout(openapp_geo::Size {
            width: 220.0,
            height: 200.0,
        });
        runtime.prepare_geometry();
        assert_eq!(
            model.listener_count(),
            0,
            "views do not allocate precise model listeners"
        );
        assert!(
            openapp_signals::SignalRuntime::widget_subscription_count_for(
                Some(owner.raw().get()),
                id
            ) > 0,
            "mounted reads attach normal runtime-owned signal dependencies"
        );
        drop(runtime);
        assert_eq!(
            openapp_signals::SignalRuntime::widget_subscription_count_for(
                Some(owner.raw().get()),
                id
            ),
            0,
            "dropping the runtime retires its model-read subscriptions"
        );
        assert_eq!(model.listener_count(), 0);
    });
}
