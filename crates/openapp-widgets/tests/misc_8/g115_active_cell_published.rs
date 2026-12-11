//! ══════════════════════════════════════════════════════════════════════════
//! G115 — `RichDocAreaHandle::active_cell_signal()` publishes the live table
//! cell as the ONE reactive source.
//!
//! The consumer (CoWriterOA) rebuilt a `table_cursor` mirror from the drag
//! requests its policy relayed, which went STALE the moment the keyboard walked
//! cells: Escape drops TEXT→CELL mode, then a plain arrow walks the GR2
//! `Selection2D` active cell with no press anywhere, so the mirror still named
//! the last CLICKED cell and Edit ▸ Insert Row acted on the wrong row. The fix
//! publishes the widget's own live cell — a `derived` over the GR3 `editing_cell`
//! SSOT (TEXT mode) + the CELL-mode `Selection2D` active cell + which table block
//! is live — so an app binds a menu row's enabled/target state to THIS and never
//! keeps a mirror honest. The widget's own Alt+Shift structural chords read the
//! SAME derived (no parallel store).
//!
//! Band-aid-immune: every arm drives the PUBLIC handle accessor through real
//! `HeadlessHarness` events (click, Escape, ArrowDown) and asserts the published
//! `(block, CellAddr)` value — never a `_for_test` seam, never derived geometry.
//! AP#18: reverting the production hunks turns arms (1)–(4) RED (the accessor is
//! gone / the walk does not happen); re-applying greens them.
//! ══════════════════════════════════════════════════════════════════════════
#![cfg(feature = "__test-support")]

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{derived, SignalRuntime};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};
// `insert_table_block` at `DocCaret::start()` lands the table AFTER the leading
// empty paragraph (block 0), so the table is block 1.
const TABLE_BLOCK: usize = 1;

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn handle(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> RichDocAreaHandle {
    with_area(h, root, |a| a.handle())
}

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

// ── (1) a click into a cell publishes Some((block, addr)) ──────────────────
#[test]
fn clicking_a_cell_publishes_the_live_cell() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let handle = handle(&h, root);

        assert_eq!(
            handle.active_cell(),
            None,
            "no table cell is live before any click"
        );

        let target = cell_center(&h, root, 1, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        assert_eq!(
            handle.active_cell_signal().peek(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0))),
            "the click seats the published live cell at the clicked address"
        );
    });
}

// ── (2) Escape → CELL mode, ArrowDown → the signal FOLLOWS the keyboard walk ─
#[test]
fn the_published_cell_follows_keyboard_navigation() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let handle = handle(&h, root);

        // Click cell (0, 0): TEXT mode, live cell (0, 0).
        let target = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(0, 0))),
            "precondition: the click seated the cursor at (0, 0)"
        );

        // Escape → CELL mode (the widget drops the TEXT editor, keeps the cell
        // as the active `Selection2D` cell).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(0, 0))),
            "Escape drops to CELL mode over the SAME cell"
        );

        // ArrowDown → the active cell walks to row 1 with no press anywhere, and
        // the published signal follows on the same flush.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.active_cell_signal().peek(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0))),
            "the published live cell follows the KEYBOARD walk to the next row"
        );

        // ArrowDown at the last row saturates — it does not run off the table.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0))),
            "navigation clamps to the table's dimensions (2-row table)"
        );

        // ArrowRight walks the column, still on the walked row.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 1))),
            "column navigation walks the active cell within the walked row"
        );
    });
}

// ── (3) commit_cell_edit clears the published cell to None ──────────────────
#[test]
fn committing_the_cell_edit_clears_the_published_cell() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let handle = handle(&h, root);

        let target = cell_center(&h, root, 1, 1);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 1))),
            "a live cell before the commit"
        );

        assert!(
            handle.commit_cell_edit(),
            "commit_cell_edit ends the live edit"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.active_cell_signal().peek(),
            None,
            "committing the cell edit clears the published live cell"
        );
    });
}

// ── (4) a plain `derived` over the signal drives a menu row's enabled state,
//        with NO effect armed in the test ─────────────────────────────────────
#[test]
fn a_derived_over_the_signal_drives_menu_enabled_without_an_effect() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let handle = handle(&h, root);

        // The app's Edit ▸ table rows are enabled exactly when a table cell is
        // live — a PURE `derived` over the published signal, no `effect(..)`.
        let table_row_enabled = {
            let sig = handle.active_cell_signal();
            derived(move || sig.get().is_some())
        };
        SignalRuntime::settle_derived();
        assert!(
            !table_row_enabled.peek(),
            "the menu row is disabled with no live cell"
        );

        let target = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = target;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        SignalRuntime::settle_derived();
        assert!(
            table_row_enabled.peek(),
            "the derived enables the menu row when a cell goes live — no effect needed"
        );

        // The keyboard walk keeps it enabled (a real CELL-mode transition).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::settle_derived();
        assert!(
            table_row_enabled.peek(),
            "the derived stays enabled across the keyboard walk"
        );

        assert!(handle.commit_cell_edit());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::settle_derived();
        assert!(
            !table_row_enabled.peek(),
            "the derived disables the menu row when the edit ends"
        );
    });
}
