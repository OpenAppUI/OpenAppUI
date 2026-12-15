//! A click on a sortable column's header sorts the table by that column.
//!
//! `ColumnSpec::sortable` is the column's opt-in; `TableView::sort` shares the
//! table's sort (`Option<ColumnSort<ColumnId>>`) with the app, which applies
//! it to its model. The contract, driven through real pointer presses on the
//! mounted table:
//!
//! - a press on an unsorted sortable column's header sorts by it, ascending;
//! - a press on the sorted column's header reverses its order;
//! - a press on a column that is not sortable, on the body, or on a disabled
//!   table leaves the sort as it was;
//! - the bound signal is the app's own (two-way): a write from the app is
//!   what the next header press reverses;
//! - the sorted column's header shows its order (a glyph inside that column's
//!   header band), and an unsorted table draws none.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::{
    ColumnSort, ColumnSpec, ColumnWidth, Notifier, SortOrder, TableChange, TableModel,
};
use openapp_platform::EventResult;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::Renderable;
use openapp_widgets::table_view;
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

use crate::common::on_main;

const ROW_H: f32 = 22.0;
const COL_W: f32 = 100.0;
/// Inside the sticky header band (it never resolves shorter than 28).
const HEADER_Y: f32 = 14.0;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Name,
    Size,
    Kind,
}

struct Model {
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}

impl Model {
    fn new() -> Self {
        let columns = vec![
            ColumnSpec::new(Col::Name, "Name", ColumnWidth::Fixed(COL_W)).with_sortable(true),
            ColumnSpec::new(Col::Size, "Size", ColumnWidth::Fixed(COL_W))
                .with_sortable(true)
                .with_resizable(true),
            ColumnSpec::new(Col::Kind, "Kind", ColumnWidth::Fixed(COL_W)),
        ];
        Self {
            columns: Rc::new(columns),
            notifier: Notifier::new(),
        }
    }
}

impl TableModel for Model {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        8
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < 8).then_some(row)
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}

struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn press(probe: &mut RuntimeProbe, x: f32, y: f32) -> EventResult {
    let pos = Point::new(x, y);
    let pressed = probe.harness_mut().mouse_down(pos);
    let _ = probe.harness_mut().mouse_up(pos);
    probe.frames(1);
    pressed
}

fn viewport() -> Size {
    Size {
        width: 3.0 * COL_W + 20.0,
        height: 28.0 + 8.0 * ROW_H,
    }
}

fn sorted(column: Col, order: SortOrder) -> Option<ColumnSort<Col>> {
    Some(ColumnSort::new(column, order))
}

#[test]
fn header_presses_sort_reverse_and_skip_unsortable_columns() {
    let (steps, own_read) = on_main(|| {
        let sort: Signal<Option<ColumnSort<Col>>> = Signal::new(None);
        let table = table_view(Model::new())
            .row_height(ROW_H)
            .sort(sort.clone())
            .cell_template(|_row, _col, _item: &usize| PlainCell);
        let read = table.sort_signal();
        let mut probe = RuntimeProbe::mount(table, viewport(), Theme::light());
        probe.frames(2);
        let mut steps = Vec::new();
        let name_x = COL_W * 0.5;
        let size_x = COL_W * 1.4;
        let kind_x = COL_W * 2.5;
        steps.push((
            "press Name",
            press(&mut probe, name_x, HEADER_Y),
            sort.get(),
        ));
        steps.push((
            "press Name again",
            press(&mut probe, name_x, HEADER_Y),
            sort.get(),
        ));
        steps.push((
            "press Size",
            press(&mut probe, size_x, HEADER_Y),
            sort.get(),
        ));
        steps.push((
            "press Kind (not sortable)",
            press(&mut probe, kind_x, HEADER_Y),
            sort.get(),
        ));
        steps.push((
            "press the body",
            press(&mut probe, name_x, 28.0 + 2.5 * ROW_H),
            sort.get(),
        ));
        // The app writes the sort; the next press on that column reverses it.
        sort.set(sorted(Col::Name, SortOrder::Descending));
        probe.frames(1);
        steps.push((
            "press Name after the app sorted it descending",
            press(&mut probe, name_x, HEADER_Y),
            sort.get(),
        ));
        (steps, read.get())
    });
    let expected = [
        sorted(Col::Name, SortOrder::Ascending),
        sorted(Col::Name, SortOrder::Descending),
        sorted(Col::Size, SortOrder::Ascending),
        sorted(Col::Size, SortOrder::Ascending),
        sorted(Col::Size, SortOrder::Ascending),
        sorted(Col::Name, SortOrder::Ascending),
    ];
    for ((step, _, got), want) in steps.iter().zip(expected) {
        assert_eq!(
            *got, want,
            "after `{step}` the bound sort must be {want:?}, got {got:?}"
        );
    }
    assert_eq!(
        steps[0].1,
        EventResult::Handled,
        "a press that sorts is handled"
    );
    assert_eq!(
        steps[3].1,
        EventResult::Ignored,
        "a press on a header that is not sortable is not handled"
    );
    assert_eq!(
        own_read,
        sorted(Col::Name, SortOrder::Ascending),
        "`sort_signal` reads the bound signal"
    );
}

#[test]
fn a_disabled_table_does_not_sort() {
    let after = on_main(|| {
        let table = table_view(Model::new())
            .row_height(ROW_H)
            .disabled(true)
            .cell_template(|_row, _col, _item: &usize| PlainCell);
        let read = table.sort_signal();
        let mut probe = RuntimeProbe::mount(table, viewport(), Theme::light());
        probe.frames(2);
        press(&mut probe, COL_W * 0.5, HEADER_Y);
        read.get()
    });
    assert_eq!(after, None, "a disabled table takes no input, so no sort");
}

#[test]
fn the_sorted_column_header_shows_its_order() {
    let (unsorted, sorted_images) = on_main(|| {
        let sort: Signal<Option<ColumnSort<Col>>> = Signal::new(None);
        let table = table_view(Model::new())
            .row_height(ROW_H)
            .sort(sort.clone())
            .cell_template(|_row, _col, _item: &usize| PlainCell);
        let mut probe = RuntimeProbe::mount(table, viewport(), Theme::light());
        probe.frames(2);
        let unsorted = probe.paint_mock().image_rects;
        sort.set(sorted(Col::Size, SortOrder::Ascending));
        probe.frames(1);
        (unsorted, probe.paint_mock().image_rects)
    });
    let in_header =
        |rects: &[openapp_geo::space::Rect<openapp_geo::space::Committed>], lo: f32, hi: f32| {
            rects
                .iter()
                .filter(|r| {
                    let cx = r.origin.x + r.size.width * 0.5;
                    let cy = r.origin.y + r.size.height * 0.5;
                    (lo..hi).contains(&cx) && (0.0..28.0).contains(&cy)
                })
                .count()
        };
    assert_eq!(
        in_header(&unsorted, 0.0, 3.0 * COL_W),
        0,
        "an unsorted table marks no header: {unsorted:?}"
    );
    assert_eq!(
        in_header(&sorted_images, COL_W, 2.0 * COL_W),
        1,
        "the sorted column's header shows its order (one glyph in its band): {sorted_images:?}"
    );
    assert_eq!(
        in_header(&sorted_images, 0.0, COL_W) + in_header(&sorted_images, 2.0 * COL_W, 3.0 * COL_W),
        0,
        "only the sorted column's header is marked: {sorted_images:?}"
    );
}
