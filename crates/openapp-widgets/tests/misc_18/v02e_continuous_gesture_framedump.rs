//! V02-E framedump — the continuous-gesture LIVE-render deliverables, LOOKED at.
//!
//! Dumps a PNG per INTERMEDIATE step of three continuous gestures so a human can
//! LOOK and confirm each mid-gesture frame shows genuine intermediate geometry
//! (the owner's live symptom was: geometry only visibly updates at gesture
//! start/end):
//!   • COLUMN divider drag — steps 1..4, the resized column widening per move;
//!   • ROW divider drag — steps 1..4, the resized row growing per move;
//!   • SCROLL — steps 1..4, the body scrolling under the frozen headers.
//!
//! These run through the REAL [`HeadlessHarness`] partial-repaint surface via the
//! same `dispatch_event` → (`clear_color` flush) → `tick(&[])` SPLIT the live
//! winit loop runs. The V02-E first round only asserted the PNGs were non-empty —
//! which passed even when the drag froze (the committed col/row dumps were
//! BYTE-IDENTICAL move-to-move; only scroll differed). This round additionally
//! CAPTURES each step's framebuffer and ASSERTS consecutive move frames DIFFER,
//! so a frozen render (the exact V02-E bug: an empty-damage divider-drag move
//! frame idle-skipping across the split path) fails the gate — the dump files and
//! the inequality assertion can no longer disagree.
//!
//! Two tiers cooperate for the live symptom, ONE generic mechanism each (no
//! per-gesture wiring): the platform-tier in-stream frame service
//! (`crates/openapp-platform/src/app.rs` — winit's starved `about_to_wait`) and
//! the render-tier owed-paint capture that now survives the split path
//! (`runtime.rs` `dispatch_event` + `tick` — the V02-A/D3 empty-damage escape).
//!
//! Single `HeadlessHarness` per process (nextest isolates each `#[test]`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::event::ScrollPhase;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::SheetView;

use common::on_main;

const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

const VIEWPORT: Size = Size {
    width: 460.0,
    height: 260.0,
};

fn dumpdir() -> std::path::PathBuf {
    let d = openapp_platform::headless::dump_dir("v02e_framedumps");
    std::fs::create_dir_all(&d).ok();
    d
}

fn seed_model() -> SparseGridModel {
    let model = SparseGridModel::new();
    // A dense-ish block so widening / scrolling is visible frame to frame.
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

fn scroll(p: Point, dy: f32) -> UiEvent {
    UiEvent::Scroll {
        pos: p,
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::default(),
        phase: ScrollPhase::Moved,
    }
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

/// The load-bearing upgrade over `assert_written`: assert the captured per-move
/// framebuffers form a strictly CHANGING sequence — each consecutive pair
/// differs. A frozen render (the V02-E bug) leaves them byte-identical and fails
/// here, so the committed PNGs can never again be a frozen sequence dressed up as
/// distinct dumps.
fn assert_frames_distinct(frames: &[Vec<u8>], label: &str) {
    for i in 0..frames.len().saturating_sub(1) {
        let diff = frames[i]
            .iter()
            .zip(frames[i + 1].iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            diff > 0,
            "{label}: step {} and step {} rendered a BYTE-IDENTICAL frame \
             ({diff} differing bytes) — the intermediate frame did not update live",
            i + 1,
            i + 2
        );
    }
}

#[test]
fn framedump_v02e_column_drag_per_move() {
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
        // Header admission belongs to the actual native sheet declaration.
        let native_header = harness
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ColumnHeader,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.state.col_index == Some(0))
            .and_then(|hit| hit.bounds)
            .expect("native column A header");
        let row_header_w = native_header.origin.x;
        let col_header_h = native_header.size.height;

        openapp_widgets_testkit::dump(&mut harness, "v02e_framedumps/col_00_baseline")
            .expect("scenario dump");

        // Grab column 1's trailing divider; widen it +20 px per move, 4 moves.
        let press = Point::new(row_header_w + 2.0 * CELL_W, col_header_h * 0.5);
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
        let mut frames = Vec::new();
        for (i, step) in [20.0f32, 40.0, 60.0, 80.0].into_iter().enumerate() {
            {
                let _ = harness.dispatch_event(&{
                    let __w606_input_0 = Point::new(press.x + step, press.y);
                    let p: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                });
                harness.tick()
            };
            openapp_widgets_testkit::dump(
                &mut harness,
                &format!("v02e_framedumps/col_{:02}_move", i + 1),
            )
            .expect("scenario dump");
            frames.push(harness.framebuffer_rgba());
        }
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x + 80.0, press.y);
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

        assert_written(
            &dir,
            &[
                "col_00_baseline/frame.png",
                "col_01_move/frame.png",
                "col_02_move/frame.png",
                "col_03_move/frame.png",
                "col_04_move/frame.png",
            ],
        );
        assert_frames_distinct(&frames, "column divider drag");
    });
}

