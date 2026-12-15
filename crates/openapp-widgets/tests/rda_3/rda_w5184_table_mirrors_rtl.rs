//! **w5-184 — a RichDocArea table mirrors under a right-to-left window.**
//!
//! The grid's logical column 0 stayed at the LEFT under Rtl while every other
//! row host mirrors. The rule: under Rtl the logical column 0 sits at the
//! trailing (right) edge and columns run leftward, and every reader follows
//! the mirrored grid through ONE column geometry — the cell hit-test, the
//! border drag (G37 / G86, the pointer delta read as a logical delta), the
//! w5-178 insert "+", and the CELL-mode arrows (VISUAL, TableView's rule).
//!
//! Observables: the published cell rects, a click entering a cell, the cursor,
//! the model's column widths, the active cell. Geometry is derived from the
//! published rects, never hard-coded.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::Styled as _;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// Leading paragraph 0 · table 1 · trailing paragraph 2.
const TABLE: usize = 1;

struct Rig {
    model: openapp_text::SharedRichDocModel,
    h: HeadlessHarness<WidgetApp>,
    handle: RichDocAreaHandle,
    root: WidgetId,
}

fn rig(cols: u32) -> Rig {
    let model = {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), 2, cols);
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut()
        .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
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
    /// `(left, top, right, bottom)` of cell (row, col), window space.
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
        let local = openapp_geo::space::Point::new(p.x, p.y);
        self.with_area(|a| <RichDocArea as Widget>::cursor_icon(a, local))
    }

    fn col_width(&self, col: u32) -> f32 {
        self.model
            .borrow()
            .block(TABLE)
            .as_table()
            .expect("table")
            .col_width(col)
    }
    fn cols(&self) -> u32 {
        self.model
            .borrow()
            .block(TABLE)
            .as_table()
            .expect("table")
            .cols()
    }
    fn editing_cell(&self) -> Option<CellAddr> {
        self.with_area(|a| a.editing_cell_for_test().peek())
    }
}

fn mid(a: f32, b: f32) -> f32 {
    (a + b) / 2.0
}

// ── (1) the grid mirrors: column 0 at the right, a click there enters (0,0) ─

#[test]
fn under_rtl_column_zero_sits_at_the_right_and_a_click_there_enters_it() {
    on_main(|| {
        let mut r = rig(2);
        let (l0, t0, r0, b0) = r.cell(0, 0);
        let (l1, _, r1, _) = r.cell(0, 1);
        assert!(
            l0 > l1,
            "Rtl: the logical column 0 ({l0}..{r0}) sits RIGHT of column 1 ({l1}..{r1})"
        );
        {
            let __w606_arg_0 = Point::new(mid(l0, r0), mid(t0, b0));
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
            };
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
        };
        assert_eq!(
            r.editing_cell(),
            Some(CellAddr::new(0, 0)),
            "a click on the RIGHT cell enters (0,0)"
        );
    });
}

// ── (2) the border drag mirrors ────────────────────────────────────────────

