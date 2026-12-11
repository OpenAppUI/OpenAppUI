//! **phase6.4-airtight [COLUMN-VIEW] — bugs #7 (P1) + #27 (P3).**
//!
//! Two band-aid-immune `ColumnView` defects, pinned through the REAL paint
//! op-stream (`MockPainter`) + the public `selection_path` Signal, all under
//! `on_main` + `SignalScope::run`:
//!
//! # Bug #7 (P1) — early sparse hole abandons the whole column
//!
//! `paint_column` walks `for row in 0..child_count(parent)` and pulls each child
//! via `TreeModel::child(parent, row)`. The `openapp_model::TreeModel` contract
//! (`crates/openapp-model/src/tree.rs:193-195`) explicitly permits `child()` to
//! return `None` at an EARLY index for an async/sparse-backed model (the child
//! "is not yet materialized"). The pre-fix loop did
//! `let Some(child) = self.model.child(parent, row) else { break; };` — so a hole
//! at row 0 `break`s the ENTIRE column and drops every later MATERIALIZED row.
//! That is asymmetric with the None-item arm and the empty-label arm (both
//! `continue`), AND with `select_at_position`, which floor-divides the click
//! y-coordinate and hit-tests ANY row — so the holed rows were SELECTABLE but
//! never PAINTED (a paint↔hit-test contract violation). FIX: the unmaterialized
//! arm must `continue`, not `break` (only the bottom-of-view clip stays `break`,
//! since rows grow strictly downward).
//!
//! ## Band-aid-immune observable
//!
//! A contract-compliant `SparseTree` reports `child_count(root) == 3` but
//! `child(root, 0) == None` (an early hole) with rows 1 + 2 materialized. The
//! REAL paint must emit EXACTLY 2 `DrawParagraph` ops in column 0 — one per
//! MATERIALIZED row — NOT zero. A stub that `break`s on the hole emits zero.
//!
//! # Bug #27 (P3) — no selection highlight band
//!
//! `paint_column` drew ONLY labels; it never filled the selected row's band, so
//! the Miller navigation path was invisible (the defining Miller-column
//! affordance — `Tree::paint` fills the selected row with
//! `selection_fill()`, `crates/openapp-widgets/src/tree/widget.rs:737-742`).
//! FIX: before drawing each row's label, fill the SELECTED row's band of each
//! column with `selection_fill()`. The selected row of column `i` is
//! `selection_path[i]` for `i < path.len()`.
//!
//! ## Band-aid-immune observable
//!
//! Select node 10 ("Apples") in column 0, paint, and assert a `FillRect` op
//! whose `paint` is solid `selection_fill()` covers row 0's band of
//! column 0 (x-band `[0, COL_W)`, y-band `[0, ROW_H)`). A label-only paint emits
//! ZERO such fills.
//!
//! # AP#18 revert-replay
//!
//! - revert the `break`→`continue` in the unmaterialized arm → #7 re-blanks the
//!   column (0 paragraphs instead of 2).
//! - revert the selection fill → #27 re-invisible (0 `selection_fill()`
//!   fills).
//!
//! DO NOT delete, `#[ignore]`, or weaken this test.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{MapTreeModel, TreeModel};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_signals::SignalScope;
use openapp_widgets::column_view::COLUMN_WIDTH;
/// Card `w3-24` — a ColumnView row: the stock Small row (type × density).
fn column_row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
use openapp_widgets::{column_view, ColumnView};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW_W: f32 = COLUMN_WIDTH * 3.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// A contract-compliant SPARSE TreeModel: it reports the FULL child_count but
// returns `None` for an EARLY (unmaterialized) child index, exactly as the
// `TreeModel::child` doc permits for an async-backed model
// (`tree.rs:193-195`). `root` / `parent` / `subscribe` delegate to a genuine
// `MapTreeModel` so only `child` / `child_count` / `item` carry the hole.
// ─────────────────────────────────────────────────────────────────────────

