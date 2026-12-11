//! **item-geometry (a11y-airtight NS-tier) — a collection's synthetic ITEM
//! nodes must carry the frame of the row that was actually PAINTED.**
//!
//! The live-VoiceOver session found every synthetic item node publishing
//! `bounds = None`: list rows, radio options, listbox options — all of them.
//! A boundless `accesskit::Node` reports `NSRect::ZERO` on macOS
//! (`accesskit_macos`'s `accessibilityFrame` is
//! `node.bounding_box().map_or(ZERO, ..)`), and a zero-frame element is
//! - SKIPPED by the accessibility-cursor arrows (the user could not reach the
//!   radio options in Accessibility Inspector),
//! - unclickable by Voice Control,
//! - untrackable by the zoom / magnifier.
//! So the rows were *enumerable* ("row 4 of 20") yet *unreachable* — the exact
//! exposed-but-not-navigable class the container-level `bounds` fix
//! (`behav_a11y_published_nodes_carry_bounds`) closed one level up.
//!
//! THE CONTRACT (this witness): drive a REAL `ListView` through a real
//! `Runtime` paint + a real `publish_full_ax_tree`, and assert each published
//! item node's `bounds` equals the row band the painter actually filled —
//! `selection_fill()` washes are recorded straight off the
//! `MockPainter`, so the expectation is PAINT-DERIVED, never a hand-typed
//! constant. The AX rect is the painted rect scaled into physical px (the
//! space `accesskit::Node::bounds` is defined in), the same conversion the
//! container-bounds witness pins.
//!
//! A SCROLLED arm re-proves it after the offset moves: the rows move, the
//! washes move, and the published item frames must move with them (a stale
//! frame strands VoiceOver's cursor box a row away from the row it reads).
//!
//! # Why RED before the fix
//!
//! `openapp_a11y::AxItem` had NO geometry channel at all — the item machinery
//! (`Widget::accessibility_items` → `AxItemCollection` → `attach_items`) never
//! called `set_bounds`, so `bounding_box()` was `None` for every item and
//! assertion (1) panics on the first row.
//!
//! # AP#18 reverts that re-RED this
//!
//! Deleting the `compose_local_rect` → `set_bounds` leg in `attach_items`
//! (publish engine) or dropping `AxItem::rect` to `None` in
//! `VirtualList::accessibility_item_collection` re-REDs assertion (1).
//! Publishing the row rect in LOGICAL px (dropping the `× scale` fold) or
//! forgetting the container-origin translate re-REDs assertion (2). Making the
//! item rect scroll-INVARIANT while the list self-translates its rows re-REDs
//! the scrolled arm. DO NOT delete or `#[ignore]` this file.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, ColumnWidth, Notifier, Selection, SelectionMode, TableChange, TableModel, VecModel,
};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{list_view, table_view, text, ScrollController};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};
const ROW_H: f32 = 24.0;
const ROWS: usize = 40;
/// Two selected rows, far enough apart that a row-index/window-slot mix-up in
/// the geometry would show up as a wrong band, not a coincidence.
const SELECTED: [usize; 2] = [2, 5];

/// Every row band the painter ACTUALLY filled this frame, in paint order —
/// identified by the shared selection-overlay colour, so the expectation comes
/// out of paint rather than out of a repeated copy of the row math.
fn painted_row_bands(
    painter: &MockPainter,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    painter
        .rect_fill_calls()
        .filter(|(_, paint)| paint_solid_color(paint) == Some(selection_fill()))
        .map(|(rect, _)| rect)
        .collect()
}

/// The published item nodes as `(row index, bounds)`, ordered by row. The row
/// index is recovered from the node's OWN raw AccessKit `position_in_set` stamp (0-based), so
/// this never assumes an emission order.
fn published_items(update: &accesskit::TreeUpdate) -> Vec<(usize, Option<accesskit::Rect>)> {
    let mut out: Vec<(usize, Option<accesskit::Rect>)> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ListBoxOption)
        .map(|(_, n)| {
            (
                n.position_in_set()
                    .expect("every item node carries position_in_set"),
                n.bounds(),
            )
        })
        .collect();
    out.sort_by_key(|(row, _)| *row);
    out
}

