//! **w5-178 — the table's built-in insert affordance.** RichDocArea paints and
//! hit-tests the table's border drag and cell entry, but inserting a row or a
//! column had no pointer affordance at all.
//!
//! The rule: a small "+" at every row boundary (in the gutter on the grid's
//! leading side, rows `0..=rows`) and every column boundary (centred on the
//! grid's top outer edge, columns `0..=cols` — never over the previous block's
//! text). The "+" is revealed while the pointer
//! is on it, and its rect IS its hit rect (painted ⇔ grabbable). Pressing it
//! calls the ONE table door (w6-04d), so each insert is one undo step. The
//! "+" follows the GRID: tables do not mirror under Rtl (w5-184), so the
//! append-column "+" sits at the grid's logical end, whichever side that is.
//!
//! Observables: `Widget::cursor_icon`, painted pixels (revealed only while
//! hovered), the model, `RichDocAreaHandle::undo`. The "+" positions are
//! FOUND by scanning the gutter with the cursor, never hard-coded.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::any::Any;

use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, PageSetup, RichDocModel, RichStyle, StyledParagraphCell};
use openapp_widget::Styled as _;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};
/// Leading paragraph 0 · table 1 · trailing paragraph 2.
const TABLE: usize = 1;

fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(420.0)
        .with_page_height(300.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

struct Rig {
    model: openapp_text::SharedRichDocModel,
    h: HeadlessHarness<WidgetApp>,
    handle: RichDocAreaHandle,
    root: WidgetId,
}

/// A 2×2 table with labelled cells ("r0c0" …), continuous or paged (+ zoom).
fn rig(paged: bool, zoom: f32, dir: LayoutDirection) -> Rig {
    let model = {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.insert_table_block(DocCaret::start(), 2, 2);
        for r in 0..2 {
            for c in 0..2 {
                assert!(m.set_table_cell(
                    TABLE,
                    CellAddr::new(r, c),
                    StyledParagraphCell::with_text(format!("r{r}c{c}"), RichStyle::plain()),
                ));
            }
        }
        openapp_text::SharedRichDocModel::new(m)
    };
    let mut area = rich_doc_area_shared(model.clone()).font_size(16.0);
    if paged {
        area = area.paged(true);
    }
    if zoom != 1.0 {
        area = area.page_zoom(zoom);
    }
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    if dir.is_rtl() {
        h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    }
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
    Rig {
        model,
        h,
        handle,
        root,
    }
}

impl Rig {
    fn with_area<R>(&self, f: impl FnOnce(&RichDocArea) -> R) -> R {
        let runtime = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();
        let area = (arena.get(self.root).expect("root present") as &dyn Any)
            .downcast_ref::<RichDocArea>()
            .expect("root is a RichDocArea");
        f(area)
    }
    /// Window-space rect of cell (row, col) (the root sits at the window origin).
    fn cell(&self, row: u32, col: u32) -> (f32, f32, f32, f32) {
        let r = self
            .with_area(|a| a.table_cell_rect_for_test(TABLE, row, col))
            .expect("cell rect published");
        (
            r.origin.x,
            r.origin.y,
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        )
    }
    fn cursor_at(&self, p: Point) -> Option<CursorIcon> {
        let owner = self
            .h
            .widget_bounds(self.root)
            .expect("native editor allocation");
        let local = openapp_geo::space::Point::new(p.x - owner.origin.x, p.y - owner.origin.y);
        self.with_area(|a| <RichDocArea as Widget>::cursor_icon(a, local))
    }

    fn shape(&self) -> (u32, u32) {
        let m = self.model.borrow();
        let t = m.block(TABLE).as_table().expect("table");
        (t.rows(), t.cols())
    }
    fn cell_text(&self, row: u32, col: u32) -> String {
        let m = self.model.borrow();
        m.block(TABLE)
            .as_table()
            .expect("table")
            .cell(CellAddr::new(row, col))
            .map(|c| c.flat_text())
            .unwrap_or_default()
    }
    /// Scan from `from` stepping by `(dx, dy)` for `n` steps; the first point
    /// whose cursor is the "+"'s `Pointer`.
    fn find_plus(&self, from: Point, dx: f32, dy: f32, n: usize) -> Option<Point> {
        (0..n)
            .map(|i| Point::new(from.x + dx * i as f32, from.y + dy * i as f32))
            .find(|p| self.cursor_at(*p) == Some(CursorIcon::Pointer))
    }
    /// The pixels of a small square around `p`.
    fn patch(&mut self, p: Point) -> Vec<[u8; 4]> {
        let mut v = Vec::new();
        for dy in -3..=3 {
            for dx in -3..=3 {
                v.push(
                    self.h
                        .pixel_at_logical((p.x + dx as f32).max(0.0), (p.y + dy as f32).max(0.0)),
                );
            }
        }
        v
    }
}

/// The row "+" for the boundary between row 0 and row 1, found in the gutter
/// on the grid's leading side (scanning LEFT from the grid edge).
fn row_plus_between_0_and_1(r: &Rig) -> Point {
    let (left, _, _, bottom0) = r.cell(0, 0);
    let (_, top1, _, _) = r.cell(1, 0);
    let y = (bottom0 + top1) / 2.0;
    r.find_plus(Point::new(left - 1.0, y), -1.0, 0.0, 40)
        .unwrap_or_else(|| {
            panic!("a row \"+\" is in the leading gutter beside the row 0|1 boundary (y={y})")
        })
}

/// A row "+" in the leading gutter of the table, in EITHER view mode: scan the
/// gutter left of the table's placed band (`block_rects`, mode-agnostic; the
/// cell-rect helper is continuous-only) for the first `Pointer` point.
fn any_row_plus(r: &Rig) -> Point {
    let id = r.with_area(|a| a.model_rc_for_test().borrow().block(TABLE).id());
    let rects = r.with_area(|a| a.handle().block_rects(id));
    let band = rects.first().expect("the table is placed").rect;
    let (left, top, bottom) = (
        band.origin.x,
        band.origin.y,
        band.origin.y + band.size.height,
    );
    let mut y = top;
    while y <= bottom {
        if let Some(p) = r.find_plus(Point::new(left - 1.0, y), -1.0, 0.0, 40) {
            return p;
        }
        y += 1.0;
    }
    panic!("a row \"+\" is in the leading gutter of the table band {band:?}")
}

// ── (1) a row "+" grabs (Pointer) and is painted exactly while hovered ──────

#[test]
fn a_row_plus_sits_in_the_leading_gutter_and_paints_exactly_while_hovered() {
    on_main(|| {
        for (paged, zoom) in [(false, 1.0), (true, 1.0), (true, 1.5)] {
            let mut r = rig(paged, zoom, LayoutDirection::Ltr);
            let plus = any_row_plus(&r);
            let far = Point::new(WIN.width - 4.0, WIN.height - 4.0);
            {
                let __w606_arg_0 = far;
                let __w606_receiver = &mut r;
                let p: Point = __w606_arg_0;
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            let unhovered = r.patch(plus);
            {
                let __w606_arg_0 = plus;
                let __w606_receiver = &mut r;
                let p: Point = __w606_arg_0;
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            let hovered = r.patch(plus);
            assert_ne!(
                hovered, unhovered,
                "paged={paged} zoom={zoom}: the \"+\" at {plus:?} is painted while hovered"
            );
            {
                let __w606_arg_0 = far;
                let __w606_receiver = &mut r;
                let p: Point = __w606_arg_0;
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            assert_eq!(
                r.patch(plus),
                unhovered,
                "paged={paged} zoom={zoom}: the \"+\" disappears when the pointer leaves"
            );
        }
    });
}

// ── (2) pressing a row / column "+" inserts through the door, one undo step ─

#[test]
fn pressing_the_row_plus_inserts_a_row_at_that_boundary_and_undoes_in_one_step() {
    on_main(|| {
        let mut r = rig(false, 1.0, LayoutDirection::Ltr);
        let plus = row_plus_between_0_and_1(&r);
        {
            let __w606_arg_0 = plus;
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        {
            let __w606_receiver = &mut r;
            let p: Point = plus;

            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        assert_eq!(r.shape(), (3, 2), "one row inserted");
        assert_eq!(r.cell_text(0, 0), "r0c0", "row 0 stays");
        assert_eq!(
            r.cell_text(1, 0),
            "",
            "the new row sits AT the 0|1 boundary (index 1)"
        );
        assert_eq!(r.cell_text(2, 0), "r1c0", "the old row 1 moved down");
        assert!(r.handle.undo(), "one undo step");
        {
            let __w606_frame_count: u64 = 2;
            let _ = r.h.now();
            for _ in 0..__w606_frame_count {
                let _ = r.h.tick();
            }
        };
        assert_eq!(r.shape(), (2, 2), "ONE undo removes the inserted row");
        assert_eq!(r.cell_text(1, 0), "r1c0");
    });
}

#[test]
fn pressing_the_top_column_plus_at_the_first_boundary_inserts_column_zero() {
    on_main(|| {
        let mut r = rig(false, 1.0, LayoutDirection::Ltr);
        let (left, top, _, _) = r.cell(0, 0);
        let plus = r
            .find_plus(Point::new(left, top - 1.0), 0.0, -1.0, 40)
            .expect("a column \"+\" sits on the grid's top outer edge at its left outer boundary");
        {
            let __w606_arg_0 = plus;
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        {
            let __w606_receiver = &mut r;
            let p: Point = plus;

            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                __w606_receiver.h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = __w606_receiver.h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_receiver.h.tick();
                }
            };
        };
        assert_eq!(r.shape(), (2, 3), "one column inserted");
        assert_eq!(r.cell_text(0, 0), "", "the new column is column 0");
        assert_eq!(r.cell_text(0, 1), "r0c0");
        assert!(r.handle.undo());
        {
            let __w606_frame_count: u64 = 2;
            let _ = r.h.now();
            for _ in 0..__w606_frame_count {
                let _ = r.h.tick();
            }
        };
        assert_eq!(r.shape(), (2, 2), "ONE undo removes the inserted column");
    });
}

// ── (3) the append-column "+" sits at the GRID's logical end (Ltr = Rtl) ────

#[test]
fn the_append_column_plus_sits_at_the_grids_logical_end_in_both_directions() {
    on_main(|| {
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut r = rig(false, 1.0, dir);
            // The grid mirrors, so the logical end is the TRAILING side: the
            // right in Ltr, the LEFT under Rtl.
            let (l1, top, r1, _) = r.cell(0, 1);
            let (l0, _, _, _) = r.cell(0, 0);
            let end_x = if dir.is_rtl() {
                assert!(l1 < l0, "Rtl: the last column sits LEFT of column 0");
                l1
            } else {
                assert!(l1 > l0, "Ltr: the last column sits right of column 0");
                r1
            };
            let plus = r
                .find_plus(Point::new(end_x, top - 1.0), 0.0, -1.0, 40)
                .unwrap_or_else(|| panic!("{dir:?}: a column \"+\" sits on the top edge at the grid's logical end (x={end_x})"));
            {
                let __w606_arg_0 = plus;
                let __w606_receiver = &mut r;
                let p: Point = __w606_arg_0;
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            {
                let __w606_receiver = &mut r;
                let p: Point = plus;

                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            assert_eq!(r.shape(), (2, 3), "{dir:?}: one column appended");
            assert_eq!(
                r.cell_text(0, 1),
                "r0c1",
                "{dir:?}: the old last column keeps its index"
            );
            assert_eq!(
                r.cell_text(0, 2),
                "",
                "{dir:?}: the new column is the logical END"
            );
        }
    });
}

// ── (3b) the column "+" never covers the previous block's text ─────────────

#[test]
fn a_click_on_the_text_just_above_the_table_never_lands_on_a_column_plus() {
    on_main(|| {
        // Paragraph WITH text right above the table: its line box ends a block
        // gap above the grid's top edge.
        let model = {
            let mut m = RichDocModel::new();
            m.push_paragraph("gjpqy descenders above the table", RichStyle::plain());
            let last = m.block_count() - 1;
            m.insert_table_after_block(last, 2, 2);
            openapp_text::SharedRichDocModel::new(m)
        };
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
        let r = Rig {
            model: model.clone(),
            handle: {
                let runtime = h.app().runtime(WindowId::MAIN).unwrap();
                let arena = runtime.arena();
                (arena.get(root).unwrap() as &dyn Any)
                    .downcast_ref::<RichDocArea>()
                    .unwrap()
                    .handle()
            },
            h,
            root,
        };
        let mut r = r;
        let (para_id, table_block) = {
            let m = r.model.borrow();
            let table = (0..m.block_count())
                .find(|&i| m.block(i).as_table().is_some())
                .expect("the table");
            assert!(
                m.block(table - 1).as_table().is_none(),
                "a paragraph sits right above the table"
            );
            (m.block(table - 1).id(), table)
        };
        let para = r
            .with_area(|a| a.handle().block_rects(para_id))
            .first()
            .expect("the paragraph is placed")
            .rect;
        let text_bottom = para.origin.y + para.size.height - 1.0;
        let cells = r.with_area(|a| {
            (0..2)
                .map(|c| a.table_cell_rect_for_test(table_block, 0, c).expect("cell"))
                .collect::<Vec<_>>()
        });
        let boundaries = [
            cells[0].origin.x,
            cells[0].origin.x + cells[0].size.width,
            cells[1].origin.x + cells[1].size.width,
        ];
        for x in boundaries {
            let p = Point::new(x, text_bottom);
            assert_ne!(
                r.cursor_at(p),
                Some(CursorIcon::Pointer),
                "the paragraph's last line at x={x} is text, not a \"+\""
            );
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut r;
                let p: Point = __w606_arg_0;
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            {
                let __w606_receiver = &mut r;
                let p: Point = p;

                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let _ = __w606_receiver.h.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    __w606_receiver.h.tick()
                };
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_receiver.h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.h.tick();
                    }
                };
            };
            let cols = r
                .model
                .borrow()
                .block(table_block)
                .as_table()
                .expect("table")
                .cols();
            assert_eq!(
                cols, 2,
                "a click on the text above the table at x={x} inserted no column"
            );
        }
    });
}

// ── (4) AP#15 source arm: the hover vocabulary + the umbrella reach ─────────

#[test]
fn the_insert_affordance_has_a_public_hover_arm_and_reaches_the_umbrella() {
    let rda =
        rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/rich_doc_area.rs"))
            .expect("read rich_doc_area.rs");
    assert!(
        rda.contains("pub enum DocTableInsert"),
        "rich_doc_area.rs declares `pub enum DocTableInsert`"
    );
    assert!(
        rda.contains("pub table_insert: Option<DocTableInsert>,"),
        "DocHoverTarget carries `pub table_insert: Option<DocTableInsert>` beside `table_edge`"
    );
    let lib = rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
        .expect("read lib.rs");
    assert!(
        lib.contains("DocTableInsert"),
        "openapp-widgets exports DocTableInsert"
    );
    let umbrella = rda_source::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp/src/lib.rs"
    ))
    .expect("read openapp lib.rs");
    assert!(
        umbrella.contains("DocTableInsert"),
        "the openapp umbrella re-exports DocTableInsert"
    );
}
