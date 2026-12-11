//! ══════════════════════════════════════════════════════════════════════════
//! SheetView KEYBOARD CURSOR + click-to-select + selection paint (owner-
//! commissioned addendum, 2026-08-02) — behavioral witness, authored RED-FIRST.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Closes the WIDGETS.md §71 IS-NOT gap the doc foldback recorded: the GR2
//! [`Selection2D`] cursor (`move_active`, `click`) is fully built and tested in
//! `openapp-grid` but was unreached from the widget — `SheetView::handle` had
//! only mouse arms, a body-cell click was `Ignored`, and (a second recorded
//! honesty gap) the selection was NEVER painted: `select_row` marked
//! paint-dirty but no paint path read `selection`, so the "highlighted row" was
//! invisible.
//!
//! The GREEN contract this witness pins (all through the ONE GR2 selection —
//! no parallel cursor state):
//!   • `SheetView` is focusable (KeyDown reaches it when focused — the
//!     TableView `is_focusable` idiom, table_view.rs:996).
//!   • A body-cell MouseDown resolves the cell under the pointer through the
//!     SAME frozen-aware axis translation the header hit-tests use
//!     (`index_at` on both axes) and REPLACES the selection via
//!     `Selection2D::click` (spreadsheet UX — one active cell, one rect).
//!   • Arrow keys route into `Selection2D::move_active` (saturating at the
//!     0-edges); SHIFT extends (`extend_to`) keeping the anchor; Tab /
//!     Shift+Tab move right/left; Home jumps to column 0 of the active row;
//!     Cmd+Home jumps to (0,0).
//!   • The cursor SCROLL-FOLLOWS: moving the active cell below the fold
//!     adjusts the shared [`ScrollController`] so the active cell's body rect
//!     stays inside the viewport (the TableView `scroll_row_into_view` parity,
//!     2D).
//!   • The selection PAINTS: every visible selected cell gets a translucent
//!     wash fill over its exact cell rect, and the ACTIVE cell additionally
//!     gets a `ACTIVE_OUTLINE_THICKNESS`-thick outline on its four edges (the
//!     Excel heavy-border affordance). Pinned by MockPainter record geometry.
//!   • Cmd+C / Cmd+V route into the ALREADY-LANDED clipboard verbs
//!     (`copy_selection_to_clipboard` / `paste_at(active)`) — giving the two
//!     AP#11-deferred surfaces their real framework caller.
//!
//! Geometry constants MUST mirror sheet_view.rs (the FT-10 witness idiom).

use openapp_geo::{Rect, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter};

// ── Constants — MUST mirror sheet_view.rs. ──────────────────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;
/// The active-cell outline stroke thickness the paint contract pins.
const ACTIVE_OUTLINE_THICKNESS: f32 = 2.0;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn bounds(w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Body rect of cell `(row, col)` at scroll origin (no frozen panes).
fn cell_rect(row: usize, col: usize) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            ROW_HEADER_W + col as f32 * CELL_W,
            COL_HEADER_H + row as f32 * cell_h(),
        ),
        size: Size {
            width: CELL_W,
            height: cell_h(),
        },
    }
}

/// Expected body coordinates use the measured header declaration, not a stale
/// fixed header width. Cell pitch remains independently specified above.
fn measured_cell_rect(view: &SheetView, row: usize, col: usize) -> Rect {
    let (row_header, col_header) = view.header_bands_for_test();
    Rect {
        origin: openapp_geo::space::Point::new(
            row_header + col as f32 * CELL_W,
            col_header + row as f32 * cell_h(),
        ),
        size: Size {
            width: CELL_W,
            height: cell_h(),
        },
    }
}

