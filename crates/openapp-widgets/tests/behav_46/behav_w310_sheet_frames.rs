//! Bounded diagnostic grid for preferred viewport and data typography review.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_signals::Signal;
use openapp_style::{FontWeight, Theme};
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{column, container, SheetView};
#[test]
fn sheet_view_diagnostic_frames() {
    on_main(|| {
        for mode in 0..3 {
            let app = WidgetApp::new(move || {
                let model = SparseGridModel::new();
                model.set_cell(
                    CellAddr::new(0, 0),
                    CellContent::Value(CellValue::Text("Sales".into())),
                );
                model.set_cell(
                    CellAddr::new(1, 0),
                    CellContent::Value(CellValue::Text("Berlin".into())),
                );
                model.set_cell(
                    CellAddr::new(1, 1),
                    CellContent::Value(CellValue::Int(1234)),
                );
                let sheet = SheetView::new(model)
                    .row_axis(AxisMetrics::new(30, 20.0))
                    .col_axis(AxisMetrics::new(30, 80.0));
                let sheet = if mode > 0 {
                    sheet.width(360.0).height(260.0)
                } else {
                    sheet
                };
                if mode == 0 {
                    return WidgetApp::root(
                        column()
                            .align(openapp_layout::AlignItems::Start)
                            .child(sheet),
                    );
                }
                let root = container().body(sheet);
                let root = match mode {
                    1 => root
                        .font_family("Georgia")
                        .font_weight(FontWeight::Bold)
                        .letter_spacing(1.0),
                    2 => root.color(openapp_paint::Color::rgb(170, 30, 160)),
                    _ => root,
                };
                WidgetApp::root(root)
            })
            .theme(Signal::new(Theme::light()));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: if mode == 0 { 600.0 } else { 400.0 },
                    height: 300.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if let Ok(dir) = std::env::var("OPENAPP_SHEET_FRAME_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                let path = openapp_widgets_testkit::dump::dump_with_traces(
                    &mut h,
                    &std::path::Path::new(&dir).join(format!("sheet-{mode}")),
                    None,
                )
                .expect("evidence dump")
                .directory
                .join("frame.png");
                assert!(path.metadata().unwrap().len() > 0);
            }
        }
    });
}
