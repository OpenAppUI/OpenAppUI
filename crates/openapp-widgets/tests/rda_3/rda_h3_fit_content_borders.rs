//! A FitContent table's INTERIOR column border is a real resize border that
//! turns autofit off — Word's AutoFit (owner 2026-10-21, point 31; heat-3
//! follow-up item 3). RED-first (compiles at base).
//!
//! Over a 2×2 FitContent table:
//! 1. hovering the interior column boundary resolves the resize cursor
//!    (`EwResize`);
//! 2. a press there is a border press (no cell edit opens), and the drag holds
//!    the resize cursor (mid-drag, below the table, the cursor is `EwResize`);
//! 3. the drag converts the table to Fixed at its painted widths, then resizes
//!    with G86's pinned pair trade: column 0 grows, column 1 gives up the same
//!    width, and the table's width is unchanged;
//! 4. the other borders keep acting: a row boundary is a row resize
//!    (`NsResize`), the outer right edge a column resize (`EwResize`).
//!
//! RED at base: heat-3 round 2 skipped interior FitContent boundaries (no
//! cursor, no hold, the press fell to the cell) — the behaviour this module
//! pinned before item 3.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::any::Any;

use openapp_geo::space::Point as SpacePoint;
use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_text::{
    DocCaret, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell, TableSizing,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 600.0,
    height: 400.0,
};
const TABLE: usize = 1;

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    read: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    read(
        (arena.get(root).expect("root") as &dyn Any)
            .downcast_ref::<RichDocArea>()
            .expect("a RichDocArea"),
    )
}

#[test]
fn a_fit_content_tables_interior_column_border_turns_autofit_off() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), 2, 2);
        assert!(m.set_table_cell(
            TABLE,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("alpha", RichStyle::default())
        ));
        assert!(m.set_table_cell(
            TABLE,
            CellAddr::new(0, 1),
            StyledParagraphCell::with_text("a longer second cell", RichStyle::default())
        ));
        assert!(m.set_table_sizing(TABLE, TableSizing::FitContent, &[96.0, 96.0]));
        let model = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(model.clone());
        let mut h = openapp_widgets_testkit::mount(WIN, move || area);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let (c00, c01) = with_area(&h, root, |a| {
            (
                a.table_cell_rect_for_test(TABLE, 0, 0).expect("cell (0,0)"),
                a.table_cell_rect_for_test(TABLE, 0, 1).expect("cell (0,1)"),
            )
        });
        let cursor = |h: &HeadlessHarness<WidgetApp>, p: Point| {
            with_area(h, root, |a| {
                <RichDocArea as Widget>::cursor_icon(a, SpacePoint::new(p.x, p.y))
            })
        };
        let boundary = Point::new(
            (c00.origin.x + c00.size.width + c01.origin.x) / 2.0,
            c00.origin.y + c00.size.height / 2.0,
        );
        let row_edge = Point::new(
            c00.origin.x + c00.size.width / 4.0,
            c00.origin.y + c00.size.height + 0.5,
        );
        let outer_right = Point::new(
            c01.origin.x + c01.size.width + 0.5,
            c01.origin.y + c01.size.height / 2.0,
        );

        assert_eq!(
            cursor(&h, row_edge),
            Some(CursorIcon::NsResize),
            "a row boundary resizes its row"
        );
        assert_eq!(
            cursor(&h, outer_right),
            Some(CursorIcon::EwResize),
            "the outer right edge resizes the table"
        );
        assert_eq!(
            cursor(&h, boundary),
            Some(CursorIcon::EwResize),
            "a FitContent table's interior column boundary is a resize border (a drag turns autofit off)"
        );

        let state = |model: &SharedRichDocModel| {
            let doc = model.borrow_untracked();
            let t = doc.block(TABLE).as_table().unwrap();
            (t.sizing(), t.col_width(0), t.col_width(1))
        };
        assert_eq!(
            state(&model).0,
            TableSizing::FitContent,
            "precondition: the table fits its content"
        );
        let (painted0, painted1) = (c00.size.width, c01.size.width);
        let dx = 30.0;
        let _ = h.mouse_move(boundary);
        let _ = h.dispatch_event(
            &input_recipe::MouseDown {
                pos: boundary,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.tick();
        let dragged = Point::new(boundary.x + dx, boundary.y);
        let below = Point::new(dragged.x, WIN.height - 20.0);
        let _ = h.mouse_move(dragged);
        let _ = h.mouse_move(below);
        let _ = h.tick();
        let mid_drag = h.last_resolved_cursor();
        let _ = h.mouse_up(below);
        let _ = h.tick();
        assert_eq!(
            mid_drag,
            CursorIcon::EwResize,
            "the drag holds the resize cursor until release"
        );
        assert!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()).is_none(),
            "a border press opens no cell edit"
        );
        let (sizing, w0, w1) = state(&model);
        assert_eq!(
            sizing,
            TableSizing::Fixed,
            "the drag converted the table to Fixed (autofit off)"
        );
        assert!(
            (w0 - (painted0 + dx)).abs() < 0.5,
            "column 0 grew by the drag from its painted width: {painted0} + {dx} -> {w0}"
        );
        assert!(
            (w0 + w1 - (painted0 + painted1)).abs() < 0.5,
            "G86's pair trade: column 1 gave up the same width, the table's width is unchanged ({} -> {})",
            painted0 + painted1,
            w0 + w1
        );
    });
}
