//! Card `w6-05b3a` — SheetView's cells are paint-only items of a two-axis
//! item host (`ItemGeometry::Grid`): the runtime produces the cell pointer
//! state, damages exactly the cells whose state changed, and the cell surface
//! comes through `paint_item`. A sheet cell is no node (zero nodes per cell)
//! and the sheet cell pack declares no hover / press ink (ruling F4: a
//! spreadsheet does not hover cells) — so hover and press leave a cell's
//! pixels unchanged, while selection inks it. AX cells keep one identity per
//! `(row, col)` (`ax_key`, ruling F5).
//!
//! Measured on sniff 7b081a995e before this card: SheetView declares no item
//! host, resolves its body cells with its own `body_cell_at` /
//! `body_cell_clamped_geo`, paints the selected wash itself
//! (`paint_cell_ground` → `paint_resolved_surface`), and keys its AX cells by
//! their visible column slot.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::{column, sheet_view, ScrollController};

use crate::common::on_main;

const WIN: Size = Size {
    width: 420.0,
    height: 300.0,
};
const ROW_H: f32 = 24.0;
const COL_W: f32 = 72.0;

struct Sheet {
    h: HeadlessHarness<WidgetApp>,
    selection: Signal<Selection2D>,
    scroll: ScrollController,
}

fn model() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::<CellContent>::new();
    for r in 0..6u32 {
        for c in 0..6u32 {
            model.set_cell(
                CellAddr::new(r, c),
                CellContent::Value(CellValue::Int(i64::from(r * 10 + c))),
            );
        }
    }
    model
}

fn mount(rtl: bool, frozen: Frozen) -> Sheet {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let selection = Signal::new(Selection2D::default());
    let scroll = ScrollController::new();
    let (sel, sc) = (selection.clone(), scroll.clone());
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(
                sheet_view(model())
                    .row_axis(AxisMetrics::new(200, ROW_H))
                    .col_axis(AxisMetrics::new(60, COL_W))
                    .frozen(frozen)
                    .selection(sel.clone())
                    .scroll(sc.clone())
                    .width(WIN.width)
                    .height(WIN.height),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    if rtl {
        h.app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
    }
    frames(&mut h, 3);
    Sheet {
        h,
        selection,
        scroll,
    }
}

fn frames(h: &mut HeadlessHarness<WidgetApp>, n: u64) {
    let _ = h.now();
    for _ in 0..n {
        let _ = h.tick();
    }
}

fn move_to(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    frames(h, 1);
}

/// The published AX cell `(row, col)`: its node id and window rect.
fn ax_cell(
    h: &HeadlessHarness<WidgetApp>,
    row: usize,
    col: usize,
) -> Option<(accesskit::NodeId, Rect)> {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();
    tree.nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(row)
                && n.column_index() == Some(col)
        })
        .and_then(|(id, n)| {
            let b = n.bounds()?;
            Some((
                *id,
                Rect::new(
                    b.x0 as f32,
                    b.y0 as f32,
                    (b.x1 - b.x0) as f32,
                    (b.y1 - b.y0) as f32,
                ),
            ))
        })
}

