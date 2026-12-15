//! V02-F / F2 framedump — the fill-handle grip + drag preview + post-fill,
//! LOOKED at.
//!
//! Dumps a PNG per transition so a human can LOOK:
//!  • the fill GRIP square on the active selection's bottom-right corner;
//!  • the mid-drag PREVIEW outline over the swept target range;
//!  • the POST-FILL state — the source value replicated down the band.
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
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

const VIEWPORT: Size = Size {
    width: 420.0,
    height: 220.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("f2_framedumps");
    std::fs::create_dir_all(&d).ok();
    d
}

fn cell_center(row: usize, col: usize) -> Point {
    Point::new(
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W * 0.5,
        COL_HEADER_H + row as f32 * cell_h() + cell_h() * 0.5,
    )
}
fn cell_br_corner(row: usize, col: usize) -> Point {
    Point::new(
        ROW_HEADER_W + (col + 1) as f32 * CELL_W,
        COL_HEADER_H + (row + 1) as f32 * cell_h(),
    )
}

#[test]
fn framedump_v02f_fill_handle_grip_preview_and_fill() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let model = SparseGridModel::new();
        // A1 = 42, the block the fill replicates down the column.
        model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(42)));
        let sheet = SheetView::new(model).with_fill_handle(true);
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
        openapp_widgets_testkit::dump(&mut harness, "f2_framedumps/00_baseline")
            .expect("scenario dump");

        // ── Select A1 — the grip appears on its bottom-right corner. ──
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(0, 0);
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
                let __w606_input_0 = cell_center(0, 0);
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
        openapp_widgets_testkit::dump(&mut harness, "f2_framedumps/01_grip_on_selection_corner")
            .expect("scenario dump");

        // ── Grab the grip + drag down three rows — the live preview outline. ──
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_br_corner(0, 0);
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
                let __w606_input_0 = cell_center(1, 0);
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
                let __w606_input_0 = cell_center(3, 0);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "f2_framedumps/02_drag_preview_outline")
            .expect("scenario dump");

        // ── Release — the fill commits, A2..A4 = 42, selection covers A1:A4. ──
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(3, 0);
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
        openapp_widgets_testkit::dump(&mut harness, "f2_framedumps/03_after_fill")
            .expect("scenario dump");

        for name in [
            "00_baseline/frame.png",
            "01_grip_on_selection_corner/frame.png",
            "02_drag_preview_outline/frame.png",
            "03_after_fill/frame.png",
        ] {
            let p = dir.join(name);
            assert!(
                std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false),
                "framedump {name} must be written non-empty"
            );
        }
    });
}
