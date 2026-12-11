//! ══════════════════════════════════════════════════════════════════════════
//! A11Y-1 (grid-a11y follow-on) — BEHAVIORAL proof of the `SheetView` Grid /
//! Row / Cell AX publication with WINDOW GEOMETRY.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! `SheetView` used to publish `accessibility() == None` (recorded residual —
//! compliance-matrix `Kind::Structural`). This closes it: the widget publishes
//! an `AxRole::Grid` container whose VISIBLE-window rows/cells realize as live
//! `AxRole::Row` → `AxRole::Cell` (+ `AxRole::ColumnHeader`) synthetic
//! descendants in the REAL translated AccessKit tree, each cell carrying
//! `position_in_set` / `size_of_set` (ABSOLUTE model indices), `row_index` /
//! `col_index`, a name from the per-column FORMATTED cell value (the painted
//! string), and REAL per-item `bounds` from the SAME `cell_rect` / window
//! geometry the paint path uses.
//!
//! Every assertion travels through the PUBLISHED accesskit tree
//! (`Runtime::publish_full_ax_tree`), never the widget's internal state — the
//! band-aid-immune "real emitted AX node, not a return value" idiom the a11y
//! campaigns established (mirrors `gr5_doctable_structure_find_a11y.rs`). The
//! macOS AX cursor SKIPS a frameless (`NSRect::ZERO`) item, so the per-cell
//! `bounds` are the point: an enumerable-but-unreachable cell is a defect.
//!
//! ── AP#18 revert-replay (recorded) ──────────────────────────────────────────
//! - Revert `SheetView::accessibility()` to the default `None` (or
//!   `accessibility_grids()` to `[]`) → the published tree carries no Grid /
//!   Row / Cell / ColumnHeader nodes → EVERY test re-REDs.
//! - Revert the `attach_grids` cell-geometry composition (drop the
//!   `compose_local_rect(parent_bounds, item.rect, scale)` bounds attach in
//!   `openapp-widget` `accessibility_publish.rs`) → the cells publish frameless
//!   again → `cells_carry_onscreen_rects` re-REDs (the structural / index /
//!   header tests stay GREEN — the two mechanisms are independent).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_grid::engine::Frozen;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;
use openapp_widgets::{sheet_view, ScrollController, SheetView};

use common::on_main;

// ── Geometry constants — MUST mirror sheet_view.rs (the a11y rect is composed
//    from the SAME window geometry the paint path uses). ────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;
/// Default axis track counts (sheet_view.rs `DEFAULT_ROW_COUNT` /
/// `DEFAULT_COL_COUNT`) — the honest full model cardinality the AX stamps
/// announce even for a ten-cell window.
const TOTAL_ROWS: usize = 1_000_000;
const TOTAL_COLS: usize = 1_000_000;

const WIN: Size = Size {
    width: 700.0,
    height: 400.0,
};

/// Publish the FULL activation tree and return its nodes.
fn published(h: &HeadlessHarness<WidgetApp>) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    runtime.publish_full_ax_tree().into_accesskit().nodes
}

fn nodes_with_role(
    nodes: &[(accesskit::NodeId, accesskit::Node)],
    role: accesskit::Role,
) -> Vec<&accesskit::Node> {
    nodes
        .iter()
        .filter(|(_, n)| n.role() == role)
        .map(|(_, n)| n)
        .collect()
}

/// Mount `view` as the window root, tick + advance a real frame so the widget
/// PAINTS (caching its window-local bounds — the a11y rect anchor) and the AX
/// tree is committed, and return the harness.
fn mount(view: SheetView) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(view));
    let mut h = {
        let __w606_mount_app = app;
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
    let _ = h.advance(Duration::from_millis(16));
    h
}

