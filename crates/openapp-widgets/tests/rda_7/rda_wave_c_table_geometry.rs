//! RDA4 RED preparation: observe real published IDs and painted cell geometry.
//! Production changes wait for A's actual stable row/column foundation.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, PageSetup, RichDocModel, SharedRichDocModel, TABLE_CELL_PADDING};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::rich_doc_area_shared;
use std::collections::BTreeMap;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}
fn model(rows: u32, cols: u32) -> SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    SharedRichDocModel::new(m)
}
fn ids(
    h: &HeadlessHarness<WidgetApp>,
) -> (
    accesskit::NodeId,
    BTreeMap<(usize, usize), accesskit::NodeId>,
) {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit();
    let grids: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Grid)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(grids.len(), 1, "one real published grid");
    let cells = tree
        .nodes
        .into_iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Cell)
        .map(|(id, n)| ((n.row_index().unwrap(), n.column_index().unwrap()), id))
        .collect();
    (grids[0], cells)
}
#[test]
fn inserting_a_column_preserves_published_ids_of_cells_to_its_left() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let area = rich_doc_area_shared(model(2, 2)).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let (_, before) = ids(&h);
        assert_eq!(before.len(), 4);
        assert!(handle.insert_table_col(handle.block_id_for_test(1), 1));
        h.tick_until_idle();
        let (_, after) = ids(&h);
        assert_eq!(after.len(), 6);
        for row in [0, 1] {
            assert_eq!(
                after[&(row, 0)],
                before[&(row, 0)],
                "column insertion reminted unaffected row={row},col=0"
            );
        }
    });
}
#[test]
fn inserting_a_block_above_a_table_preserves_its_published_grid_id_through_history() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let area = rich_doc_area_shared(model(2, 2)).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let before = ids(&h).0;
        assert!(handle.insert_rule().is_some());
        h.tick_until_idle();
        assert_eq!(
            ids(&h).0,
            before,
            "block insertion above a table reminted its Grid NodeId"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(ids(&h).0, before);
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(ids(&h).0, before);
    });
}
#[test]
fn paged_double_zoom_cell_ax_and_caret_match_the_actual_painted_slot() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = model(1, 1);
        let table_id = model.borrow_untracked().block(1).id();
        assert!(model.borrow_mut().set_page_setup(
            PageSetup::default()
                .with_page_width(300.0)
                .with_page_height(240.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
        ));
        let area = rich_doc_area_shared(model)
            .font_size(16.0)
            .paged(true)
            .page_zoom(2.0);
        let handle = area.handle();
        let controller = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 640.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        assert_eq!(
            controller.offset_signal().peek().y,
            0.0,
            "root content/window spaces coincide in this fixture"
        );
        let fragments = handle.block_rects(table_id);
        assert_eq!(fragments.len(), 1);
        let band = fragments[0].rect;
        let point = Point::new(
            band.origin.x + band.size.width / 2.0,
            band.origin.y + band.size.height / 2.0,
        );
        // Empty cells leave only the actual grid ink in this crop. Do not use
        // the missing paged cell wash (RDA2) as a geometry precondition.
        let frame = h.snapshot();
        let width = frame.width() as usize;
        let height = frame.height() as usize;
        let rgba = frame.rgba();
        let at = (point.y as usize * width + point.x as usize) * 4;
        let background = rgba[at..at + 4].to_vec();
        let x0 = (band.origin.x.floor() as i32 - 3).max(0) as usize;
        let y0 = (band.origin.y.floor() as i32 - 3).max(0) as usize;
        let x1 = ((band.origin.x + band.size.width).ceil() as usize + 3).min(width);
        let y1 = ((band.origin.y + band.size.height).ceil() as usize + 3).min(height);
        let mut ink = (usize::MAX, usize::MAX, 0usize, 0usize);
        let mut count = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * width + x) * 4;
                if rgba[i..i + 4] != background {
                    ink.0 = ink.0.min(x);
                    ink.1 = ink.1.min(y);
                    ink.2 = ink.2.max(x);
                    ink.3 = ink.3.max(y);
                    count += 1;
                }
            }
        }
        assert!(
            count > 100,
            "precondition: the real paged table grid painted"
        );
        let border = table_rule() * 2.0;
        // Paged fragments keep both halves of the outer stroke INSIDE their
        // assigned clip. Thus the observed ink envelope is the grid extent,
        // rather than an outside half-stroke around its centre. Cell x-bands
        // span that extent; y-bands exclude the two full border strides.
        let slot = [
            ink.0 as f32,
            ink.1 as f32 + border,
            ink.2 as f32 + 1.0,
            ink.3 as f32 + 1.0 - border,
        ];
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert!(
            handle.active_cell().is_some(),
            "real pointer entered the painted cell"
        );
        assert_eq!(controller.offset_signal().peek().y, 0.0);
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-paged-cell")
            .expect("actual painted cell frame");
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Cell)
            .expect("published cell");
        let bounds = cell.1.bounds().expect("published cell bounds");
        // One device pixel covers raster stroke-edge rounding, not a model-geometry tolerance.
        let close = |actual: f64, expected: f32| {
            assert!(
                (actual - expected as f64).abs() <= 1.0,
                "projected geometry differs: {actual} vs {expected}"
            )
        };
        close(bounds.x0, slot[0]);
        close(bounds.y0, slot[1]);
        close(bounds.x1, slot[2]);
        close(bounds.y1, slot[3]);
        let caret = handle
            .caret_rect_signal()
            .peek()
            .expect("live cell IME/caret projection");
        close(caret.origin.x as f64, slot[0] + TABLE_CELL_PADDING * 2.0);
        close(caret.origin.y as f64, slot[1] + TABLE_CELL_PADDING * 2.0);
        close(
            caret.size.height as f64,
            slot[3] - slot[1] - TABLE_CELL_PADDING * 4.0,
        );
        // Cell AX glyph metrics must use the same live scale as the slot.
        // Short text cannot wrap at either zoom; compare the actual published
        // character positions/widths, preserving exact native f32 scaling.
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "ab".into() }.build());
        h.tick_until_idle();
        let metrics = |h: &HeadlessHarness<WidgetApp>| {
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let run = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TextRun && n.value() == Some("ab"))
                .expect("live cell publishes its actual glyph run");
            (
                run.1
                    .character_positions()
                    .expect("cell glyph positions")
                    .to_vec(),
                run.1
                    .character_widths()
                    .expect("cell glyph widths")
                    .to_vec(),
            )
        };
        let doubled = metrics(&h);
        assert!(doubled.1.iter().any(|w| *w > 0.0));
        handle.set_page_zoom(1.0);
        h.tick_until_idle();
        let native = metrics(&h);
        assert_eq!(
            doubled.0,
            native.0.iter().map(|x| x * 2.0).collect::<Vec<_>>(),
            "cell AX glyph positions must scale once"
        );
        assert_eq!(
            doubled.1,
            native.1.iter().map(|w| w * 2.0).collect::<Vec<_>>(),
            "cell AX glyph widths must scale once"
        );
    });
}

