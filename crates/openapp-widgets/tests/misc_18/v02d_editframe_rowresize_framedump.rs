//! V02-D framedump — the owner live-play round-2 deliverables, LOOKED at.
//!
//! Dumps a PNG per transition so a human can LOOK:
//!  • the EDITING-CELL heavy square frame (ruling 2 — the borderless-white-patch
//!    fix): a live edit now reads as a spreadsheet cell being edited;
//!  • a ROW RESIZE (ruling 4): a row-header divider drag grows the row, and the
//!    cells / gridlines / row-number labels move together.
//!
//! Single `HeadlessHarness` per process (nextest isolates each `#[test]`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Modifiers, MouseButton};
use openapp_widget::WidgetApp;
use openapp_widgets::SheetView;

use common::on_main;

const CELL_W: f32 = 80.0;
const CELL_H: f32 = 20.0;
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

const VIEWPORT: Size = Size {
    width: 420.0,
    height: 220.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("v02d_framedumps");
    std::fs::create_dir_all(&d).ok();
    d
}

fn cell_center(row: usize, col: usize) -> Point {
    Point::new(
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W * 0.5,
        COL_HEADER_H + row as f32 * CELL_H + CELL_H * 0.5,
    )
}

#[test]
fn framedump_v02d_editframe_and_row_resize() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let model = SparseGridModel::new();
        model.set_cell(CellAddr::new(2, 2), CellContent::Value(CellValue::Int(11)));
        model.set_cell(CellAddr::new(2, 3), CellContent::Value(CellValue::Int(22)));
        model.set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(33)));
        let sheet = SheetView::new(model);
        let app = WidgetApp::new_once(move || WidgetApp::root(sheet));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        let dir = dumpdir();

        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02d_framedumps/00_baseline")
            .expect("scenario dump");

        // ── Ruling 2 — the editing-cell heavy frame. ──
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(2, 2);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = "5";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
            harness.tick()
        };
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02d_framedumps/01_editing_heavy_frame")
            .expect("scenario dump");

        // Commit so no edit is live for the row-resize dump.
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Enter,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            harness.tick()
        };
        harness.tick();

        // ── Ruling 4 — a row-header divider drag grows row 2 by +26px. ──
        let press = Point::new(
            ROW_HEADER_W * 0.5,
            COL_HEADER_H + 3.0 * CELL_H, // row-2 trailing (bottom) divider
        );
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = press;
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x, press.y + 26.0);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x, press.y + 26.0);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02d_framedumps/02_row_resized")
            .expect("scenario dump");

        for name in [
            "00_baseline/frame.png",
            "01_editing_heavy_frame/frame.png",
            "02_row_resized/frame.png",
        ] {
            let p = dir.join(name);
            assert!(
                std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false),
                "framedump {name} must be written non-empty"
            );
        }
    });
}