/// Wraps a real `MapTreeModel<u64, String>`; under the ROOT it reports
/// `child_count == hole_at..` rows but yields `None` for the indices in
/// `holes`. Non-root nodes pass straight through to the inner model.
struct SparseTree {
    inner: MapTreeModel<u64, String>,
    root_id: u64,
    /// The full (reported) child count under root, INCLUDING the holes.
    root_child_count: usize,
    /// Dense child ids under root, indexed by row (materialized rows are `Some`;
    /// `None` rows are the legal early/interior "not yet materialized" holes).
    root_children: Vec<Option<u64>>,
}

impl SparseTree {
    /// Build a root with `root_child_count` rows where the indices in `holes`
    /// are unmaterialized (`child()` → `None`) and every other row is a real
    /// inner-model node carrying a label.
    fn new(root_id: u64, root_child_count: usize, holes: &[usize]) -> Self {
        let mut inner = MapTreeModel::<u64, String>::new(root_id, "root".into());
        let mut root_children = Vec::with_capacity(root_child_count);
        for row in 0..root_child_count {
            if holes.contains(&row) {
                root_children.push(None);
            } else {
                let key = 100 + row as u64;
                inner
                    .insert_child(root_id, key, format!("row{row}"))
                    .unwrap();
                root_children.push(Some(key));
            }
        }
        SparseTree {
            inner,
            root_id,
            root_child_count,
            root_children,
        }
    }
}

impl openapp_model::TreeNavigation for SparseTree {
    type NodeId = u64;
    fn root_untracked(&self) -> u64 {
        self.inner.root_untracked()
    }
    fn child_count_untracked(&self, node: u64) -> usize {
        if node == self.root_id {
            // Report the FULL count incl. holes (the async contract: a node can
            // report N children before all N are materialized).
            self.root_child_count
        } else {
            self.inner.child_count_untracked(node)
        }
    }
    fn child_untracked(&self, node: u64, index: usize) -> Option<u64> {
        if node == self.root_id {
            // A legal early hole: `None` for an unmaterialized row.
            self.root_children.get(index).copied().flatten()
        } else {
            self.inner.child_untracked(node, index)
        }
    }
    fn child_slots_untracked(
        &self,
        node: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::sparse(
            (0..self.child_count_untracked(node))
                .map(|index| self.child_untracked(node, index))
                .collect(),
        )
    }
}

impl openapp_model::ModelPublisher for SparseTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.inner.notifier()
    }
}

impl TreeModel for SparseTree {
    type Item = String;

    fn parent_untracked(&self, node: u64) -> Option<u64> {
        self.inner.parent_untracked(node)
    }

    fn item_untracked(&self, node: u64) -> Option<String> {
        self.inner.item_untracked(node)
    }
}

// ── #7: count DrawParagraph ops whose origin.x lands in column `i`'s x-band ──
fn paragraphs_in_column(mock: &MockPainter, i: usize) -> usize {
    let lo = i as f32 * COLUMN_WIDTH;
    let hi = (i as f32 + 1.0) * COLUMN_WIDTH;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|o| o.x >= lo && o.x < hi)
        .count()
}

/// (#7) A hole at row 0 must NOT abandon the column — the 2 later MATERIALIZED
/// rows must still paint.
#[test]
fn p64_column_view_early_sparse_hole_paints_later_materialized_rows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // child_count(root) == 3, but child(root, 0) == None (hole), rows 1
            // and 2 materialized.
            let model = SparseTree::new(0, 3, &[0]);
            // Sanity: the model really is the contract case.
            assert_eq!(model.child_count(0), 3, "fixture: full count incl. hole");
            assert_eq!(model.child(0, 0), None, "fixture: row 0 is the early hole");
            assert!(model.child(0, 1).is_some(), "fixture: row 1 materialized");
            assert!(model.child(0, 2).is_some(), "fixture: row 2 materialized");

            let cv: ColumnView<SparseTree> = column_view(model, openapp_widgets::TreeCell::display);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            let painted = paragraphs_in_column(&mock, 0);

            assert_eq!(
                painted, 2,
                "COLUMN-VIEW #7 (INTENDED RED until the unmaterialized arm uses `continue` \
                 not `break`): an early hole at row 0 must NOT abandon the whole column — the \
                 2 later MATERIALIZED rows (1, 2) must still paint 2 DrawParagraph ops in \
                 column 0. Got {painted}: a `break` on the hole drops every later row."
            );
        });
    });
}

