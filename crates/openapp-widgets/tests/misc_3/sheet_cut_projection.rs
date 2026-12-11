//! Application-owned cut delegates without destroying grid values.
use crate::common::on_main;
use crate::sheet_policy;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{clipboard, Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::SheetView;
use std::rc::Rc;
#[test]
fn grid_cut_delegates_clipboard_ownership_and_never_clears_source_cells() {
    on_main(|| {
        clipboard::with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("source".into())),
            );
            let count = Signal::new(0usize);
            let calls = count.clone();
            let grid = model.clone();
            let app = WidgetApp::new(move || {
                let n = calls.clone();
                WidgetApp::root(
                    SheetView::from_shared_model(grid.clone())
                        .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::cut(
                            move |selection| {
                                assert_eq!(selection.active().row, 0);
                                assert_eq!(selection.active().col, 0);
                                n.update(|n| *n += 1);
                                Some("application cut".into())
                            },
                        )))
                        .width(400.0)
                        .height(220.0),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 280.0,
            })
            .unpainted()
            .install(app);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let cell = h
                .find(openapp_platform::query::Query::role(AxRole::Cell, None))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
                .unwrap();
            h.click_hit(&cell);
            {
                for _ in 0..3 {
                    h.tick();
                }
            };
            h.chord(
                Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                Key::Character("x".into()),
            );
            {
                for _ in 0..3 {
                    h.tick();
                }
            };
            assert_eq!(count.peek(), 1);
            assert_eq!(Clipboard::get_text().as_deref(), Some("application cut"));
            assert_eq!(
                model.cell(CellAddr::new(0, 0)),
                Some(CellContent::Value(CellValue::Text("source".into())))
            );
        })
    });
}