/// Pointer position at the center of cell `(row, col)` at scroll origin.
fn cell_center(row: usize, col: usize) -> (f32, f32) {
    let r = cell_rect(row, col);
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ── event dispatch helpers (the FT-10 witness idiom). ───────────────────────
fn dispatch(scope: &SignalScope, w: &SheetView, e: &UiEvent) -> EventResult {
    common::refresh_widget_geometry(w, bounds(500.0, 300.0));
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}
fn cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

/// Click cell `(row, col)` at scroll origin and require it Handled.
fn click_cell(scope: &SignalScope, view: &SheetView, row: usize, col: usize) {
    let (x, y) = cell_center(row, col);
    // The widget resolves pointer → cell against its last-painted bounds; a
    // paint must have established them (each test paints before clicking).
    assert_eq!(
        dispatch(scope, view, &{
            let __w606_input_0 = x;
            let __w606_input_1 = y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        }),
        EventResult::Handled,
        "a body-cell click must be Handled (it was Ignored pre-addendum)"
    );
}

/// Record paint after the fixture explicitly prepares interaction geometry.
fn establish_paint(view: &SheetView) -> MockPainter {
    paint_into_mock(view, bounds(500.0, 300.0))
}

// ════════════════════════════════════════════════════════════════════════════
// FOCUS + CLICK-TO-SELECT
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn sheet_view_is_focusable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let view = SheetView::new(SparseGridModel::new());
            assert!(
                view.is_focusable(),
                "SheetView must be focusable so KeyDown reaches it (TableView idiom)"
            );
        });
    });
}

#[test]
fn body_cell_click_selects_the_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            click_cell(&scope, &view, 2, 1);
            let sel = view.selection_signal().get();
            assert_eq!(sel.active().row, 2, "click selects the clicked row");
            assert_eq!(sel.active().col, 1, "click selects the clicked col");
            assert_eq!(sel.rects().len(), 1, "a bare click REPLACES the selection");

            // A second click replaces again — no accumulating rects.
            click_cell(&scope, &view, 5, 3);
            let sel = view.selection_signal().get();
            assert_eq!((sel.active().row, sel.active().col), (5, 3));
            assert_eq!(sel.rects().len(), 1);
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// KEYBOARD CURSOR
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn arrow_keys_move_the_active_cell_and_saturate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            click_cell(&scope, &view, 2, 1);

            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::ArrowDown;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (3, 1)
            );
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::ArrowRight;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (3, 2)
            );
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::ArrowUp;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::ArrowLeft;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (2, 1)
            );

            // Saturation at the origin edges (Selection2D::move_active semantics).
            click_cell(&scope, &view, 0, 0);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (0, 0),
                "the cursor saturates at (0,0), never wraps or panics"
            );
        });
    });
}

#[test]
fn shift_arrow_extends_the_selection_keeping_the_anchor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            click_cell(&scope, &view, 1, 1);

            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowDown;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowDown;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(
                (sel.anchor().row, sel.anchor().col),
                (1, 1),
                "SHIFT-extension keeps the anchor at the click origin"
            );
            assert_eq!((sel.active().row, sel.active().col), (3, 1));
            let b = sel.bounding().expect("a non-empty selection has a bound");
            assert_eq!(
                (b.r0, b.c0, b.r1, b.c1),
                (1, 1, Some(3), Some(1)),
                "the extended selection bounds cover anchor..active"
            );
        });
    });
}

#[test]
fn tab_moves_right_shift_tab_moves_left() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            click_cell(&scope, &view, 4, 2);

            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::Tab;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (4, 3)
            );
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::Tab;
                    let __w606_input_1 = shift();
                    let k: Key = __w606_input_0;
                    let modifiers: Modifiers = __w606_input_1;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers,
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (4, 2)
            );
        });
    });
}

#[test]
fn home_and_cmd_home_jump() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            click_cell(&scope, &view, 3, 2);

            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (3, 0),
                "Home jumps to column 0 of the active row"
            );

            click_cell(&scope, &view, 3, 2);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::Home;
                let __w606_input_1 = cmd();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                (
                    view.selection_signal().get().active().row,
                    view.selection_signal().get().active().col
                ),
                (0, 0),
                "Cmd+Home jumps to the sheet origin"
            );
        });
    });
}