/// `rect` (window-local LOGICAL px, as the painter received it) in the
/// physical-px space `accesskit::Node::bounds` is defined in.
fn to_physical(
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    scale: f64,
) -> accesskit::Rect {
    accesskit::Rect {
        x0: rect.origin.x as f64 * scale,
        y0: rect.origin.y as f64 * scale,
        x1: (rect.origin.x + rect.size.width) as f64 * scale,
        y1: (rect.origin.y + rect.size.height) as f64 * scale,
    }
}

fn assert_close(got: accesskit::Rect, want: accesskit::Rect, what: &str) {
    // Both sides are exact f32→f64 promotions of the SAME `row_rect_local`
    // expression, so this epsilon only absorbs the promotion, never a real
    // geometry difference.
    const EPS: f64 = 1e-4;
    let ok = (got.x0 - want.x0).abs() < EPS
        && (got.y0 - want.y0).abs() < EPS
        && (got.x1 - want.x1).abs() < EPS
        && (got.y1 - want.y1).abs() < EPS;
    assert!(ok, "{what}\n  published = {got:?}\n  painted   = {want:?}");
}

#[test]
fn list_item_nodes_carry_the_painted_row_bands_before_and_after_scroll() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9401).unwrap()));

            let mut selection = Selection::new(SelectionMode::Multiple);
            selection.click(format!("row {}", SELECTED[0]));
            selection.modifier_click(format!("row {}", SELECTED[1]));
            let sel = Signal::new(selection);
            let controller = ScrollController::new();

            let model = VecModel::from(
                (0..ROWS)
                    .map(|i| format!("row {i}"))
                    .collect::<Vec<String>>(),
            );
            let lv = list_view(model, |s: &String, _| text(s.clone()))
                .row_height(ROW_H)
                .selection(sel, |s: &String| s.clone())
                .scroll(controller.clone())
                .accessibility_label("Notes");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);

            let scale = rt.scale_factor() as f64;

            // ── Frame 1: unscrolled. ────────────────────────────────────────
            let mut painter = MockPainter::new();
            rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
            let bands = painted_row_bands(&painter);
            assert_eq!(
                bands.len(),
                SELECTED.len(),
                "fixture: the two selected rows must have painted their selection \
                 washes (got {} bands) — without them there is no paint truth to \
                 compare against",
                bands.len()
            );

            let update = rt.publish_full_ax_tree().into_accesskit();
            let items = published_items(&update);
            assert!(
                items.len() >= SELECTED.len(),
                "fixture: the visible window must publish item nodes (got {})",
                items.len()
            );

            // (1) EVERY published item is FRAMED — the frameless class the live
            //     session found. This is the assertion that is RED at base.
            for (row, bounds) in &items {
                assert!(
                    bounds.is_some(),
                    "item node for row {row} published NO bounds — a frameless node \
                     reports NSRect::ZERO on macOS, so the accessibility cursor \
                     skips it, Voice Control cannot click it and the magnifier \
                     cannot track it"
                );
            }

            // (2) Each selected row's item frame == the band PAINT filled for it.
            for (band, &row) in bands.iter().zip(SELECTED.iter()) {
                let got = items
                    .iter()
                    .find(|(r, _)| *r == row)
                    .and_then(|(_, b)| *b)
                    .unwrap_or_else(|| panic!("row {row} published a framed item node"));
                assert_close(
                    got,
                    to_physical(*band, scale),
                    &format!(
                        "row {row}'s published AX frame must be the row band the \
                         painter filled, scaled into physical px"
                    ),
                );
            }

            // ── Frame 2: scrolled by 1.5 rows. ──────────────────────────────
            let offset = ROW_H * 1.5;
            controller.scroll_to(openapp_geo::space::Point::new(0.0, offset));
            let mut painter2 = MockPainter::new();
            rt.tick(&[], VIEWPORT, &mut painter2 as &mut dyn Painter);
            let bands2 = painted_row_bands(&painter2);
            assert_eq!(
                bands2.len(),
                SELECTED.len(),
                "fixture: both selected rows are still inside the scrolled window"
            );
            assert!(
                (bands2[0].origin.y - (bands[0].origin.y - offset)).abs() < 1e-3,
                "fixture: the painted band actually MOVED with the scroll \
                 (before {:?}, after {:?})",
                bands[0].origin.y,
                bands2[0].origin.y
            );

            let update2 = rt.publish_full_ax_tree().into_accesskit();
            let items2 = published_items(&update2);
            for (band, &row) in bands2.iter().zip(SELECTED.iter()) {
                let got = items2
                    .iter()
                    .find(|(r, _)| *r == row)
                    .and_then(|(_, b)| *b)
                    .unwrap_or_else(|| panic!("row {row} still publishes a framed item"));
                assert_close(
                    got,
                    to_physical(*band, scale),
                    &format!(
                        "after a scroll, row {row}'s published AX frame must track the \
                         row band paint filled — a stale frame strands VoiceOver's \
                         cursor box away from the row it is reading"
                    ),
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// The same contract for `TableView`, whose body rows sit BELOW a sticky
// 28px header — the offset an item-geometry copy is most likely to drop.
// ════════════════════════════════════════════════════════════════════════

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

/// A minimal one-column table model; `cell(row) == row`.
#[derive(Clone)]
struct RowsModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl TableModel for RowsModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < self.rows).then_some(row)
    }
}

