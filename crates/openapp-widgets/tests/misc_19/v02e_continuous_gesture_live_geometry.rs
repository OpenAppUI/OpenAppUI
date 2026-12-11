//! **V02-E per-move LIVE-RENDER witness — through the REAL partial-repaint surface.**
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists / what the FIRST round got wrong
//! ════════════════════════════════════════════════════════════════════
//!
//! The owner reports that LIVE, a divider drag (row AND column) only visibly
//! updates around gesture START/END, never per intermediate move. The V02-E
//! first round diagnosed this as a PURELY platform-tier event-loop starvation
//! and pinned the widget half with a `MockPainter` per-move geometry test.
//!
//! That test was FALSE-GREEN. `MockPainter` forces a FULL paint every frame
//! (partial repaint never engages, the idle-skip gate is bypassed), so it
//! witnessed widget-STATE advancement while the REAL render pipeline FROZE. The
//! true root cause is a SECOND, render-tier hole (the V02-A/D3 paste-repaint
//! class the card warned about): a divider `MouseMove` writes version-SILENT
//! model metadata + `mark_pending_paint_broadcast` + a `RefCell` axis mirror —
//! an EMPTY `DamageSet`. V02-A's owed-paint escape is supposed to force a full
//! repaint on such empty-damage frames, but its capture point could not survive
//! the LIVE split `dispatch_event` → (`clear_color` flush) → `tick` path, so
//! every intermediate move IDLE-SKIPPED and the persistent surface kept the
//! previous pixels. Scroll escaped only because it writes a real `Signal`
//! (`scroll.offset.set`) that produces genuine damage.
//!
//! This witness therefore drives the REAL [`HeadlessHarness`] partial-repaint
//! surface (NOT `MockPainter`) and asserts what the owner actually observes:
//! **consecutive per-move frames must DIFFER** (the painted framebuffer bytes
//! are not equal move-to-move). A frozen render — the live bug — leaves the
//! surface byte-identical across moves and FAILS here. This is the exact
//! decisive method the verifier used (per-move dump inequality), lifted into an
//! automated gate.
//!
//! Band-aid immunity: the assertion reads the PAINTED framebuffer of the real
//! persistent surface, through the same `app.on_event` → `dispatch_event` then
//! `clear_color`-flush → `app.draw` → `runtime.tick(&[])` split the live winit
//! loop runs (`HeadlessHarness::dispatch_and_tick`). A fix that only advances
//! widget state, or only paints the FINAL extent, leaves two consecutive
//! intermediate frames identical and fails.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::SheetView;

use common::on_main;

// ── Geometry constants — MUST mirror sheet_view.rs. ─────────────────────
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

fn seed_model() -> SparseGridModel {
    let model = SparseGridModel::new();
    // A dense-ish block so a widening column / growing row visibly rearranges
    // pixels frame to frame (cells to the right/below shift; gridlines move).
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

/// Count how many of `width*height*4` framebuffer bytes differ between two
/// captures — a nonzero count is a genuinely repainted (live) frame.
fn differing_bytes(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len(), "framebuffer captures must be same length");
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

// ════════════════════════════════════════════════════════════════════════════
// COLUMN arm — a column-header divider drag, one `MouseMove` at a time. Each
// intermediate move must produce a DISTINCT painted frame on the real
// partial-repaint surface: widening column 1 shifts every cell/gridline to its
// right, so move-to-move the framebuffer bytes change. A frozen render (the live
// bug: the empty-damage frame idle-skips) leaves them byte-identical and fails.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn column_divider_drag_repaints_live_per_move() {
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

        // Baseline frame establishes `last_paint_bounds` (for divider hit-testing)
        // + the persistent surface's pre-drag pixels.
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

        let fb_base = harness.framebuffer_rgba();

        // Grab column 1's trailing divider (default width 80 → trailing content x
        // = 160; window x = row_header_w + 160 = 204, in the header band).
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

        // Three intermediate moves, each +STEP wider. Capture the painted surface
        // after each — through the SAME split path the live loop runs.
        const STEP: f32 = 24.0;
        let mut frames: Vec<Vec<u8>> = Vec::new();
        for i in 1..=3u32 {
            {
                let _ = harness.dispatch_event(&{
                    let __w606_input_0 = Point::new(press.x + STEP * i as f32, press.y);
                    let p: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                });
                harness.tick()
            };
            frames.push(harness.framebuffer_rgba());
        }

        // Move 1 must have REPAINTED off the baseline (the gesture starts rendering).
        assert!(
            differing_bytes(&fb_base, &frames[0]) > 0,
            "column drag move 1 must repaint the surface off the pre-drag baseline \
             (0 differing bytes ⇒ the frame idle-skipped / never rendered)"
        );
        // The load-bearing LIVE assertion: consecutive intermediate moves must
        // each produce a DISTINCT frame. With the bug, move 2+ idle-skip and the
        // surface stays frozen at move-1 pixels ⇒ these are byte-identical.
        for w in frames.windows(2).enumerate() {
            let (i, pair) = w;
            let diff = differing_bytes(&pair[0], &pair[1]);
            assert!(
                diff > 0,
                "column drag move {} vs move {} produced a BYTE-IDENTICAL frame \
                 ({diff} differing bytes) — the intermediate frame did not render \
                 live (the exact V02-E freeze: empty-damage move frame idle-skips)",
                i + 1,
                i + 2
            );
        }

        // Release ends the drag cleanly (the width override already persists).
        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x + STEP * 3.0, press.y);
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
    });
}