/// The follow's window is the declared viewport's committed scroll viewport
/// (the body less the band the overflowing columns' strip reserves), which
/// only a mounted sheet commits; the sheet mounts through the runtime and the
/// keys go through the harness.
#[test]
fn cursor_scroll_follows_the_active_cell_below_the_fold() {
    on_main(|| {
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = std::rc::Rc::clone(&slot);
        let mut h = common::mount_at(
            Size {
                width: 600.0,
                height: 400.0,
            },
            Size {
                width: 500.0,
                height: 300.0,
            },
            move || {
                let view = SheetView::new(SparseGridModel::new());
                *sink.borrow_mut() = Some(view.controller().clone());
                view
            },
        );
        let scroll: openapp_widgets::ScrollController =
            slot.borrow_mut().take().expect("the sheet was built");
        let (x, y) = cell_center(0, 0);
        h.mouse_down(openapp_geo::Point::new(x, y));
        h.mouse_up(openapp_geo::Point::new(x, y));

        // 300px viewport − 22px header = 278px of body ⇒ ~13 visible rows.
        // Walk the cursor to row 20 — well below the fold.
        for _ in 0..20 {
            h.press_key(Key::ArrowDown);
        }
        h.tick();

        let offset_y = scroll.offset_signal().get().y;
        assert!(
            offset_y > 0.0,
            "the cursor must scroll-follow (offset stayed {offset_y})"
        );
        // The active row's content band [20*`cell_h()`, 21*`cell_h()`) must lie
        // inside the visible scroll window [offset_y, offset_y + the scroll
        // viewport) — the body less the band (w5-115).
        let row_top = 20.0 * cell_h();
        let row_bottom = 21.0 * cell_h();
        let window_h = scroll.viewport_size_signal().get().height;
        assert!(
            window_h > 0.0 && offset_y <= row_top && row_bottom <= offset_y + window_h,
            "active row [{row_top},{row_bottom}) must be inside the scrolled \
             window [{offset_y},{})",
            offset_y + window_h
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// SELECTION PAINT — the wash + the active-cell outline
// ════════════════════════════════════════════════════════════════════════════

/// Full-cell-sized fill records exactly at `r` (the wash / substrate class).
fn full_cell_fills_at(m: &MockPainter, r: Rect) -> usize {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|f| {
            approx(f.origin.x, r.origin.x)
                && approx(f.origin.y, r.origin.y)
                && approx(f.size.width, r.size.width)
                && approx(f.size.height, r.size.height)
        })
        .count()
}

/// Outline-thickness fills lying on the edges of `r` (the active border).
fn outline_edge_fills_at(m: &MockPainter, r: Rect) -> usize {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|f| {
            let horizontal = approx(f.size.height, ACTIVE_OUTLINE_THICKNESS)
                && f.size.width >= r.size.width - 1.0
                && (approx(f.origin.y, r.origin.y)
                    || approx(f.origin.y + f.size.height, r.origin.y + r.size.height));
            let vertical = approx(f.size.width, ACTIVE_OUTLINE_THICKNESS)
                && f.size.height >= r.size.height - 1.0
                && (approx(f.origin.x, r.origin.x)
                    || approx(f.origin.x + f.size.width, r.origin.x + r.size.width));
            (horizontal || vertical)
                && f.origin.x >= r.origin.x - 1.0
                && f.origin.y >= r.origin.y - 1.0
        })
        .count()
}

#[test]
fn selection_paints_a_wash_and_the_active_cell_an_outline() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            click_cell(&scope, &view, 1, 1);

            common::refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = establish_paint(&view);
            let selected = measured_cell_rect(&view, 1, 1);
            let unselected = measured_cell_rect(&view, 5, 4);
            assert!(
                full_cell_fills_at(&m, selected) > full_cell_fills_at(&m, unselected),
                "the selected cell must carry a wash fill the unselected cell lacks \
                 (selected fills: {}, unselected: {})",
                full_cell_fills_at(&m, selected),
                full_cell_fills_at(&m, unselected)
            );
            assert!(
                outline_edge_fills_at(&m, selected) >= 4,
                "the active cell must carry a {ACTIVE_OUTLINE_THICKNESS}px outline \
                 on all four edges (found {} edge strokes)",
                outline_edge_fills_at(&m, selected)
            );
            assert_eq!(
                outline_edge_fills_at(&m, unselected),
                0,
                "an unselected cell carries no active outline"
            );
        });
    });
}

