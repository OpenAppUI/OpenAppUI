//! **Heat 2 / U5-6 — a sheet row keeps its node through a scroll.**
//!
//! SheetView published its grid rows with `key: None`, so the engine minted a
//! row's AccessKit node from its PLACE among the published rows: a scroll by
//! one row handed every surviving row's node to its neighbour — a screen
//! reader's cursor on row 7 silently moved to row 8. The door: SheetView keys
//! each data row by `ax_key(&row)` (the header row by `ax_key(&usize::MAX)`),
//! and the engine mints `GridNodeKey::Row(grid, row_key)` from that key.
//!
//! The arm, through the published AccessKit tree: a 40-row sheet, published;
//! scroll down one row; published again. Every data row on screen both times
//! keeps its `NodeId`, and in both trees every Cell is the child of the Row
//! whose index it carries.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::collections::HashMap;
use std::time::Duration;

use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::SparseGridModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;
use openapp_widgets::{sheet_view, ScrollController};

use common::on_main;

const ROWS: usize = 40;
const ROW_H: f32 = 24.0;
const WIN: Size = Size {
    width: 700.0,
    height: 400.0,
};

type Nodes = Vec<(accesskit::NodeId, accesskit::Node)>;

/// The FULL published AccessKit tree.
fn published(h: &HeadlessHarness<WidgetApp>) -> Nodes {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
        .nodes
}

/// `row index → Row NodeId` for the published DATA rows (a header row carries
/// no `position_in_set`), plus every parent-of-cell mismatch.
fn rows_and_strays(nodes: &Nodes) -> (HashMap<usize, accesskit::NodeId>, Vec<String>) {
    let by_id: HashMap<accesskit::NodeId, &accesskit::Node> =
        nodes.iter().map(|(id, n)| (*id, n)).collect();
    let mut rows = HashMap::new();
    let mut strays = Vec::new();
    for (id, node) in nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Row)
    {
        // The raw AccessKit `position_in_set` is the 0-based model row (the
        // producer's `row + 1` stamp, translated); a header row carries none.
        let Some(row) = node.position_in_set() else {
            continue;
        };
        assert!(rows.insert(row, *id).is_none(), "row {row} published twice");
        for child in node.children() {
            let Some(cell) = by_id.get(child) else {
                continue;
            };
            if cell.role() == accesskit::Role::Cell && cell.row_index() != Some(row) {
                strays.push(format!(
                    "Row {row} ({id:?}) parents a Cell of row {:?} ({child:?})",
                    cell.row_index()
                ));
            }
        }
    }
    (rows, strays)
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=a 40-row SheetView scrolled down by one row republishes every surviving data Row under the same AccessKit NodeId, and in both published trees every Cell is the child of the Row whose index it carries
#[test]
fn a_scroll_by_one_row_keeps_every_surviving_rows_node() {
    on_main(|| {
        let controller = ScrollController::new();
        let view = sheet_view(SparseGridModel::new())
            .row_axis(AxisMetrics::new(ROWS, ROW_H))
            .scroll(controller.clone());
        let app = WidgetApp::new_once(move || WidgetApp::root(view));
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
            let _ = h.advance(Duration::from_millis(16));
        }
        let (before, mut strays) = rows_and_strays(&published(&h));
        assert!(
            before.contains_key(&0) && before.len() >= 5,
            "control: the top of the sheet publishes several rows, row 0 among them: {before:?}"
        );

        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, ROW_H));
        {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
            let _ = h.advance(Duration::from_millis(16));
        }
        let (after, more) = rows_and_strays(&published(&h));
        strays.extend(more);
        let window = |m: &HashMap<usize, accesskit::NodeId>| {
            m.keys()
                .copied()
                .collect::<std::collections::BTreeSet<usize>>()
        };
        assert!(
            window(&after).first() > window(&before).first(),
            "control: the scroll moves the published window down; before {:?}, after {:?}",
            window(&before),
            window(&after)
        );

        let mut moved: Vec<String> = before
            .iter()
            .filter_map(|(row, id)| {
                after
                    .get(row)
                    .filter(|now| *now != id)
                    .map(|now| format!("row {row}: {id:?} → {now:?}"))
            })
            .collect();
        moved.sort();
        let surviving = before.keys().filter(|r| after.contains_key(r)).count();
        assert!(
            surviving >= 4,
            "control: several rows survive the scroll ({surviving})"
        );
        assert!(
            moved.is_empty() && strays.is_empty(),
            "[U5-6 sheet] {} of {surviving} surviving rows changed their Row node; {} cell(s) under a foreign row:\n{}\n{}",
            moved.len(),
            strays.len(),
            moved.join("\n"),
            strays.join("\n")
        );
    });
}
