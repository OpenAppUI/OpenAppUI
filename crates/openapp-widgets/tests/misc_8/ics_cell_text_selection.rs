//! ══════════════════════════════════════════════════════════════════════════
//! Card ICS — in-cell TEXT selection (prerequisite for G112).
//!
//! `cell_text_selection` existed with only an a11y writer: a mouse drag / a
//! double-click / a shift-click inside a LIVE table cell did nothing. This card
//! makes the mouse select the cell's own text the way it selects document text —
//! drag extends, double-click selects the word, shift-click extends — with the
//! selection living in the ONE `cell_text_selection` store (no second selection
//! store), painted through the SAME per-paragraph `selection_rects` path, and
//! the drag routed as a built-in (no `on_drag`), DocDragPolicy-compatible.
//!
//! Band-aid-immune: every arm drives REAL `HeadlessHarness` pointer events and
//! reads the PUBLIC `cell_text_selection_for_test` / `selection_for_test`
//! seams + a real painter record — never derived RGB, never a fabricated span.
//! The one geometry input (which pixel maps to which character) is DISCOVERED
//! through the production hit-test (`cell_offset_at_point_for_test`) rather than
//! hard-coded, so a shaping change cannot silently drift the witness.
//!
//! AP#18: reverting the production hunks (the drag/word/shift press logic + the
//! whitelist move/up arms + the paint) turns these arms RED (the selection stays
//! `None` / the sub-range never paints); re-applying greens them.
//! ══════════════════════════════════════════════════════════════════════════
#![cfg(feature = "__test-support")]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;

use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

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

fn cell_rect(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Rect {
    let local = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    let owner = h.widget_bounds(root).expect("native editor allocation");
    Rect::new(
        owner.origin.x + local.origin.x,
        owner.origin.y + local.origin.y,
        local.size.width,
        local.size.height,
    )
}

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = cell_rect(h, root, row, col);
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// Discover, through the PRODUCTION hit-test, the window point on cell
/// `(row, col)`'s text baseline that resolves to the cell-flat byte `want`.
/// Scans left→right so the witness never hard-codes shaped glyph geometry.
fn point_for_cell_offset(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
    want: usize,
) -> Point {
    let rect = cell_rect(h, root, row, col);
    let y = rect.origin.y + rect.size.height / 2.0;
    let addr = CellAddr::new(row, col);
    let left = rect.origin.x;
    let right = rect.origin.x + rect.size.width;
    let native_owner = h.widget_bounds(root).expect("native editor allocation");
    let canonical_owner = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .bounds_for_test_support()
        .get(root)
        .unwrap();
    assert_eq!(
        native_owner.size, canonical_owner.size,
        "translation-only fixture"
    );
    let mut x = left;
    while x <= right {
        let pt: Point = openapp_geo::space::Point::new(x, y);
        let off = with_area(h, root, |a| {
            a.cell_offset_at_point_for_test(
                TABLE_BLOCK,
                addr,
                openapp_geo::space::Point::new(
                    canonical_owner.origin.x + (pt.x - native_owner.origin.x),
                    canonical_owner.origin.y + (pt.y - native_owner.origin.y),
                ),
            )
        });
        if off == want {
            return pt;
        }
        x += 0.5;
    }
    panic!("no scanned point on cell ({row}, {col}) maps to flat offset {want}");
}

/// Paint the live widget into a `MockPainter` and return every solid rect fill —
/// the painter record the card's paint arm inspects. Painting the SAME widget
/// the harness drove reuses its populated layout / cell-edit state, so the
/// record reflects exactly what the last live frame drew.
fn record_fills(
    h: &mut HeadlessHarness<WidgetApp>,
    _root: WidgetId,
) -> Vec<(openapp_geo::Rect, Option<Color>)> {
    let mut painter = native_paint_recorder::NativePaintRecorder::new();
    let window = h.app().primary_window();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("mounted editor runtime");
    assert!(
        runtime.mark_root_paint_dirty_window_scoped(),
        "actual editor owner must exist for this fresh observation"
    );
    runtime.paint(&mut painter);
    painter.fills
}

fn rect_approx<A, B>(a: openapp_geo::space::Rect<A>, b: openapp_geo::space::Rect<B>) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.6
        && (a.origin.y - b.origin.y).abs() < 0.6
        && (a.size.width - b.size.width).abs() < 0.6
        && (a.size.height - b.size.height).abs() < 0.6
}

fn inside<A, B>(outer: openapp_geo::space::Rect<A>, inner: openapp_geo::space::Rect<B>) -> bool {
    inner.origin.x >= outer.origin.x - 0.6
        && inner.origin.y >= outer.origin.y - 0.6
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + 0.6
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + 0.6
}

// ── (1) a mouse DRAG across three characters selects them in the cell ────────
#[test]
fn mouse_drag_across_three_chars_selects_them_in_the_cell() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);

        // Seed the cell with known text, then start clean (caret only).
        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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

        // The document had no selection before, and must have none after.
        assert!(
            with_area(&h, root, |a| a.selection_for_test()).is_none(),
            "precondition: the document carries no selection"
        );
        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            None,
            "precondition: no in-cell text selection before the drag"
        );

        // Discover the pixels that map to flat offsets 0 and 3 ("hel").
        let p0 = point_for_cell_offset(&h, root, 0, 0, 2);
        let p3 = point_for_cell_offset(&h, root, 0, 0, 5);

        // Press at offset 2, drag to offset 5, release — a real char drag.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p0,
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
                &openapp_platform::input_recipe::MouseMove {
                    pos: p3,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p3,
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

        // The CELL selection spans the three characters (grapheme 0..3).
        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            Some((2, 5)),
            "the drag extends the cell's own text selection across three graphemes"
        );
        // The DOCUMENT selection is untouched — the drag never left the cell.
        assert!(
            with_area(&h, root, |a| a.selection_for_test()).is_none(),
            "the document selection is untouched by an in-cell drag"
        );
    });
}