/// The grid-container node (`AxRole::Grid`) the SheetView publishes.
#[test]
fn sheet_view_publishes_a_grid_container_node() {
    on_main(|| {
        let model = SparseGridModel::new();
        let h = mount(sheet_view(model));
        let nodes = published(&h);
        let grids = nodes_with_role(&nodes, accesskit::Role::Grid);
        assert!(
            !grids.is_empty(),
            "SheetView must publish an AxRole::Grid container node into the live \
             AccessKit tree; got roles {:?}",
            nodes.iter().map(|(_, n)| n.role()).collect::<Vec<_>>()
        );
        // The grid announces the honest FULL row cardinality (a virtualized
        // window materializes only a handful of Row nodes).
        assert!(
            grids.iter().any(|g| g.size_of_set() == Some(TOTAL_ROWS)),
            "the Grid container must announce the honest full row count \
             ({TOTAL_ROWS}); got {:?}",
            grids.iter().map(|g| g.size_of_set()).collect::<Vec<_>>()
        );
    });
}

/// The visible window realizes as live Row + Cell nodes carrying their
/// (row,col) address + column cardinality, read off the REAL translated nodes.
#[test]
fn sheet_view_publishes_live_row_and_cell_nodes() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("hi".into())),
        );
        model.set_cell(CellAddr::new(2, 1), CellContent::Value(CellValue::Int(42)));
        let h = mount(sheet_view(model));
        let nodes = published(&h);

        let rows = nodes_with_role(&nodes, accesskit::Role::Row);
        assert!(
            rows.len() >= 3,
            "the visible window must publish several Row nodes (got {})",
            rows.len()
        );
        let cells = nodes_with_role(&nodes, accesskit::Role::Cell);
        assert!(
            cells.len() >= 6,
            "the visible window must publish several Cell nodes (got {})",
            cells.len()
        );
        // Every published Cell carries its (row,col) address + the column
        // cardinality — read back off the REAL accesskit node.
        for cell in &cells {
            assert!(
                cell.row_index().is_some() && cell.column_index().is_some(),
                "every published Cell carries row_index/col_index"
            );
            assert_eq!(
                cell.size_of_set(),
                Some(TOTAL_COLS),
                "each Cell announces the honest full column cardinality"
            );
        }
        // The seeded (2,1) cell is a real published node with its exact indices
        // AND its formatted name ("42").
        let seeded = cells
            .iter()
            .find(|c| c.row_index() == Some(2) && c.column_index() == Some(1))
            .expect("the (2,1) cell is a live published node with its geometry");
        assert_eq!(
            seeded.label(),
            Some("42"),
            "the (2,1) cell's name is its formatted value"
        );
        // Raw AccessKit position_in_set is the ABSOLUTE zero-based column index.
        assert_eq!(
            seeded.position_in_set(),
            Some(1),
            "the (2,1) cell's raw AccessKit position_in_set is col (absolute)"
        );
    });
}