/// Which edge of a cell rect a perimeter strip lies on.
#[derive(Clone, Copy, Debug)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// Outline-thickness fills lying on ONE specific edge of `r` — the per-edge
/// refinement of [`outline_edge_fills_at`], needed because the range-perimeter
/// contract is about WHICH edges carry a strip (boundary yes, interior no).
fn edge_strip_at(m: &MockPainter, r: Rect, edge: Edge) -> usize {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|f| match edge {
            Edge::Top => {
                approx(f.size.height, ACTIVE_OUTLINE_THICKNESS)
                    && f.size.width >= r.size.width - 1.0
                    && approx(f.origin.y, r.origin.y)
                    && approx(f.origin.x, r.origin.x)
            }
            Edge::Bottom => {
                approx(f.size.height, ACTIVE_OUTLINE_THICKNESS)
                    && f.size.width >= r.size.width - 1.0
                    && approx(f.origin.y + f.size.height, r.origin.y + r.size.height)
                    && approx(f.origin.x, r.origin.x)
            }
            Edge::Left => {
                approx(f.size.width, ACTIVE_OUTLINE_THICKNESS)
                    && f.size.height >= r.size.height - 1.0
                    && approx(f.origin.x, r.origin.x)
                    && approx(f.origin.y, r.origin.y)
            }
            Edge::Right => {
                approx(f.size.width, ACTIVE_OUTLINE_THICKNESS)
                    && f.size.height >= r.size.height - 1.0
                    && approx(f.origin.x + f.size.width, r.origin.x + r.size.width)
                    && approx(f.origin.y, r.origin.y)
            }
        })
        .count()
}