// ── (2) a DOUBLE-click selects the word under the press ──────────────────────
#[test]
fn double_click_selects_the_cell_word() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);

        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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

        // A point inside the first word "hello" (offset 2, mid-word).
        let p_in_word = point_for_cell_offset(&h, root, 0, 0, 2);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p_in_word,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 2,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p_in_word,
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

        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            Some((0, 5)),
            "double-click selects the whole word 'hello' (graphemes 0..5)"
        );
        assert!(
            with_area(&h, root, |a| a.selection_for_test()).is_none(),
            "the document selection is untouched by a double-click in a cell"
        );
    });
}

// ── (3) a SHIFT-click extends the selection from the caret ───────────────────
#[test]
fn shift_click_extends_the_cell_selection() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);

        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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

        // Plain click at offset 2 seats the caret there (collapsed).
        let p2 = point_for_cell_offset(&h, root, 0, 0, 2);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p2;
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
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            None,
            "a plain click leaves a collapsed caret, no selection"
        );

        // Shift-click at offset 5 extends the selection 2..5.
        let p4 = point_for_cell_offset(&h, root, 0, 0, 5);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p4,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE.with_shift(true),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p4,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE.with_shift(true),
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

        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            Some((2, 5)),
            "shift-click extends the cell selection from the caret to the click"
        );
        assert!(
            with_area(&h, root, |a| a.selection_for_test()).is_none(),
            "the document selection is untouched by a shift-click in a cell"
        );
    });
}

// ── (4) Escape drops to CELL mode + arrows still walk cells (regression) ─────
#[test]
fn escape_then_arrows_still_walk_cells() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);

        // Enter (0,0), make a real in-cell selection, then Escape.
        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
        let p0 = point_for_cell_offset(&h, root, 0, 0, 2);
        let p3 = point_for_cell_offset(&h, root, 0, 0, 5);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p0,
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
                &openapp_platform::input_recipe::MouseMove {
                    pos: p3,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p3,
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
        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            Some((2, 5)),
            "precondition: an in-cell selection is live"
        );

        // Escape → CELL mode: the in-cell text selection is dropped, TEXT mode ends.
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
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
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
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            None,
            "Escape clears the in-cell text selection as TEXT mode ends"
        );
        assert!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()).is_none(),
            "Escape ended TEXT mode (no live editing_cell)"
        );

        // ArrowDown walks the CELL-mode active cell to row 1 (no press).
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
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let sel = with_area(&h, root, |a| a.cell_selection_for_test());
        assert!(
            sel.contains(CellAddr { row: 1, col: 0 }),
            "ArrowDown walks the CELL-mode active cell to row 1 (cell navigation intact)"
        );
    });
}

// ── (5) the in-cell selection PAINTS as a sub-range (painter record) ─────────
#[test]
fn the_cell_selection_paints_as_a_subrange() {
    openapp_widgets_testkit::on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);

        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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

        let cr = cell_rect(&h, root, 0, 0);

        // With a COLLAPSED caret, the live cell paints its full-cell "active"
        // wash — capture that fill's colour as the selection token, so the arm
        // below never hard-codes an RGB value.
        let wash = record_fills(&mut h, root)
            .into_iter()
            .find(|(r, c)| c.is_some() && rect_approx(*r, cr))
            .expect("the live cell paints a full-cell wash while the caret is collapsed");
        let sel_color = wash.1.expect("the wash is a solid colour");

        // Select three characters (offsets 2..5) via a real drag.
        let p0 = point_for_cell_offset(&h, root, 0, 0, 2);
        let p3 = point_for_cell_offset(&h, root, 0, 0, 5);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p0,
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
                &openapp_platform::input_recipe::MouseMove {
                    pos: p3,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p3,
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
        assert_eq!(
            with_area(&h, root, |a| a.cell_text_selection_for_test()),
            Some((2, 5)),
            "precondition: the drag selected three characters"
        );

        // The painter record now carries a highlight of the SELECTION token
        // colour INSIDE the cell that is a genuine SUB-RANGE — strictly
        // narrower than the whole cell (so it is not the full-cell wash).
        let fills = record_fills(&mut h, root);
        let subrange = fills.iter().any(|(r, c)| {
            *c == Some(sel_color)
                && inside(cr, *r)
                && r.size.width > 0.5
                && r.size.width < cr.size.width - 1.0
        });
        assert!(
            subrange,
            "the in-cell selection paints a sub-range highlight in the cell's rect \
             (cell rect {cr:?}, fills {fills:?})"
        );
        // And the full-cell wash is SUPPRESSED while the selection is live, so
        // the sub-range shows through (no full-cell fill of the token colour).
        let full_wash_still = fills
            .iter()
            .any(|(r, c)| *c == Some(sel_color) && rect_approx(*r, cr));
        assert!(
            !full_wash_still,
            "the full-cell wash is suppressed while a text selection is live"
        );
    });
}

#[path = "../support/native_paint_recorder.rs"]
mod native_paint_recorder;