/// The macOS AX cursor skips a frameless item — every published Cell must carry
/// a NON-empty on-screen `bounds`, composed from the SAME window geometry the
/// paint uses, and lying inside the mounted widget's window box.
#[test]
fn sheet_view_cells_carry_onscreen_rects() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(CellAddr::new(1, 1), CellContent::Value(CellValue::Int(7)));
        let h = mount(sheet_view(model));
        let nodes = published(&h);
        let cells = nodes_with_role(&nodes, accesskit::Role::Cell);
        assert!(!cells.is_empty(), "cells published");

        for cell in &cells {
            let b = cell.bounds().unwrap_or_else(|| {
                panic!(
                    "a published Cell ({:?} r{:?} c{:?}) carries NO bounds — \
                     accesskit_macos reports NSRect::ZERO, so the AX cursor \
                     skips it, Voice Control cannot click it, the magnifier \
                     cannot track it. Fill AxItem::rect from the window \
                     cell_rect the paint uses.",
                    cell.label(),
                    cell.row_index(),
                    cell.column_index()
                )
            });
            assert!(
                b.x1 > b.x0 && b.y1 > b.y0,
                "published Cell bounds must be a non-empty rect, got {b:?}"
            );
            // The cell OVERLAPS the mounted window box (it is on/near screen — a
            // fringe cell may legitimately overhang the right/bottom edge, since
            // the visible window includes the partially-clipped edge cells the
            // paint emits). A fully off-screen frame — or a producer that handed
            // window-space instead of widget-local rects (double-counting the
            // container origin far off) — fails here; the exact-placement
            // anti-double-count check is the concrete cell-(0,0) assertion below.
            const EPS: f64 = 1e-3;
            assert!(
                b.x1 > -EPS
                    && b.y1 > -EPS
                    && b.x0 < WIN.width as f64 + EPS
                    && b.y0 < WIN.height as f64 + EPS,
                "published Cell frame {b:?} does not overlap the mounted window \
                 {}×{}",
                WIN.width,
                WIN.height
            );
        }

        // Concretely: a cell in the body sits BELOW the column-header strip and
        // RIGHT of the row-header strip (the header insets are honored, so the
        // cell geometry is not the bare content origin).
        let any = cells
            .iter()
            .find(|c| c.row_index() == Some(0) && c.column_index() == Some(0))
            .expect("cell (0,0) published");
        let b = any.bounds().expect("bounds");
        assert!(
            b.x0 >= ROW_HEADER_W as f64 - 1.0 && b.y0 >= COL_HEADER_H as f64 - 1.0,
            "cell (0,0) must sit past the header strips (x≥{ROW_HEADER_W}, \
             y≥{COL_HEADER_H}); got {b:?}"
        );
        // …and its extent is one cell.
        assert!(
            (b.x1 - b.x0 - CELL_W as f64).abs() < 1.0
                && (b.y1 - b.y0 - cell_h() as f64).abs() < 1.0,
            "cell (0,0) extent must be one cell {CELL_W}×{}; got {b:?}",
            cell_h()
        );
    });
}

/// A VIRTUALIZED window at row ~200 carries ABSOLUTE raw AccessKit index 200,
/// never window-relative index 0. Native ordinal speech is not tested here.
#[test]
fn sheet_view_virtualized_window_announces_absolute_indices() {
    on_main(|| {
        let controller = ScrollController::new();
        let model = SparseGridModel::new();
        let view = sheet_view(model).scroll(controller.clone());
        let mut h = mount(view);

        // Scroll to row 200 (200 * 20px).
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 200.0 * cell_h()),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.advance(Duration::from_millis(16));

        let nodes = published(&h);
        let rows = nodes_with_role(&nodes, accesskit::Role::Row);
        assert!(!rows.is_empty(), "rows published under scroll");
        // A Row carries raw AccessKit position_in_set = 200, not window-relative 0.
        assert!(
            rows.iter().any(|r| r.position_in_set() == Some(200)),
            "scrolled to row 200, a Row must carry raw AccessKit position 200; got \
             {:?}",
            rows.iter().map(|r| r.position_in_set()).collect::<Vec<_>>()
        );
        assert!(
            !rows.iter().any(|r| r.position_in_set() == Some(0)),
            "row 0 is scrolled out — no Row may carry raw AccessKit position 0"
        );
        // Every data Row announces the honest full row cardinality.
        assert!(
            rows.iter()
                .all(|r| r.size_of_set().is_none() || r.size_of_set() == Some(TOTAL_ROWS)),
            "a data Row's size_of_set is the honest full row count ({TOTAL_ROWS})"
        );
        // The cells at that window carry the absolute row_index.
        let cells = nodes_with_role(&nodes, accesskit::Role::Cell);
        assert!(
            cells.iter().any(|c| c.row_index() == Some(200)),
            "a Cell at the scrolled window carries the ABSOLUTE row_index 200; got \
             {:?}",
            cells.iter().map(|c| c.row_index()).collect::<Vec<_>>()
        );
        assert!(
            !cells.iter().any(|c| c.row_index() == Some(0)),
            "row 0 is scrolled out — no Cell may carry row_index 0"
        );
    });
}