/// The Excel RANGE BORDER (owner live-play ruling, 2026-08-06): a multi-cell
/// selection paints the heavy `ACTIVE_OUTLINE_THICKNESS` border around the
/// PERIMETER of the selected range — every boundary edge of every selected
/// cell whose neighbor lies outside the selection — while interior shared
/// edges stay border-free. Pre-ruling only the ACTIVE cell carried the heavy
/// border, so a filled/selected block read as one outlined cell plus a bare
/// wash (the owner's screenshot: a filled D-column band with the border only
/// on the last cell).
#[test]
fn multi_cell_selection_paints_a_range_perimeter_border() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            // A 2×2 block (1,1)..(2,2): click the anchor, Shift+Down,
            // Shift+Right — active lands at (2,2).
            click_cell(&scope, &view, 1, 1);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowDown;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowRight;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });

            common::refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = establish_paint(&view);

            // (1,2): the block's top-right NON-active corner — perimeter strips
            // on its OUTER (top + right) edges…
            let tr = measured_cell_rect(&view, 1, 2);
            assert!(
                edge_strip_at(&m, tr, Edge::Top) >= 1 && edge_strip_at(&m, tr, Edge::Right) >= 1,
                "a non-active cell on the range boundary must paint the heavy \
                 border on its outer edges (top strips: {}, right strips: {})",
                edge_strip_at(&m, tr, Edge::Top),
                edge_strip_at(&m, tr, Edge::Right)
            );
            // …and NONE on its INTERIOR (bottom + left) edges — the border is a
            // perimeter, not a per-cell box grid.
            assert_eq!(
                (
                    edge_strip_at(&m, tr, Edge::Bottom),
                    edge_strip_at(&m, tr, Edge::Left)
                ),
                (0, 0),
                "interior shared edges must stay border-free"
            );

            // (1,1): the anchor corner — outer top+left strips, interior
            // bottom+right free.
            let anchor = measured_cell_rect(&view, 1, 1);
            assert!(
                edge_strip_at(&m, anchor, Edge::Top) >= 1
                    && edge_strip_at(&m, anchor, Edge::Left) >= 1,
                "the anchor's outer edges carry the border"
            );
            assert_eq!(
                (
                    edge_strip_at(&m, anchor, Edge::Bottom),
                    edge_strip_at(&m, anchor, Edge::Right)
                ),
                (0, 0),
                "the anchor's interior edges stay free"
            );

            // The ACTIVE cell (2,2) keeps its full four-edge box (the existing
            // active contract), and a far unselected cell stays strip-free.
            assert!(
                outline_edge_fills_at(&m, measured_cell_rect(&view, 2, 2)) >= 4,
                "the active cell keeps its full heavy box"
            );
            assert_eq!(
                outline_edge_fills_at(&m, cell_rect(5, 4)),
                0,
                "unselected cells carry no border"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// CLIPBOARD KEY-BINDS — Cmd+C / Cmd+V route into the landed verbs
// ════════════════════════════════════════════════════════════════════════════

fn model_2x2_abcd() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    model.set_cell(
        CellAddr::new(0, 0),
        CellContent::Value(CellValue::Text("a".to_string())),
    );
    model.set_cell(
        CellAddr::new(0, 1),
        CellContent::Value(CellValue::Text("b".to_string())),
    );
    model.set_cell(
        CellAddr::new(1, 0),
        CellContent::Value(CellValue::Text("c".to_string())),
    );
    model.set_cell(
        CellAddr::new(1, 1),
        CellContent::Value(CellValue::Text("d".to_string())),
    );
    model
}

#[test]
fn cmd_c_copies_the_selection_cmd_v_pastes_at_the_active_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(model_2x2_abcd());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Select (0,0)..(1,1) via click + SHIFT-extension — the keyboard
            // grammar this witness lands, not set_selection.
            click_cell(&scope, &view, 0, 0);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowDown;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::ArrowRight;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });

            with_mock_backend(|| {
                assert_eq!(
                    dispatch(&scope, &view, &{
                        let __w606_input_0 = Key::Character("c".to_string());
                        let __w606_input_1 = cmd();
                        let k: Key = __w606_input_0;
                        let modifiers: Modifiers = __w606_input_1;
                        openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers,
                            repeat: false,
                        }
                        .build()
                    }),
                    EventResult::Handled,
                    "Cmd+C must be Handled by the copy key-bind"
                );
                assert_eq!(
                    Clipboard::get_text().as_deref(),
                    Some("a\tb\nc\td"),
                    "Cmd+C routes into copy_selection_to_clipboard (exact TSV)"
                );

                // Paste the block at a fresh anchor (3,0): Cmd+V at the active.
                click_cell(&scope, &view, 3, 0);
                assert_eq!(
                    dispatch(&scope, &view, &{
                        let __w606_input_0 = Key::Character("v".to_string());
                        let __w606_input_1 = cmd();
                        let k: Key = __w606_input_0;
                        let modifiers: Modifiers = __w606_input_1;
                        openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers,
                            repeat: false,
                        }
                        .build()
                    }),
                    EventResult::Handled,
                    "Cmd+V must be Handled by the paste key-bind"
                );
            });

            let model = view.model();
            let read = |r: u32, c: u32| match model.cell(CellAddr::new(r, c)) {
                Some(CellContent::Value(CellValue::Text(s))) => s,
                other => panic!("expected pasted Text at ({r},{c}), got {other:?}"),
            };
            assert_eq!(read(3, 0), "a");
            assert_eq!(read(3, 1), "b");
            assert_eq!(read(4, 0), "c");
            assert_eq!(read(4, 1), "d");
        });
    });
}
