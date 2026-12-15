//! F1 pointer-selection FRAMEDUMP — the wash must be VISIBLE through the real
//! partial-repaint surface. Dumps PNGs at each transition so a human (and the
//! maker) can LOOK: a live drag GROWS the wash block per intermediate move; a
//! Cmd+click leaves TWO separated washed cells; Cmd+A washes the whole visible
//! window; a column-header click washes a whole column.
//!
//! Single `HeadlessHarness` per process (nextest isolates each `#[test]`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Key, Modifiers, MouseButton};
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
    width: 460.0,
    height: 260.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("f1_framedumps");
    std::fs::create_dir_all(&d).ok();
    d
}

fn seed_model() -> SparseGridModel {
    let model = SparseGridModel::new();
    for r in 0..12u32 {
        for c in 0..8u32 {
            model.set_cell(
                CellAddr::new(r, c),
                CellContent::Value(CellValue::Int((r * 10 + c) as i64)),
            );
        }
    }
    model
}

fn cell_center(row: usize, col: usize) -> Point {
    Point::new(
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W * 0.5,
        COL_HEADER_H + row as f32 * cell_h() + cell_h() * 0.5,
    )
}

fn cmd() -> Modifiers {
    Modifiers::NONE.with_cmd(true)
}

fn assert_written(dir: &std::path::Path, names: &[&str]) {
    for name in names {
        let p = dir.join(name);
        assert!(
            std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false),
            "framedump {name} must be written non-empty"
        );
    }
}

#[test]
fn framedump_drag_select_grows_wash_live() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let app = WidgetApp::new(move || WidgetApp::root(SheetView::new(seed_model())));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let dir = dumpdir();

        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/drag_00_baseline")
            .expect("scenario dump");

        // Press (1,1) — anchor + single-cell wash.
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(1, 1);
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
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/drag_01_press")
            .expect("scenario dump");

        // Drag across the block, one move at a time — the wash must GROW each step.
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(2, 2);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/drag_02_move_2_2")
            .expect("scenario dump");
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(4, 4);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/drag_03_move_4_4")
            .expect("scenario dump");

        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(4, 4);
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
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/drag_04_release")
            .expect("scenario dump");

        assert_written(
            &dir,
            &[
                "drag_00_baseline/frame.png",
                "drag_01_press/frame.png",
                "drag_02_move_2_2/frame.png",
                "drag_03_move_4_4/frame.png",
                "drag_04_release/frame.png",
            ],
        );
    });
}

#[test]
fn framedump_disjoint_and_selectall_and_column() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let app = WidgetApp::new(move || WidgetApp::root(SheetView::new(seed_model())));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let dir = dumpdir();

        harness.tick();

        // Disjoint: click (1,1), Cmd+click (5,3) — two SEPARATED washed cells,
        // both comfortably inside the 460px viewport.
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = cell_center(1, 1);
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
                let __w606_input_0 = cell_center(5, 3);
                let __w606_input_1 = cmd();
                let p: Point = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers,
                    click_count: 1,
                }
                .build()
            });
            harness.tick()
        };
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/disjoint_two_cells")
            .expect("scenario dump");

        // Column-header click on column 3 → whole-column wash.
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(
                    ROW_HEADER_W + 3.0 * CELL_W + CELL_W * 0.5,
                    COL_HEADER_H * 0.5,
                );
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
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/column_header_select")
            .expect("scenario dump");

        // Cmd+A → whole visible window washed.
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: cmd(),
                    repeat: false,
                }
                .build(),
            );
            harness.tick()
        };
        openapp_widgets_testkit::dump(&mut harness, "f1_framedumps/select_all")
            .expect("scenario dump");

        assert_written(
            &dir,
            &[
                "disjoint_two_cells/frame.png",
                "column_header_select/frame.png",
                "select_all/frame.png",
            ],
        );
    });
}