#[test]
fn inserting_a_row_preserves_surviving_published_row_and_cell_ids() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let area = rich_doc_area_shared(model(2, 1)).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let rows = |h: &HeadlessHarness<WidgetApp>| {
            let tree = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let mut rows: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::Row)
                .map(|(id, n)| (n.position_in_set().expect("native row position"), *id))
                .collect();
            rows.sort_by_key(|(position, _)| *position);
            rows.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
        };
        let before_rows = rows(&h);
        let before_cells = ids(&h).1;
        assert_eq!(before_rows.len(), 2);
        assert!(handle.insert_table_row(handle.block_id_for_test(1), 0));
        h.tick_until_idle();
        let after_rows = rows(&h);
        let after_cells = ids(&h).1;
        assert_eq!(after_rows.len(), 3);
        for row in 0..2 {
            assert_eq!(
                after_rows[row + 1],
                before_rows[row],
                "row insertion replaced a surviving Row NodeId"
            );
            assert_eq!(
                after_cells[&(row + 1, 0)],
                before_cells[&(row, 0)],
                "row insertion replaced a surviving Cell NodeId"
            );
        }
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(rows(&h), before_rows);
        assert_eq!(ids(&h).1, before_cells);
        assert!(handle.redo());
        h.tick_until_idle();
        for (row, before) in before_rows.iter().enumerate() {
            assert_eq!(rows(&h)[row + 1], *before);
        }
    });
}
