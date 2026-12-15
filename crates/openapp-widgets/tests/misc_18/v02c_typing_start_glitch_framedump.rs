//! V02-C BUG 2 investigation framedump — the typing-start outline artifact.
//!
//! Reproduces the owner's live "stray blue corner ticks / partial outline
//! fragments" glitch headlessly: select a cell (heavy active outline paints),
//! then type to begin an in-cell edit (the editor overlay mounts over the cell),
//! then commit + move. Dumps a PNG at each transition so we can LOOK.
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
const CELL_H: f32 = 20.0;
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

const VIEWPORT: Size = Size {
    width: 420.0,
    height: 220.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("v02c_framedumps");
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
fn framedump_typing_start_outline_artifact() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let model = SparseGridModel::new();
        // Seed a couple neighbor values so any stale-ink artifact around them is
        // visible.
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

        // Frame 0 — full clear baseline.
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02c_framedumps/00_baseline")
            .expect("scenario dump");

        // Select (2,2): the heavy active outline paints on that cell.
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
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02c_framedumps/01_selected")
            .expect("scenario dump");

        // Type "5" → begins an in-cell edit, mounts the editor overlay over the
        // cell (the transition the owner saw glitch).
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
        openapp_widgets_testkit::dump(&mut harness, "v02c_framedumps/02_typing_begin")
            .expect("scenario dump");

        // Settle a couple steady frames (partial-repaint quiet frames — where an
        // under-covered damage rect would strand stale ink).
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02c_framedumps/03_editing_settled")
            .expect("scenario dump");

        // Commit + move down.
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = "6";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
            harness.tick()
        };
        {
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            harness.tick()
        };
        harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "v02c_framedumps/04_committed_moved")
            .expect("scenario dump");

        for name in [
            "00_baseline/frame.png",
            "01_selected/frame.png",
            "02_typing_begin/frame.png",
            "03_editing_settled/frame.png",
            "04_committed_moved/frame.png",
        ] {
            let p = dir.join(name);
            assert!(
                std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false),
                "framedump {name} must be written non-empty"
            );
        }
    });
}