#[test]
fn framedump_v02e_row_drag_per_move() {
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
        // Header admission belongs to the actual native sheet declaration.
        let native_header = harness
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ColumnHeader,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.state.col_index == Some(0))
            .and_then(|hit| hit.bounds)
            .expect("native column A header");
        let row_header_w = native_header.origin.x;
        let col_header_h = native_header.size.height;

        openapp_widgets_testkit::dump(&mut harness, "v02e_framedumps/row_00_baseline")
            .expect("scenario dump");

        // Grab row 1's trailing (bottom) divider; grow it +16 px per move, 4 moves.
        let press = Point::new(row_header_w * 0.5, col_header_h + 2.0 * cell_h());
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
        let mut frames = Vec::new();
        for (i, step) in [16.0f32, 32.0, 48.0, 64.0].into_iter().enumerate() {
            {
                let _ = harness.dispatch_event(&{
                    let __w606_input_0 = Point::new(press.x, press.y + step);
                    let p: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                });
                harness.tick()
            };
            openapp_widgets_testkit::dump(
                &mut harness,
                &format!("v02e_framedumps/row_{:02}_move", i + 1),
            )
            .expect("scenario dump");
            frames.push(harness.framebuffer_rgba());
        }
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x, press.y + 64.0);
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

        assert_written(
            &dir,
            &[
                "row_00_baseline/frame.png",
                "row_01_move/frame.png",
                "row_02_move/frame.png",
                "row_03_move/frame.png",
                "row_04_move/frame.png",
            ],
        );
        assert_frames_distinct(&frames, "row divider drag");
    });
}

#[test]
fn framedump_v02e_scroll_per_event() {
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
        // Header admission belongs to the actual native sheet declaration.
        let native_header = harness
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ColumnHeader,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.state.col_index == Some(0))
            .and_then(|hit| hit.bounds)
            .expect("native column A header");
        let row_header_w = native_header.origin.x;
        let col_header_h = native_header.size.height;

        openapp_widgets_testkit::dump(&mut harness, "v02e_framedumps/scroll_00_baseline")
            .expect("scenario dump");

        let over_body = Point::new(row_header_w + 2.0 * CELL_W, col_header_h + 2.0 * cell_h());
        let mut frames = Vec::new();
        for i in 0..4 {
            {
                let _ = harness.dispatch_event(&scroll(over_body, 18.0));
                harness.tick()
            };
            openapp_widgets_testkit::dump(
                &mut harness,
                &format!("v02e_framedumps/scroll_{:02}", i + 1),
            )
            .expect("scenario dump");
            frames.push(harness.framebuffer_rgba());
        }

        assert_written(
            &dir,
            &[
                "scroll_00_baseline/frame.png",
                "scroll_01/frame.png",
                "scroll_02/frame.png",
                "scroll_03/frame.png",
                "scroll_04/frame.png",
            ],
        );
        assert_frames_distinct(&frames, "scroll");
    });
}