/// (#7 EDGE) holes at the boundary + interior + last index, across several
/// shapes: paint count == number of MATERIALIZED rows, independent of WHERE the
/// holes fall.
#[test]
fn p64_column_view_hole_positions_paint_only_materialized() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // (count, holes, expected_painted)
            let cases: &[(usize, &[usize], usize)] = &[
                (1, &[0], 0),       // single row, holed → empty column (not a panic, not a stub-1)
                (3, &[0], 2),       // hole at the very first index (the headline #7 repro)
                (3, &[1], 2),       // interior hole
                (3, &[2], 2),       // hole at the last index
                (4, &[0, 2], 2),    // two holes (first + interior)
                (3, &[0, 1, 2], 0), // all holes → empty column
                (3, &[], 3),        // no holes → all three paint (the sibling dense case)
            ];
            for (count, holes, expected) in cases {
                let model = SparseTree::new(0, *count, holes);
                let cv: ColumnView<SparseTree> =
                    column_view(model, openapp_widgets::TreeCell::display);
                let cv = MountedColumns::new(cv);
                let mock = paint_columns(&cv, bounds());
                let painted = paragraphs_in_column(&mock, 0);
                assert_eq!(
                    painted, *expected,
                    "COLUMN-VIEW #7 EDGE: count={count}, holes={holes:?} must paint exactly \
                     {expected} materialized rows; got {painted}."
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// #27: selection highlight band
// ─────────────────────────────────────────────────────────────────────────

const ROOT: u64 = 0;
const APPLES: u64 = 10;

/// A small dense Miller fixture (mirrors the core witness): root → {Apples,
/// Bananas, Cherries}; Apples → 3 children.
fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, 11, "Bananas".into()).unwrap();
    t.insert_child(ROOT, 12, "Cherries".into()).unwrap();
    t.insert_child(APPLES, 100, "Granny Smith".into()).unwrap();
    t.insert_child(APPLES, 101, "Fuji".into()).unwrap();
    t.insert_child(APPLES, 102, "Gala".into()).unwrap();
    t
}

/// Does any `FillRect` whose paint is solid `selection_fill()` cover the
/// band of column `col`, row `row`? (overlap test against the exact band)
fn selection_fill_covers(mock: &MockPainter, col: usize, row: usize) -> bool {
    let band = Rect {
        origin: Point::new(col as f32 * COLUMN_WIDTH, row as f32 * column_row_height()),
        size: Size {
            width: COLUMN_WIDTH,
            height: column_row_height(),
        },
    };
    let band_cx = band.origin.x + band.size.width * 0.5;
    let band_cy = band.origin.y + band.size.height * 0.5;
    mock.calls.iter().any(|c| match c {
        PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
            let is_overlay = paint_solid_color(paint) == Some(selection_fill());
            // The fill must contain the band's center point (a real row band).
            let contains_center = rect.origin.x <= band_cx
                && band_cx <= rect.origin.x + rect.size.width
                && rect.origin.y <= band_cy
                && band_cy <= rect.origin.y + rect.size.height;
            is_overlay && contains_center
        }
        _ => false,
    })
}

/// Count `selection_fill()` fills regardless of band.
fn overlay_fill_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| {
            matches!(c, PaintCall::FillRect { .. } | PaintCall::FillRrect { .. })
                && c.fill_paint().and_then(paint_solid_color) == Some(selection_fill())
        })
        .count()
}

