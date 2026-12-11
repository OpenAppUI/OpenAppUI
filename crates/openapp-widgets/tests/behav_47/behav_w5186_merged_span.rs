//! A span is one painted/selected cell and one edit target, including a frozen seam.
use openapp_geo::{
    space::{Committed, Rect},
    Point, Size,
};
use openapp_grid::engine::{Frozen, Selection2D};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::mock::MockPainter;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, sheet_view};
use openapp_widgets_testkit::{on_main, FixtureGeometry};
const BOUNDS: Rect<Committed> = Rect::new(0.0, 0.0, 360.0, 180.0);
fn model(merged: bool, covered_values: bool) -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    for row in 0..2 {
        for col in 0..2 {
            model.set_cell(
                CellAddr::new(row, col),
                if covered_values || (row == 0 && col == 0) {
                    CellContent::Value(CellValue::Int(88))
                } else {
                    CellContent::Empty
                },
            );
            model.set_row_height(row, 28.0);
            model.set_col_width(col, 80.0);
        }
    }
    if merged {
        model
            .merge(openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(1),
            })
            .unwrap();
    }
    model
}
fn painted(merged: bool, frozen: bool, selected: bool, covered: bool) -> MockPainter {
    let mut state = Selection2D::default();
    if selected {
        state.click(CellAddr { row: 0, col: 0 });
    }
    let mut sheet = sheet_view(model(merged, covered))
        .selection(Signal::new(state))
        .frozen(if frozen {
            Frozen::new(1, 1)
        } else {
            Frozen::default()
        });
    let mut geometry = FixtureGeometry::default();
    geometry.prepare(&mut sheet, BOUNDS);
    geometry.paint_into_mock(&sheet)
}
#[test]
fn covered_stored_values_are_not_painted_again_inside_a_merged_span() {
    on_main(|| {
        let ordinary = painted(false, false, false, true);
        let merged = painted(true, false, false, true);
        let runs = |paint: &MockPainter| {
            paint
                .paragraph_records()
                .iter()
                .filter(|p| p.glyph_count == 2)
                .count()
        };
        assert_eq!(
            runs(&ordinary),
            4,
            "all four stored values exist before merging"
        );
        assert_eq!(runs(&merged), 1, "w5-186: covered values still paint separately; a merged span must submit one value run");
    });
}
#[test]
fn selection_adds_one_fill_over_the_span_union() {
    on_main(|| {
        let unselected = painted(true, false, false, false);
        let selected = painted(true, false, true, false);
        let unions = |paint: &MockPainter| {
            paint
                .rect_fill_calls()
                .filter(|(r, _)| {
                    (r.size.width - 160.0).abs() < 0.001 && (r.size.height - 56.0).abs() < 0.001
                })
                .count()
        };
        assert_eq!(unions(&selected), unions(&unselected) + 1,
            "w5-186: selecting the anchor must add a fill over the entire union, independent of the selection ink recipe");
    });
}
#[test]
fn frozen_seam_keeps_one_value_submission_and_no_interior_cell_rule() {
    on_main(|| {
        let ordinary = painted(false, true, false, false);
        let merged = painted(true, true, false, false);
        let value = ordinary
            .paragraph_records()
            .iter()
            .find(|p| p.glyph_count == 2)
            .expect("ordinary value");
        let anchor = ordinary
            .rect_fill_calls()
            .map(|(r, _)| r)
            .find(|r| {
                r.size.width == 80.0
                    && r.size.height == 28.0
                    && value.origin.x >= r.origin.x
                    && value.origin.x < r.origin.x + r.size.width
                    && value.origin.y >= r.origin.y
                    && value.origin.y < r.origin.y + r.size.height
            })
            .expect("ordinary allocation");
        let edge = anchor.origin.x + anchor.size.width - 1.0;
        let rules = |paint: &MockPainter| {
            paint
                .rect_fill_calls()
                .filter(|(r, _)| {
                    (r.origin.x - edge).abs() < 0.001
                        && r.size.width == 1.0
                        && r.size.height == 28.0
                })
                .count()
        };
        assert!(
            rules(&ordinary) > 0,
            "frozen ordinary cells really emit the seam edge"
        );
        assert_eq!(
            rules(&merged),
            0,
            "w5-186: frozen seam cuts an interior rule through the merged cell"
        );
        assert_eq!(
            merged
                .paragraph_records()
                .iter()
                .filter(|p| p.glyph_count == 2)
                .count(),
            1,
            "the value is not duplicated once per frozen quadrant"
        );
    });
}
#[test]
fn selecting_a_covered_cell_then_f2_edits_the_anchor() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let model = model(true, true);
        // Start outside the span so a missed pointer cannot pass by leaving
        // the default anchor selected. The extra cell is fully on screen.
        model.set_cell(CellAddr::new(0, 2), CellContent::Empty);
        let mut initial = Selection2D::default();
        initial.click(CellAddr { row: 0, col: 2 });
        let selection = Signal::new(initial);
        let sheet = sheet_view(model).selection(selection.clone());
        let editing = sheet.editing_cell_signal();
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(sheet)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 360.0,
                height: 180.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            selection.peek().active(),
            CellAddr { row: 0, col: 2 },
            "distinct initial cursor"
        );
        let tree = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let cell = tree
            .nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| {
                format!("{:?}", node.role()) == "Cell"
                    && node.row_index() == Some(0)
                    && node.column_index() == Some(0)
            })
            .expect("merged anchor has actual published union geometry");
        assert_eq!(cell.row_span(), Some(2));
        assert_eq!(cell.column_span(), Some(2));
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| format!("{:?}", node.role()) == "Cell"
                    && node.row_index() == Some(1)
                    && node.column_index() == Some(1)),
            "one merged anchor, no duplicate covered accessibility target"
        );
        let bounds = cell.bounds().unwrap();
        // Both model tracks have equal extents. Three quarters of the native
        // union is inside physical member (1,1), not the anchor's own track.
        let at = Point::new(
            (bounds.x0 + (bounds.x1 - bounds.x0) * 0.75) as f32,
            (bounds.y0 + (bounds.y1 - bounds.y0) * 0.75) as f32,
        );
        openapp_widgets_testkit::dump(&mut h, "codex-ten3-evidence/w5186-before-or-current")
            .expect("scenario dump");
        h.click_at(at);
        assert_eq!(
            selection.peek().active(),
            CellAddr { row: 0, col: 0 },
            "real covered-member press moves the distinct cursor to its anchor"
        );
        h.press_key(openapp_platform::Key::F2);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            editing.peek(),
            Some(CellAddr::new(0, 0)),
            "w5-186: clicking a covered member edits that member instead of the span anchor"
        );
    });
}