#[test]
fn under_rtl_dragging_the_col_0_1_boundary_left_widens_column_zero() {
    on_main(|| {
        let mut r = rig(2);
        let (l0, t0, _, b0) = r.cell(0, 0);
        let (l1, _, r1, _) = r.cell(0, 1);
        assert!(
            l0 > l1,
            "precondition (arm 1): column 0 is right of column 1"
        );
        // The boundary between column 0 and column 1 is column 0's LEFT
        // (trailing) edge under Rtl == column 1's right edge.
        let x = mid(l0, r1);
        let y = mid(t0, b0);
        assert_eq!(
            r.cursor_at(Point::new(x, y)),
            Some(CursorIcon::EwResize),
            "the 0|1 boundary is a resize edge"
        );
        let w0 = r.col_width(0);
        {
            let __w606_arg_0 = Point::new(x, y);
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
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
        };
        {
            let __w606_arg_0 = Point::new(x - 30.0, y);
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
        };
        {
            let __w606_arg_0 = Point::new(x - 30.0, y);
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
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
        assert!(
            r.col_width(0) > w0,
            "dragging the trailing edge of column 0 LEFTWARD widens column 0 ({w0} -> {})",
            r.col_width(0)
        );
    });
}

#[test]
fn under_rtl_the_leading_outer_drag_resizes_column_zero_keeping_the_trailing_edge() {
    on_main(|| {
        let mut r = rig(2);
        let (l0, t0, r0, b0) = r.cell(0, 0);
        let (l1, _, _, _) = r.cell(0, 1);
        assert!(
            l0 > l1,
            "precondition (arm 1): column 0 is right of column 1"
        );
        let (grid_left, grid_right) = (l1, r0);
        let y = mid(t0, b0);
        let w0 = r0 - l0;
        // The LEADING outer edge is the grid's RIGHT edge under Rtl.
        {
            let __w606_arg_0 = Point::new(grid_right, y);
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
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
        };
        {
            let __w606_arg_0 = Point::new(grid_right - 30.0, y);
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
        };
        {
            let __w606_arg_0 = Point::new(grid_right - 30.0, y);
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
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
        let (nl0, _, nr0, _) = r.cell(0, 0);
        let (nl1, _, _, _) = r.cell(0, 1);
        assert!(
            (nr0 - nl0) < w0 - 10.0,
            "the leading-outer drag narrowed column 0 ({w0} -> {})",
            nr0 - nl0
        );
        assert!(
            (nl1 - grid_left).abs() < 0.5,
            "the TRAILING (left) edge stays pinned ({grid_left} -> {nl1})"
        );
    });
}

// ── (3) the w5-178 "+" follows the mirrored grid ───────────────────────────

#[test]
fn under_rtl_the_row_plus_is_in_the_right_gutter_and_the_append_column_plus_at_the_left() {
    on_main(|| {
        let mut r = rig(2);
        let (l0, _, r0, b0) = r.cell(0, 0);
        let (l1, t1, _, _) = r.cell(1, 1);
        assert!(
            l0 > l1,
            "precondition (arm 1): column 0 is right of column 1"
        );
        let y = mid(b0, t1);
        let row_plus = (0..40)
            .map(|i| Point::new(r0 + 1.0 + i as f32, y))
            .find(|p| r.cursor_at(*p) == Some(CursorIcon::Pointer))
            .expect("a row \"+\" in the gutter on the grid's LEADING (right) side");
        let _ = row_plus;
        // The append column's boundary is the grid's TRAILING (left) outer edge.
        let (_, top, _, _) = r.cell(0, 1);
        let col_plus = Point::new(l1, top);
        assert_eq!(
            r.cursor_at(col_plus),
            Some(CursorIcon::Pointer),
            "the append-column \"+\" sits on the top edge at the grid's LEFT end"
        );
        {
            let __w606_arg_0 = col_plus;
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
        };
        {
            let __w606_arg_0 = col_plus;
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
            };
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
        };
        assert_eq!(r.cols(), 3, "it appends a column");
        let id = r.with_area(|a| a.model_rc_for_test().borrow().block(TABLE).id());
        let _ = id;
        let (nl2, _, _, _) = r.cell(0, 2);
        let (nl1, _, _, _) = r.cell(0, 1);
        assert!(
            nl2 < nl1,
            "the new logical last column sits at the LEFT end"
        );
    });
}

// ── (4) CELL-mode arrows are VISUAL under Rtl (TableView's rule) ───────────

#[test]
fn under_rtl_the_cell_mode_left_arrow_moves_to_the_cell_on_the_left() {
    on_main(|| {
        let mut r = rig(2);
        let (l0, t0, r0, b0) = r.cell(0, 0);
        {
            let __w606_arg_0 = Point::new(mid(l0, r0), mid(t0, b0));
            let __w606_receiver = &mut r;
            let p: Point = __w606_arg_0;
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
            };
            {
                let __w606_arg_0 = p;
                let __w606_receiver = &mut *__w606_receiver;
                let p: Point = __w606_arg_0;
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
        };
        {
            let __w606_arg_0 = Key::Escape;
            let __w606_receiver = &mut r;
            let key: Key = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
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
        assert_eq!(
            r.handle.active_cell().map(|(_, a)| a),
            Some(CellAddr::new(0, 0)),
            "CELL mode on (0,0)"
        );
        {
            let __w606_arg_0 = Key::ArrowLeft;
            let __w606_receiver = &mut r;
            let key: Key = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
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
        assert_eq!(
            r.handle.active_cell().map(|(_, a)| a),
            Some(CellAddr::new(0, 1)),
            "under Rtl ← moves to the cell on the LEFT: the logical column 1"
        );
        {
            let __w606_arg_0 = Key::ArrowRight;
            let __w606_receiver = &mut r;
            let key: Key = __w606_arg_0;
            {
                let _ = __w606_receiver.h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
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
        assert_eq!(
            r.handle.active_cell().map(|(_, a)| a),
            Some(CellAddr::new(0, 0)),
            "→ moves back right to column 0"
        );
    });
}