/// (#27) selecting a node in column 0 must paint a `selection_fill()`
/// fill over that row's band — not only a label.
#[test]
fn p64_column_view_selected_row_paints_selection_overlay() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // BEFORE selection: no overlay fill anywhere.
            let cv = MountedColumns::new(cv);
            let before = paint_columns(&cv, bounds());
            assert_eq!(
                overlay_fill_count(&before),
                0,
                "COLUMN-VIEW #27 precondition: with NOTHING selected, no SELECTION_OVERLAY \
                 fill must paint. Got {}.",
                overlay_fill_count(&before)
            );

            // Select node 10 ("Apples") at (column 0, row 0).
            cv.select_row_for_test(0, 0);
            assert_eq!(
                cv.path_for_test().len(),
                1,
                "fixture: selection_path grew to 1"
            );

            let after = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&after, 0, 0),
                "COLUMN-VIEW #27 (INTENDED RED until paint_column fills the selected row's \
                 band): after selecting row 0 of column 0, a FillRect with solid \
                 selection_fill() must cover column 0's row-0 band \
                 [0,{COLUMN_WIDTH})x[0,{}). The label-only paint emits none.",
                column_row_height()
            );
        });
    });
}

/// (#27 EDGE) the selected band tracks the selected ROW (not always row 0) AND
/// the selected COLUMN as the path deepens — exactly one overlay fill per
/// selected column, each over the correct band.
#[test]
fn p64_column_view_selection_overlay_tracks_row_and_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // Select Cherries (column 0, ROW 2) — band must be row 2, not row 0.
            cv.select_row_for_test(0, 2);
            let cv = MountedColumns::new(cv);
            let after = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&after, 0, 2),
                "COLUMN-VIEW #27 EDGE: selecting column 0 ROW 2 must fill the row-2 band."
            );
            assert!(
                !selection_fill_covers(&after, 0, 0),
                "COLUMN-VIEW #27 EDGE: row 0 must NOT be highlighted when row 2 is selected \
                 (the fill tracks the selected row, not a hard-coded row 0)."
            );

            // Now descend: select Apples (col 0 row 0) then its child Fuji
            // (col 1 row 1). Two columns have a selection → two overlay bands.
            cv.select_row_for_test(0, 0); // Apples, col 0 row 0
            cv.select_row_for_test(1, 1); // Fuji,   col 1 row 1
            assert_eq!(
                cv.path_for_test().len(),
                2,
                "fixture: path is now 2 deep (Apples, Fuji)"
            );
            let deep = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&deep, 0, 0),
                "COLUMN-VIEW #27 EDGE: column 0's selected row 0 (Apples) stays highlighted."
            );
            assert!(
                selection_fill_covers(&deep, 1, 1),
                "COLUMN-VIEW #27 EDGE: column 1's selected row 1 (Fuji) must be highlighted."
            );
            assert_eq!(
                overlay_fill_count(&deep),
                2,
                "COLUMN-VIEW #27 EDGE: a 2-deep path paints EXACTLY 2 overlay bands (one per \
                 selected column), got {}.",
                overlay_fill_count(&deep)
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// PROPTESTS — the card-named invariants.
// ─────────────────────────────────────────────────────────────────────────

use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// (#7) paint_column row count == #indices r in 0..child_count where
    /// child(parent, r) == Some & item non-empty, INDEPENDENT of where holes
    /// fall.
    #[test]
    fn prop_paint_count_equals_materialized_rows(
        count in 0usize..12,
        hole_mask in proptest::collection::vec(any::<bool>(), 0..12),
    ) {
        // Holes = indices < count whose mask bit is true.
        let holes: Vec<usize> = (0..count).filter(|r| hole_mask.get(*r).copied().unwrap_or(false)).collect();
        let expected = count - holes.len();
        let painted = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let model = SparseTree::new(0, count, &holes);
                let cv: ColumnView<SparseTree> = column_view(model, openapp_widgets::TreeCell::display);
                let cv = MountedColumns::new(cv);
                let mock = paint_columns(&cv, bounds());
                paragraphs_in_column(&mock, 0)
            })
        });
        prop_assert_eq!(
            painted, expected,
            "paint count must equal materialized-row count regardless of hole positions"
        );
    }

    /// (#7) paint↔hit agreement: a node `select_at_position` resolves at a
    /// MATERIALIZED row's band is exactly a row the paint draws at that band.
    /// (i.e. clicking a painted row selects, and the selection_path grows iff
    /// the clicked row is materialized).
    #[test]
    fn prop_paint_hit_agreement(
        count in 1usize..8,
        hole_mask in proptest::collection::vec(any::<bool>(), 0..8),
        click_row in 0usize..8,
    ) {
        let holes: Vec<usize> = (0..count).filter(|r| hole_mask.get(*r).copied().unwrap_or(false)).collect();
        let row_materialized = click_row < count && !holes.contains(&click_row);
        let (painted_at_click, selected_after_click) = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let model = SparseTree::new(0, count, &holes);
                let cv: ColumnView<SparseTree> = column_view(model, openapp_widgets::TreeCell::display);
                // Paint once to seed last_paint_bounds + capture the op stream.
                let cv = MountedColumns::new(cv);
                let mock = paint_columns(&cv, bounds());
                // Is there a paragraph drawn at this row's y-band in column 0?
                // The row band at the pitch the paint used: w3-24's row type ×
                // density, which already exceeds R15's 1.2 em line box. Was
                // (main): "the label's line box sets it, not the
                // COLUMN_ROW_HEIGHT floor"; (w3-24): `column_row_height()`.
                let pitch = cv.row_pitch_for_test();
                let row_lo = click_row as f32 * pitch;
                let row_hi = (click_row as f32 + 1.0) * pitch;
                let painted = mock.calls.iter().filter_map(|c| c.paragraph_origin())
                    .any(|o| o.x >= 0.0 && o.x < COLUMN_WIDTH && o.y >= row_lo && o.y < row_hi);
                // Click the center of that row in column 0.
                let before = cv.path_for_test().len();
                cv.select_row_for_test(0, click_row);
                let grew = cv.path_for_test().len() > before;
                (painted, grew)
            })
        });
        // Paint draws a row IFF the click selects it: the materialized set is
        // the SAME on both paths (no paint↔hit divergence).
        prop_assert_eq!(painted_at_click, row_materialized,
            "paint draws a row iff it is materialized");
        prop_assert_eq!(selected_after_click, row_materialized,
            "selecting a row succeeds iff it is materialized — same set the paint walks");
    }

    /// (#7) `select_at_position` totality: over ALL finite + NaN/Inf pointer
    /// coordinates, the public hit-test path (driven via select_in_column with
    /// floor-derived indices) never panics; the f32→usize floor is total.
    #[test]
    fn prop_select_at_position_totality(
        px in prop_oneof![
            (-1e9f32..1e9f32),
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(f32::NEG_INFINITY),
        ],
        py in prop_oneof![
            (-1e9f32..1e9f32),
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(f32::NEG_INFINITY),
        ],
    ) {
        // Drive the genuine `Widget::handle` MouseDown path (which calls
        // the private select_at_position) — it must never panic for any Point.
        use openapp_platform::{Modifiers, MouseButton};

        let survived = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let model = SparseTree::new(0, 5, &[1, 3]);
                let cv: ColumnView<SparseTree> = column_view(model, openapp_widgets::TreeCell::display);
                let cv = MountedColumns::new(cv);
                let _ = paint_columns(&cv, bounds());
                let _ = cv.dispatch(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(px, py),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }.build(),
                );
                true
            })
        });
        prop_assert!(survived, "select_at_position must be total over NaN/Inf/finite Points");
    }
}

use openapp_model::TreeNavigation as _;

/// Card `w3-03`: the stock SELECTED-row fill in this fixture — the quiet
/// inactive selection (`Theme::derived_selection_inactive`: `on_background` at
/// the owner's 0x18, translucent), since the fixture paints under
/// `Theme::light()` without focusing the view. (The retired
/// `SELECTION_OVERLAY_COLOR` grey was theme-blind.)
fn selection_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    t.derived_selection_inactive().resolve(&t)
}

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
