//! **G1 edge auto-scroll framedump — LOOKED at.**
//!
//! Latches a body drag-select, moves the pointer once PAST the bottom edge, then
//! advances FRAMES ONLY (`HeadlessHarness::advance`, no mouse events) — dumping a
//! PNG per frame so a human can LOOK: the selection wash must GROW downward across
//! the auto-scroll step boundary as lower rows scroll into the viewport, with the
//! mouse held perfectly still. A frozen render (no driver) leaves every
//! frames-only PNG identical to the arming frame.
//!
//! Single `HeadlessHarness` per process (nextest isolates each `#[test]`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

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

// Mirrors AUTOSCROLL_PERIOD in sheet_view.rs.
const PERIOD: Duration = Duration::from_millis(16);

const VIEWPORT: Size = Size {
    width: 460.0,
    height: 240.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("g1_framedumps");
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
fn framedump_g1_edge_autoscroll_wash_grows_on_frames_alone() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let model = SparseGridModel::new();
        // A dense block so the wash covers legible cells and the scrolled-in rows
        // carry values (the wash growing over them is what we LOOK at).
        for r in 0..60u32 {
            for c in 0..8u32 {
                model.set_cell(
                    CellAddr::new(r, c),
                    CellContent::Value(CellValue::Int((r * 100 + c) as i64)),
                );
            }
        }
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
        openapp_widgets_testkit::dump(&mut harness, "g1_framedumps/00_baseline")
            .expect("scenario dump");

        // Latch a body drag at cell (1,1), then move the pointer ONCE past the
        // bottom edge. This selects to the last visible row AND arms the driver.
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
                let __w606_input_0 =
                    Point::new(ROW_HEADER_W + 3.0 * CELL_W, VIEWPORT.height + 90.0);
                let p: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            harness.tick()
        };
        openapp_widgets_testkit::dump(&mut harness, "g1_framedumps/01_armed_pointer_past_bottom")
            .expect("scenario dump");

        // ADVANCE FRAMES ONLY — no mouse events. The wash must grow downward as
        // rows scroll in, EVEN with the mouse held still.
        for k in 1..=4u32 {
            harness.advance(PERIOD);
            openapp_widgets_testkit::dump(
                &mut harness,
                &format!("g1_framedumps/{:02}_autoscroll_frame_{k}", k + 1),
            )
            .expect("scenario dump");
        }

        for name in [
            "00_baseline/frame.png",
            "01_armed_pointer_past_bottom/frame.png",
            "02_autoscroll_frame_1/frame.png",
            "03_autoscroll_frame_2/frame.png",
            "04_autoscroll_frame_3/frame.png",
            "05_autoscroll_frame_4/frame.png",
        ] {
            let p = dir.join(name);
            assert!(
                std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false),
                "framedump {name} must be written non-empty"
            );
        }
    });
}