fn scrolled(merged: bool, offset: (f32, f32), frozen: bool, anchor: (u32, u32)) -> MockPainter {
    let model = SparseGridModel::new();
    for i in 0..8 {
        model.set_row_height(i, 28.0);
        model.set_col_width(i, 80.0);
    }
    model.set_cell(
        CellAddr::new(anchor.0, anchor.1),
        CellContent::Value(CellValue::Int(88)),
    );
    model.set_cell(CellAddr::new(7, 7), CellContent::Empty);
    if merged {
        model
            .merge(openapp_model::CellRect {
                r0: anchor.0,
                c0: anchor.1,
                r1: Some(anchor.0 + 1),
                c1: Some(anchor.1 + 1),
            })
            .unwrap();
    }
    let mut sheet = sheet_view(model).frozen(if frozen {
        Frozen::new(1, 1)
    } else {
        Frozen::default()
    });
    sheet
        .controller()
        .offset_for_test_set(openapp_geo::space::Point::new(offset.0, offset.1));
    let mut geometry = FixtureGeometry::default();
    geometry.prepare(&mut sheet, BOUNDS);
    geometry.paint_into_mock(&sheet)
}
#[test]
fn scrolled_frozen_union_repositions_one_value_and_keeps_its_outer_rules_continuous() {
    on_main(|| {
        let resting = scrolled(true, (0.0, 0.0), true, (0, 0));
        let moved = scrolled(true, (16.0, 14.0), true, (0, 0));
        let a: Vec<_> = resting
            .paragraph_records()
            .iter()
            .filter(|p| p.glyph_count == 2)
            .collect();
        let b: Vec<_> = moved
            .paragraph_records()
            .iter()
            .filter(|p| p.glyph_count == 2)
            .collect();
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1, "one value across the scrolled frozen seam");
        assert!(
            (b[0].origin.x - a[0].origin.x + 16.0).abs() < 0.001,
            "the union trailing edge follows the scrolling suffix"
        );
        assert!(
            (b[0].origin.y - a[0].origin.y + 7.0).abs() < 0.001,
            "the union centre follows half the suffix displacement"
        );
        assert_eq!(
            moved
                .rect_fill_calls()
                .filter(|(r, _)| r.size.width == 1.0 && r.size.height == 42.0)
                .count(),
            1,
            "one continuous outer right rule, no split at the frozen row"
        );
        assert_eq!(
            moved
                .rect_fill_calls()
                .filter(|(r, _)| r.size.width == 144.0 && r.size.height == 1.0)
                .count(),
            1,
            "one continuous outer bottom rule, no split at the frozen column"
        );
    });
}
#[test]
fn visible_covered_member_still_paints_the_offscreen_anchor_value_once() {
    on_main(|| {
        let ordinary = scrolled(false, (180.0, 60.0), false, (1, 1));
        let merged = scrolled(true, (180.0, 60.0), false, (1, 1));
        assert_eq!(
            ordinary
                .paragraph_records()
                .iter()
                .filter(|p| p.glyph_count == 2)
                .count(),
            0,
            "control: the ordinary anchor really is outside the visible window"
        );
        assert_eq!(
            merged
                .paragraph_records()
                .iter()
                .filter(|p| p.glyph_count == 2)
                .count(),
            1,
            "w5-186: a covered visible track must discover its offscreen anchor"
        );
    });
}
#[test]
fn a_fully_occluded_scrolling_suffix_does_not_shrink_the_frozen_prefix() {
    on_main(|| {
        let paint = scrolled(true, (180.0, 80.0), true, (0, 0));
        assert_eq!(
            paint
                .paragraph_records()
                .iter()
                .filter(|p| p.glyph_count == 2)
                .count(),
            1
        );
        assert!(
            paint
                .rect_fill_calls()
                .any(|(r, _)| r.size.width == 80.0 && r.size.height == 28.0),
            "the union retains its visible pinned corner when the scrolling suffix is hidden"
        );
        assert!(!paint
            .rect_fill_calls()
            .any(|(r, _)| r.size.width < 0.0 || r.size.height < 0.0));
    });
}