impl openapp_model::ModelPublisher for RowsModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn table_item_nodes_carry_the_painted_body_row_band_below_the_header() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9402).unwrap()));

            const SELECTED_ROW: usize = 3;
            let selected = Signal::new(openapp_model::Selection::single(SELECTED_ROW));
            let controller = ScrollController::new();
            let model = RowsModel {
                rows: ROWS,
                columns: Rc::new(vec![ColumnSpec::new(
                    Col::A,
                    "A",
                    ColumnWidth::Fixed(120.0),
                )]),
                notifier: Notifier::<TableChange>::new(),
            };
            let tv = table_view(model)
                .cell_template(|_row, _col, v: &usize| text(format!("cell {v}")))
                .row_height(ROW_H)
                .selection(selected, |table_row| table_row.index())
                .scroll(controller.clone())
                .accessibility_label("Rows");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let scale = rt.scale_factor() as f64;

            let mut painter = MockPainter::new();
            rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
            let bands = painted_row_bands(&painter);
            assert_eq!(
                bands.len(),
                1,
                "fixture: exactly the one selected body row paints a wash"
            );
            // The header band is real: the wash must sit strictly below it, so
            // this witness genuinely covers the HEADER_HEIGHT term.
            assert!(
                bands[0].origin.y >= 28.0,
                "fixture: the selected body row paints BELOW the sticky header \
                 (got y = {})",
                bands[0].origin.y
            );

            let update = rt.publish_full_ax_tree().into_accesskit();
            let items = published_items(&update);
            for (row, bounds) in &items {
                assert!(
                    bounds.is_some(),
                    "table row {row} published NO bounds — a frameless item node \
                     reports NSRect::ZERO on macOS and is unreachable by the \
                     accessibility cursor / Voice Control / the magnifier"
                );
            }
            let got = items
                .iter()
                .find(|(r, _)| *r == SELECTED_ROW)
                .and_then(|(_, b)| *b)
                .expect("the selected table row published a framed item node");
            assert_close(
                got,
                to_physical(bands[0], scale),
                "the selected table row's published AX frame must be the body-row \
                 band paint filled (header offset included), scaled into physical px",
            );
        });
    });
}

/// Card `w3-03`: the stock SELECTED-row fill in this fixture — the quiet
/// inactive selection (`Theme::derived_selection_inactive`: `on_background` at
/// the owner's 0x18, translucent), since the fixture paints under
/// `Theme::light()` without focusing the view. (The retired
/// `SELECTION_OVERLAY_COLOR` grey was theme-blind.)
fn selection_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    t.derived_selection_inactive().resolve(&t)
}