/// Column headers publish as `AxRole::ColumnHeader` items with the spreadsheet
/// column-letter names.
#[test]
fn sheet_view_publishes_column_header_items() {
    on_main(|| {
        let model = SparseGridModel::new();
        let h = mount(sheet_view(model));
        let nodes = published(&h);
        let headers = nodes_with_role(&nodes, accesskit::Role::ColumnHeader);
        assert!(
            headers.len() >= 3,
            "the column-header band must publish ColumnHeader items (got {})",
            headers.len()
        );
        for letter in ["A", "B", "C"] {
            assert!(
                headers.iter().any(|hd| hd.label() == Some(letter)),
                "column header `{letter}` must be a published ColumnHeader item; \
                 got {:?}",
                headers.iter().map(|hd| hd.label()).collect::<Vec<_>>()
            );
        }
        // A ColumnHeader carries its column address.
        assert!(
            headers
                .iter()
                .any(|hd| hd.column_index() == Some(0) && hd.label() == Some("A")),
            "the `A` header carries col_index 0"
        );
    });
}

/// Frozen-pane windows publish COHERENTLY — every visible (row,col) address
/// appears EXACTLY once (no duplicate across quadrants, no missing frozen col).
#[test]
fn sheet_view_frozen_panes_publish_each_visible_cell_once() {
    on_main(|| {
        let controller = ScrollController::new();
        let model = SparseGridModel::new();
        let view = sheet_view(model)
            .frozen(Frozen::new(0, 1))
            .scroll(controller.clone());
        let session = view.edit_session();
        let mut h = mount(view);
        // Scroll horizontally so the frozen col-0 pins while body cols slide.
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(5.0 * CELL_W, 0.0),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.advance(Duration::from_millis(16));

        let nodes = published(&h);
        let cells = nodes_with_role(&nodes, accesskit::Role::Cell);
        assert!(!cells.is_empty(), "cells published under frozen scroll");

        // No duplicate (row,col) address across the four quadrants.
        let mut addrs: Vec<(usize, usize)> = cells
            .iter()
            .map(|c| {
                (
                    c.row_index().expect("cell row_index"),
                    c.column_index().expect("cell col_index"),
                )
            })
            .collect();
        let total = addrs.len();
        addrs.sort_unstable();
        addrs.dedup();
        assert_eq!(
            addrs.len(),
            total,
            "a frozen-pane window published DUPLICATE cell addresses \
             (quadrant overlap): {total} cells but {} distinct addresses",
            addrs.len()
        );

        // The frozen column (col 0) is present AND pinned; a scrolled body
        // column (col ≥ 5) is present too — a row spans both quadrants with no
        // missing frozen cell.
        assert!(
            cells.iter().any(|c| c.column_index() == Some(0)),
            "the frozen column 0 must still publish under a horizontal scroll"
        );
        assert!(
            cells
                .iter()
                .any(|c| c.column_index().is_some_and(|c| c >= 5)),
            "a scrolled body column must publish alongside the frozen column"
        );
        // Column 0 is NOT scrolled off (it is pinned): its cell x sits at the
        // pinned prefix (widget-local x == ROW_HEADER_W), not translated left.
        let frozen_cell = cells
            .iter()
            .find(|c| c.column_index() == Some(0))
            .expect("frozen col-0 cell");
        let b = frozen_cell.bounds().expect("frozen cell bounds");
        let host = match session.keyboard_focus() {
            openapp_widget::SubmitFocus::To(id) => id,
            _ => panic!("sheet is mounted"),
        };
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let widget = arena.get(host).unwrap();
        let sheet = (widget as &dyn std::any::Any)
            .downcast_ref::<SheetView>()
            .unwrap();
        let header_right = sheet.header_bands_for_test().0 as f64;
        assert!(
            (b.x0 - header_right).abs() < 1.0,
            "the pinned frozen column-0 cell must sit at the row-header edge \
             (x≈{header_right}); got {b:?} (a translated x would prove it was NOT \
             pinned)"
        );
    });
}