fn cell_rect(h: &HeadlessHarness<WidgetApp>, row: usize, col: usize) -> Rect {
    ax_cell(h, row, col)
        .unwrap_or_else(|| panic!("cell ({row}, {col}) is published"))
        .1
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

fn within(d: Rect, cells: &[Rect]) -> bool {
    let (x0, y0) = (
        cells.iter().map(|c| c.origin.x).fold(f32::MAX, f32::min),
        cells.iter().map(|c| c.origin.y).fold(f32::MAX, f32::min),
    );
    let x1 = cells
        .iter()
        .map(|c| c.origin.x + c.size.width)
        .fold(f32::MIN, f32::max);
    let y1 = cells
        .iter()
        .map(|c| c.origin.y + c.size.height)
        .fold(f32::MIN, f32::max);
    d.origin.x >= x0 - 1.0
        && d.origin.y >= y0 - 1.0
        && d.origin.x + d.size.width <= x1 + 1.0
        && d.origin.y + d.size.height <= y1 + 1.0
}

/// The cell's interior pixels (inset 3 px from its rules and outline).
fn pixels(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> Vec<[u8; 4]> {
    let (phys_w, _) = h.physical_size();
    let s = phys_w as f32 / WIN.width;
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    let mut y = r.origin.y + 3.0;
    while y < r.origin.y + r.size.height - 3.0 {
        let mut x = r.origin.x + 3.0;
        while x < r.origin.x + r.size.width - 3.0 {
            let (px, py) = ((x * s) as u32, (y * s) as u32);
            let o = ((py * phys_w + px) * 4) as usize;
            out.push([fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]);
            x += 1.0;
        }
        y += 1.0;
    }
    out
}

/// AP#15 — the mechanism's sites by source presence.
#[test]
fn the_sheet_declares_its_cells_as_items_of_the_one_grid_geometry() {
    let sheet = include_str!("../../src/sheet_view.rs");
    let items = include_str!("../../../openapp-widget/src/items.rs");
    let mut findings = Vec::new();
    for (needle, why) in [
        ("fn body_cell_at(", "sheet_view.rs keeps its own body-cell inverse `body_cell_at` (the one inverse is `ItemGeometry::Grid`)"),
        ("fn body_cell_clamped_geo(", "sheet_view.rs keeps its own clamped body-cell inverse `body_cell_clamped_geo`"),
        ("fn track_screen_rect", "sheet_view.rs keeps its own cell forward map `track_screen_rect` (the one forward map is the grid geometry)"),
        // The substrate box (`CellBox`, the sheet's chrome) keeps its own
        // surface paint; the selected cell look is the item's.
        ("ResolvedSurface::of(&cell_looks.selected", "sheet_view.rs resolves and paints the selected cell look itself instead of through `paint_item`"),
        ("key: slot as u64", "sheet_view.rs keys an AX cell by its visible slot, not by `ax_key((row, col))`"),
    ] {
        if sheet.contains(needle) {
            findings.push(why.to_string());
        }
    }
    for (needle, why) in [
        (".item_host(", "SheetView declares no item host"),
        (
            "paint_item(",
            "SheetView's cell surface does not come through `paint_item`",
        ),
        (
            "ItemGeometry::Grid",
            "SheetView's item geometry is not `ItemGeometry::Grid`",
        ),
        ("ax_key(", "SheetView's AX cells are not keyed by `ax_key`"),
    ] {
        if !sheet.contains(needle) {
            findings.push(why.to_string());
        }
    }
    if !items.contains(&["Grid", "(GridGeometry)"].concat()) {
        findings.push("items.rs has no two-axis `ItemGeometry::Grid(GridGeometry)`".to_string());
    }
    assert!(
        findings.is_empty(),
        "[w6-05b3a] {} finding(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

/// The pointer sweep: moving between two cells damages exactly those two
/// cells — along a row and along a column, across the frozen seam, Ltr and
/// Rtl (the mirrored column order).
#[test]
fn a_pointer_move_between_cells_damages_exactly_those_cells() {
    on_main(|| {
        let mut failures = Vec::new();
        for rtl in [false, true] {
            let mut s = mount(rtl, Frozen::new(1, 1));
            s.scroll
                .scroll_to(openapp_geo::space::Point::new(2.0 * COL_W, 2.0 * ROW_H));
            frames(&mut s.h, 3);
            // (from, to): a column step in the body, a row step in the body,
            // and a step across the frozen column seam.
            for (from, to) in [((3, 3), (3, 4)), ((3, 3), (4, 3)), ((3, 0), (3, 3))] {
                let (a, b) = (cell_rect(&s.h, from.0, from.1), cell_rect(&s.h, to.0, to.1));
                move_to(&mut s.h, center(a));
                move_to(&mut s.h, center(b));
                let damage =
                    s.h.app()
                        .runtime(WindowId::MAIN)
                        .expect("MAIN runtime")
                        .last_damage_rects_for_test();
                let dir = if rtl { "Rtl" } else { "Ltr" };
                if damage.is_empty() {
                    failures.push(format!(
                        "{dir} {from:?} → {to:?}: the move damaged nothing (no cell pointer state)"
                    ));
                } else if let Some(d) = damage.iter().find(|d| !within(**d, &[a, b])) {
                    failures.push(format!("{dir} {from:?} → {to:?}: damaged {d:?}, outside the two cells {a:?} / {b:?}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b3a] {} failure(s):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    });
}

/// Ruling F4: no hover / press ink on a sheet cell — the hovered and the
/// pressed frame equal the quiet one pixel for pixel — and selection inks it.
#[test]
fn hover_and_press_leave_a_cell_unchanged_and_selection_inks_it() {
    on_main(|| {
        for rtl in [false, true] {
            let dir = if rtl { "Rtl" } else { "Ltr" };
            let mut s = mount(rtl, Frozen::default());
            let r = cell_rect(&s.h, 2, 2);
            move_to(&mut s.h, Point::new(WIN.width - 2.0, WIN.height - 2.0));
            frames(&mut s.h, 2);
            let quiet = pixels(&mut s.h, r);
            move_to(&mut s.h, center(r));
            // Non-vacuous: the hover is a real cell state change (the cell
            // was damaged and repainted) whose ink is none.
            let damage =
                s.h.app()
                    .runtime(WindowId::MAIN)
                    .expect("MAIN runtime")
                    .last_damage_rects_for_test();
            assert!(damage.iter().any(|d| within(*d, &[r])),
                "[w6-05b3a] {dir}: hovering cell (2, 2) damaged no part of it ({damage:?}): the equality below would be vacuous");
            frames(&mut s.h, 2);
            assert!(
                pixels(&mut s.h, r) == quiet,
                "[w6-05b3a] {dir}: hovering cell (2, 2) changed its pixels"
            );
            let mut sel = Selection2D::default();
            sel.click(CellAddr { row: 2, col: 2 });
            s.selection.set(sel);
            frames(&mut s.h, 2);
            let selected = pixels(&mut s.h, r);
            assert!(
                selected != quiet,
                "[w6-05b3a] {dir}: the selected cell (2, 2) carries no selection ink"
            );
            let _ = s.h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: center(r),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            frames(&mut s.h, 2);
            assert!(
                pixels(&mut s.h, r) == selected,
                "[w6-05b3a] {dir}: pressing the selected cell (2, 2) changed its pixels"
            );
            let _ = s.h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: center(r),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            frames(&mut s.h, 1);
        }
    });
}

/// Ruling F5: an AX cell's identity is its `(row, col)` — a one-column
/// scroll keeps cell (2, 3)'s node.
#[test]
fn an_ax_cell_keeps_its_node_through_a_column_scroll() {
    on_main(|| {
        let mut s = mount(false, Frozen::default());
        let (before, _) = ax_cell(&s.h, 2, 3).expect("cell (2, 3) is published");
        s.scroll
            .scroll_to(openapp_geo::space::Point::new(COL_W, 0.0));
        frames(&mut s.h, 3);
        let (after, _) = ax_cell(&s.h, 2, 3).expect("cell (2, 3) is still published");
        assert_eq!(
            after, before,
            "[w6-05b3a] a one-column scroll re-keyed AX cell (2, 3)"
        );
    });
}

/// Ruling F1: a sheet cell is no node — a one-row and a one-column scroll
/// mount nothing; the arena does not grow with the window.
#[test]
fn a_one_row_or_one_column_scroll_mounts_no_node() {
    on_main(|| {
        let mut s = mount(false, Frozen::new(1, 1));
        let count = |h: &HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.descendants(rt.root().expect("root")).len()
        };
        let resting = count(&s.h);
        for (x, y) in [(0.0, ROW_H), (COL_W, ROW_H), (COL_W, 40.0 * ROW_H)] {
            s.scroll.scroll_to(openapp_geo::space::Point::new(x, y));
            frames(&mut s.h, 3);
            assert_eq!(
                count(&s.h),
                resting,
                "[w6-05b3a] scrolling to ({x}, {y}) changed the node count"
            );
        }
    });
}

/// Ruling F6: the in-cell editor lies on its cell — the one geometry's
/// forward map — scrolled past a frozen seam, Ltr and Rtl.
#[test]
fn the_editor_lies_on_its_cell() {
    on_main(|| {
        for rtl in [false, true] {
            let dir = if rtl { "Rtl" } else { "Ltr" };
            let mut s = mount(rtl, Frozen::new(1, 1));
            s.scroll
                .scroll_to(openapp_geo::space::Point::new(2.0 * COL_W, 2.0 * ROW_H));
            frames(&mut s.h, 3);
            let r = cell_rect(&s.h, 3, 3);
            s.h.click_at(center(r));
            s.h.press_key(openapp_platform::Key::F2);
            frames(&mut s.h, 3);
            let rt = s.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let sheet = rt
                .descendants(rt.root().expect("root"))
                .into_iter()
                .find(|id| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name().ends_with("SheetView"))
                })
                .expect("the sheet is mounted");
            let editor = rt
                .grid_editor_id_for_host(sheet)
                .unwrap_or_else(|| panic!("{dir}: F2 mounted no editor"));
            let e =
                s.h.widget_bounds(editor)
                    .expect("the editor's committed rect");
            let off = [
                e.origin.x - r.origin.x,
                e.origin.y - r.origin.y,
                e.origin.x + e.size.width - r.origin.x - r.size.width,
                e.origin.y + e.size.height - r.origin.y - r.size.height,
            ];
            assert!(
                off.iter().all(|d| d.abs() <= 1.5),
                "[w6-05b3a] {dir}: the editor {e:?} does not lie on cell (3, 3) {r:?}"
            );
        }
    });
}
