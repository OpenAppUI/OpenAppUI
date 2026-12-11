//! A read-only or disabled `RichDocArea` refuses every table structure change.
//!
//! Merge, unmerge, cell properties, row splitting and header rows already
//! checked the edit gate; insert/delete row and column and the two resize
//! doors did not, and the cell-mode Alt+Shift chords call those doors — so a
//! read-only viewer could still click a cell, press Escape, then Alt+Shift+Down
//! and grow the table. Each test edits through the real door or the real key
//! path and observes the document (row/column counts and version).
use openapp_geo::Size;
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};

use crate::common::on_main;

#[derive(Clone, Copy, Debug)]
enum Gate {
    ReadOnly,
    Disabled,
}

fn fixture(
    gate: Gate,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(2, 2);
    for row in 0..2 {
        for col in 0..2 {
            assert!(model.set_table_cell(
                0,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(format!("r{row}c{col}"), RichStyle::plain())
            ));
        }
    }
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let area = match gate {
        Gate::ReadOnly => area.read_only(true),
        Gate::Disabled => area.disabled(true),
    };
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    h.tick_until_idle();
    (h, model, handle)
}

/// One table door, called through the handle; `true` means it changed the table.
type Door = Box<dyn Fn() -> bool>;

/// `(rows, cols, version)` of the table block.
fn shape(model: &SharedRichDocModel) -> (u32, u32, u64) {
    let m = model.borrow_untracked();
    let t = m.block(0).as_table().expect("block 0 is the table");
    (t.rows(), t.cols(), m.version())
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=the six table structure doors return false and leave the document version unchanged on a read-only or disabled area
#[test]
fn table_structure_doors_refuse_on_a_gated_area() {
    on_main(|| {
        let mut findings = Vec::new();
        for gate in [Gate::ReadOnly, Gate::Disabled] {
            let (_h, model, handle) = fixture(gate);
            let before = shape(&model);
            let doors: [(&str, Door); 6] = [
                (
                    "insert_table_row",
                    Box::new({
                        let h = handle.clone();
                        move || h.insert_table_row(h.block_id_for_test(0), 1)
                    }),
                ),
                (
                    "insert_table_col",
                    Box::new({
                        let h = handle.clone();
                        move || h.insert_table_col(h.block_id_for_test(0), 1)
                    }),
                ),
                (
                    "delete_table_row",
                    Box::new({
                        let h = handle.clone();
                        move || h.delete_table_row(h.block_id_for_test(0), 0)
                    }),
                ),
                (
                    "delete_table_col",
                    Box::new({
                        let h = handle.clone();
                        move || h.delete_table_col(h.block_id_for_test(0), 0)
                    }),
                ),
                (
                    "resize_table_col",
                    Box::new({
                        let h = handle.clone();
                        move || h.resize_table_col(h.block_id_for_test(0), 0, 220.0)
                    }),
                ),
                (
                    "resize_table_row",
                    Box::new({
                        let h = handle.clone();
                        move || h.resize_table_row(h.block_id_for_test(0), 0, 90.0)
                    }),
                ),
            ];
            for (name, door) in doors {
                let changed = door();
                let after = shape(&model);
                if changed || after != before {
                    findings.push(format!(
                        "{gate:?}: {name} returned {changed} and moved the table {before:?} -> {after:?}"
                    ));
                }
            }
        }
        assert!(
            findings.is_empty(),
            "gated table doors mutated the document:\n  {}",
            findings.join("\n  ")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=behavioural; mechanism=click a cell, Escape into cell mode, then the Alt+Shift row/column chords leave a read-only table unchanged
#[test]
fn cell_mode_chords_do_not_edit_a_read_only_table() {
    on_main(|| {
        let (mut h, model, handle) = fixture(Gate::ReadOnly);
        let before = shape(&model);
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let (_, cell) = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(0)
            })
            .expect("the first cell is published");
        let b = cell.bounds().expect("cell bounds");
        h.click_at(openapp_geo::Point::new(
            ((b.x0 + b.x1) / 2.0) as f32,
            ((b.y0 + b.y1) / 2.0) as f32,
        ));
        h.tick_until_idle();
        h.press_key(Key::Escape);
        h.tick_until_idle();
        let alt_shift = Modifiers::NONE.with_alt(true).with_shift(true);
        for key in [Key::ArrowDown, Key::ArrowUp, Key::Backspace, Key::Delete] {
            h.chord(alt_shift, key);
            h.tick_until_idle();
        }
        let _ = handle;
        assert_eq!(
            shape(&model),
            before,
            "a read-only table changed through the cell-mode chords"
        );
    });
}