/// The cell NAME is the per-column FORMATTED value (the painted string), NOT the
/// raw `CellValue` display.
#[test]
fn sheet_view_cell_name_is_the_formatted_value() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(41)));
        let view = sheet_view(model).column_formatter(|v| format!("<{v}>"));
        let h = mount(view);
        let nodes = published(&h);
        let cells = nodes_with_role(&nodes, accesskit::Role::Cell);
        let c00 = cells
            .iter()
            .find(|c| c.row_index() == Some(0) && c.column_index() == Some(0))
            .expect("cell (0,0) published");
        assert_eq!(
            c00.label(),
            Some("<41>"),
            "the cell name must be the FORMATTED painted string `<41>`, not the \
             raw `41`"
        );
    });
}

/// Card `w5-74` — the harness probe (`HeadlessHarness::ax_hits`, what a
/// witness reads as "the AT's view") enumerates the published grid CELLS: every
/// published `Cell` / `ColumnHeader` node is an `AxTarget::Item` hit owned by
/// the sheet, with the same row / column indices, at the published rect.
/// (Before, the probe skipped grid subtrees, so a focus witness read a sheet
/// as a Tab stop that publishes no focusable role.)
#[test]
fn ax_hits_enumerate_the_published_grid_cells() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(CellAddr::new(1, 1), CellContent::Value(CellValue::Int(7)));
        let h = mount(sheet_view(model));
        let nodes = published(&h);
        let scale = f64::from(
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .scale_factor(),
        );
        let sheet = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .find(openapp_platform::query::Query::type_name("SheetView"))[0];
        let hits = h.ax_hits();
        let mut published_cells = 0;
        for role in [accesskit::Role::Cell, accesskit::Role::ColumnHeader] {
            for node in nodes_with_role(&nodes, role) {
                published_cells += 1;
                let b = node.bounds().expect("a published cell has bounds");
                let hit = hits.iter().find(|hit| {
                    hit.node.state.row_index == node.row_index()
                        && hit.node.state.col_index == node.column_index()
                        && matches!(
                            (role, hit.node.role),
                            (accesskit::Role::Cell, openapp_a11y::AxRole::Cell)
                                | (
                                    accesskit::Role::ColumnHeader,
                                    openapp_a11y::AxRole::ColumnHeader
                                )
                        )
                });
                let hit = hit.unwrap_or_else(|| {
                    panic!(
                        "published {role:?} r{:?} c{:?} is not an `ax_hits` entry",
                        node.row_index(),
                        node.column_index()
                    )
                });
                assert!(
                    matches!(hit.target, openapp_platform::AxTarget::Item { owner, .. } if owner == sheet),
                    "a cell hit is an item owned by the sheet: {:?}",
                    hit.target
                );
                let r = hit.bounds.expect("a cell hit carries its rect");
                let close = |a: f64, v: f32| (a / scale - f64::from(v)).abs() < 0.5;
                assert!(
                    close(b.x0, r.origin.x)
                        && close(b.y0, r.origin.y)
                        && close(b.x1, r.origin.x + r.size.width)
                        && close(b.y1, r.origin.y + r.size.height),
                    "the hit's rect {r:?} is the published rect {b:?} (scale {scale})"
                );
            }
        }
        assert!(published_cells > 0, "premise: cells are published");
        let cell_hits = hits
            .iter()
            .filter(|h| {
                matches!(
                    h.node.role,
                    openapp_a11y::AxRole::Cell | openapp_a11y::AxRole::ColumnHeader
                )
            })
            .count();
        assert_eq!(
            cell_hits, published_cells,
            "one hit per published cell, no more"
        );
    });
}
