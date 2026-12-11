//! **BT1 (B18, p5-3-16 slice) — `TableView` column-layout.** Phase 5.3
//! p5-3-16. INDEX behavioral registry row B18 ("columns/headers (TableView)").
//!
//! ## What this pins (band-aid-immune)
//!
//! A model with a `Fixed(80)` column + two `Flex(1)` columns, painted into a
//! viewport of width 480, must lay each visible cell into the D.4 x-extent
//! distribution:
//!
//! - col0 (`Fixed(80)`):  x = 0,   w = 80
//! - col1 (`Flex(1)`):    x = 80,  w = 200   (leftover 400, split 1:1)
//! - col2 (`Flex(1)`):    x = 280, w = 200
//!
//! The observable is the **REAL painted cell rect** — each cell template paints
//! a per-column-colored fill, and the witness reads the painted `FillRect`
//! origin.x / width off the mock buffer. NOT a computed return value.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the D.4 column x-extent distribution (e.g. dividing the viewport
//! evenly, or ignoring the Fixed reserve) shifts the painted cell rects off the
//! expected x-starts/widths → re-RED. Do NOT weaken, ignore, invert, or delete
//! this witness to pass.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::{Color, Paint};
use openapp_signals::SignalScope;
use openapp_widget::Renderable;
use openapp_widgets::table_view;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

const ROW_H: f32 = 22.0;
const HEADER_H: f32 = 28.0;

// ── A typed ColumnId (the §4 non-negotiable). ──────────────────────────────
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Fixed,
    FlexA,
    FlexB,
}

// ── A test-local TableModel: 3 columns (Fixed(80), Flex(1), Flex(1)) over the
//    public TableSubstrate change channel. Cells return the column id so the
//    template can color per column. ─────────────────────────────────────────
#[derive(Clone)]
struct ColModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl ColModel {
    fn new(rows: usize) -> Self {
        let columns = vec![
            ColumnSpec::new(Col::Fixed, "Fixed", ColumnWidth::Fixed(80.0)),
            ColumnSpec::new(Col::FlexA, "FlexA", ColumnWidth::Flex(1)),
            ColumnSpec::new(Col::FlexB, "FlexB", ColumnWidth::Flex(1)),
        ];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for ColModel {
    type Item = Col;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: Col) -> Option<Col> {
        if row < self.rows {
            Some(col)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for ColModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A leaf cell widget that paints a solid fill of `color` across its bounds, so
// the witness can read its painted rect off the mock.
struct ColorCell {
    color: Color,
}
impl Renderable for ColorCell {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl openapp_widget::Widget for ColorCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const C_FIXED: Color = Color::from_rgba_u32(0x11_00_00_FF);
const C_FLEXA: Color = Color::from_rgba_u32(0x00_22_00_FF);
const C_FLEXB: Color = Color::from_rgba_u32(0x00_00_33_FF);

fn color_for(col: Col) -> Color {
    match col {
        Col::Fixed => C_FIXED,
        Col::FlexA => C_FLEXA,
        Col::FlexB => C_FLEXB,
    }
}

#[test]
fn bt1_column_layout_paints_cells_at_the_fixed_flex_x_extents() {
    // 5 rows; viewport 480 wide, tall enough that all rows are visible.
    let bounds: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 480.0,
                height: HEADER_H + 5.0 * ROW_H,
            },
        };

    // Collect the painted cell rect (origin.x, width) for each column color
    // from the FINAL frame.
    let (fixed_rect, flexa_rect, flexb_rect) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = ColModel::new(5);
            let tv = table_view(model)
                .row_height(ROW_H)
                .cell_template(|_row, col, item: &Col| {
                    // The item IS the column id (ColModel::cell returns the
                    // column); color the fill by it.
                    debug_assert_eq!(*item, col);
                    ColorCell {
                        color: color_for(col),
                    }
                });

            // ≥2 frames (the model subscribe/notify settle). The
            // mounted table's runtime paint — its cells are the mounted rows'
            // children (w6-05b2-ii).
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                tv,
                bounds.size,
                openapp_style::Theme::light(),
            );
            probe.frames(2);
            let mock: MockPainter = probe.paint_mock();

            // Find the FIRST FillRect of each column color (the body cell ink;
            // no backdrop or box fill takes a cell color, and the header band
            // paints paragraphs not fills, so every FillRect of a cell color
            // is a genuine cell rect).
            let find = |want: Color| -> Option<(f32, f32)> {
                mock.calls.iter().find_map(|c| match c {
                    PaintCall::FillRect {
                        rect,
                        paint: Paint::Solid(color),
                    } if *color == want => Some((rect.origin.x, rect.size.width)),
                    _ => None,
                })
            };
            (find(C_FIXED), find(C_FLEXA), find(C_FLEXB))
        })
    });

    let fixed_rect = fixed_rect.expect("BT1: the Fixed column's cell must reach PAINT");
    let flexa_rect = flexa_rect.expect("BT1: the FlexA column's cell must reach PAINT");
    let flexb_rect = flexb_rect.expect("BT1: the FlexB column's cell must reach PAINT");

    // col0 Fixed(80): x=0, w=80.
    assert!(
        (fixed_rect.0 - 0.0).abs() < 0.5 && (fixed_rect.1 - 80.0).abs() < 0.5,
        "BT1: the Fixed(80) column's painted cell must be at x=0 w=80, got x={} w={}. \
         Reverting the D.4 column x-extent distribution shifts this → re-RED.",
        fixed_rect.0,
        fixed_rect.1
    );
    // col1 Flex(1): x=80, w=200 (leftover 480-80=400, split 1:1 → 200 each).
    assert!(
        (flexa_rect.0 - 80.0).abs() < 0.5 && (flexa_rect.1 - 200.0).abs() < 0.5,
        "BT1: the first Flex(1) column's painted cell must be at x=80 w=200 \
         (leftover 400 split 1:1), got x={} w={}.",
        flexa_rect.0,
        flexa_rect.1
    );
    // col2 Flex(1): x=280, w=200.
    assert!(
        (flexb_rect.0 - 280.0).abs() < 0.5 && (flexb_rect.1 - 200.0).abs() < 0.5,
        "BT1: the second Flex(1) column's painted cell must be at x=280 w=200, got x={} w={}.",
        flexb_rect.0,
        flexb_rect.1
    );
}