// ════════════════════════════════════════════════════════════════════════════
// ROW arm — the row-axis mirror. A row-header divider drag, one `MouseMove` at a
// time, must repaint a DISTINCT frame per intermediate move (the growing row
// shifts every cell/gridline below it).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn row_divider_drag_repaints_live_per_move() {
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

        let fb_base = harness.framebuffer_rgba();

        // Grab row 1's trailing divider (default height 20 → trailing content y
        // = 40; window y = col_header_h + 40 = 62, in the row-header band).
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

        const STEP: f32 = 18.0;
        let mut frames: Vec<Vec<u8>> = Vec::new();
        for i in 1..=3u32 {
            {
                let _ = harness.dispatch_event(&{
                    let __w606_input_0 = Point::new(press.x, press.y + STEP * i as f32);
                    let p: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                });
                harness.tick()
            };
            frames.push(harness.framebuffer_rgba());
        }

        assert!(
            differing_bytes(&fb_base, &frames[0]) > 0,
            "row drag move 1 must repaint the surface off the pre-drag baseline \
             (0 differing bytes ⇒ the frame idle-skipped / never rendered)"
        );
        for (i, pair) in frames.windows(2).enumerate() {
            let diff = differing_bytes(&pair[0], &pair[1]);
            assert!(
                diff > 0,
                "row drag move {} vs move {} produced a BYTE-IDENTICAL frame \
                 ({diff} differing bytes) — the intermediate frame did not render \
                 live (the exact V02-E freeze: empty-damage move frame idle-skips)",
                i + 1,
                i + 2
            );
        }

        {
            let _ = harness.dispatch_event(&{
                let __w606_input_0 = Point::new(press.x, press.y + STEP * 3.0);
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
    });
}

// ════════════════════════════════════════════════════════════════════════════
// SCROLL arm — the gesture that already rendered live in round 1 (it writes a
// real `Signal`). Kept GREEN as the "one generic mechanism serves ALL gestures"
// anchor: the same real-surface inequality that catches the drag freeze must
// also hold for scroll.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn scroll_repaints_live_per_event() {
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

        let over_body = Point::new(row_header_w + 2.0 * CELL_W, col_header_h + 2.0 * cell_h());
        let mut frames: Vec<Vec<u8>> = Vec::new();
        for _ in 0..3u32 {
            {
                let _ = harness.dispatch_event(&UiEvent::Scroll {
                    pos: over_body,
                    delta_x: 0.0,
                    delta_y: 18.0,
                    modifiers: Modifiers::default(),
                    phase: openapp_platform::event::ScrollPhase::Moved,
                });
                harness.tick()
            };
            frames.push(harness.framebuffer_rgba());
        }
        for (i, pair) in frames.windows(2).enumerate() {
            assert!(
                differing_bytes(&pair[0], &pair[1]) > 0,
                "scroll event {} vs {} must repaint a distinct frame",
                i + 1,
                i + 2
            );
        }
    });
}
