//! **Adversarial-conformance card D — `ColumnView<M>` × C2 (model mutation vs
//! the live `selection_path`).**
//!
//! Census cell: *"ColumnView x C2 — selected node in `selection_path` removed /
//! reordered in the `TreeModel` mid-interaction → stale `M::NodeId` in the
//! published path."*
//!
//! `ColumnView` is a self-managing paint LEAF: `Renderable::paint` reads
//! `selection_path.get()` and walks the model itself; it holds NO
//! `TreeModel::subscribe` handle (`column_view.rs` module docs §"Self-managing
//! paint"). So an app that mutates the model out from under a live
//! `selection_path` leaves the widget carrying STALE `NodeId`s in that Signal.
//! The documented contract that must survive that adversity:
//!
//! - The miller invariant is carried by NODE IDENTITY, not by row index:
//!   `selection_path[i]` is *the node selected in column i* (`column_view.rs`
//!   module docs). Its highlight is resolved by an identity scan
//!   (`selected_row_of`: `child(parent, row) == Some(target)`), so a REORDER of
//!   a parent's children must move the highlight WITH the node.
//! - `TreeModel::child`/`child_count`/`item` are total for an unknown node
//!   (`MapTreeModel` returns `0`/`None`, `map_tree_model.rs:396-417`), so a
//!   column whose source node was deleted paints empty rather than panicking.
//!
//! # Observables — band-aid-immune only
//!
//! The REAL paint op-stream (`MockPainter`): `DrawParagraph` origins (row
//! occupancy) and solid `selection_fill()` `FillRect` bands (which row of
//! which column is highlighted), plus the public `selection_path` Signal
//! `peek()`. No-crash alone is never the oracle.
//!
//! The model is a genuine shipped `MapTreeModel<u64, String>` behind a shared
//! `Rc<RefCell<_>>` (`SharedMap`), so the test mutates it live via the real
//! `insert_child`/`remove_subtree` mutators WHILE the `ColumnView` holds it.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{MapTreeModel, TreeModel};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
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

// ─────────────────────────────────────────────────────────────────────────
// SharedMap — a shipped `MapTreeModel<u64, String>` behind `Rc<RefCell<_>>`
// so the test can drive the REAL mutators (`insert_child`/`remove_subtree`)
// after the `ColumnView` has taken the model by value. All `TreeModel` reads
// return owned/`Copy`, so the transient `borrow()` never escapes.
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct SharedMap(Rc<RefCell<MapTreeModel<u64, String>>>);

impl openapp_model::TreeNavigation for SharedMap {
    type NodeId = u64;
    fn root_untracked(&self) -> u64 {
        self.0.borrow().root_untracked()
    }
    fn child_count_untracked(&self, node: u64) -> usize {
        self.0.borrow().child_count_untracked(node)
    }
    fn child_untracked(&self, node: u64, index: usize) -> Option<u64> {
        self.0.borrow().child_untracked(node, index)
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

impl openapp_model::ModelPublisher for SharedMap {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.0.borrow().notifier()
    }
}

impl TreeModel for SharedMap {
    type Item = String;

    fn parent_untracked(&self, node: u64) -> Option<u64> {
        self.0.borrow().parent_untracked(node)
    }
    fn item_untracked(&self, node: u64) -> Option<String> {
        self.0.borrow().item_untracked(node)
    }
}

const ROOT: u64 = 0;
const APPLES: u64 = 10;
const BANANAS: u64 = 11;
const CHERRIES: u64 = 12;
const GRANNY: u64 = 100;
const FUJI: u64 = 101;
const GALA: u64 = 102;

/// root → {Apples, Bananas, Cherries}; Apples → {Granny, Fuji, Gala}.
fn miller() -> (SharedMap, Rc<RefCell<MapTreeModel<u64, String>>>) {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, BANANAS, "Bananas".into()).unwrap();
    t.insert_child(ROOT, CHERRIES, "Cherries".into()).unwrap();
    t.insert_child(APPLES, GRANNY, "Granny Smith".into())
        .unwrap();
    t.insert_child(APPLES, FUJI, "Fuji".into()).unwrap();
    t.insert_child(APPLES, GALA, "Gala".into()).unwrap();
    let shared = Rc::new(RefCell::new(t));
    (SharedMap(Rc::clone(&shared)), shared)
}

const VIEW_W: f32 = COLUMN_WIDTH * 4.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

fn paragraphs_in_column(mock: &MockPainter, col: usize) -> usize {
    let lo = col as f32 * COLUMN_WIDTH;
    let hi = (col as f32 + 1.0) * COLUMN_WIDTH;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|o| o.x >= lo && o.x < hi)
        .count()
}

/// Does a solid `selection_fill()` fill cover the (col, row) band center?
fn selection_fill_covers(mock: &MockPainter, col: usize, row: usize) -> bool {
    let cx = col as f32 * COLUMN_WIDTH + COLUMN_WIDTH * 0.5;
    let cy = row as f32 * column_row_height() + column_row_height() * 0.5;
    mock.calls.iter().any(|c| match c {
        PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
            paint_solid_color(paint) == Some(selection_fill())
                && rect.origin.x <= cx
                && cx <= rect.origin.x + rect.size.width
                && rect.origin.y <= cy
                && cy <= rect.origin.y + rect.size.height
        }
        _ => false,
    })
}

fn overlay_fill_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| {
            matches!(c, PaintCall::FillRect { .. } | PaintCall::FillRrect { .. })
                && c.fill_paint().and_then(paint_solid_color) == Some(selection_fill())
        })
        .count()
}

/// Framedump: render the ColumnView through the REAL skia paint pipeline into a
/// PNG (evidence in addition to the programmatic op-stream asserts).
fn framedump(cv: &MountedColumns<SharedMap>, path: &str) {
    let (w, h) = (VIEW_W as i32, VIEW_H as i32);
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(bounds(), &Paint::Solid(Color::rgba(255, 255, 255, 255)));
    cv.paint_with(bounds(), &mut painter);
    let mut surface = drain_test_painter(painter).expect("surface");
    let data = surface
        .image_snapshot()
        .encode(
            None::<&mut skia_safe::gpu::DirectContext>,
            skia_safe::EncodedImageFormat::PNG,
            None,
        )
        .expect("png");
    // Best-effort diagnostic write, mirroring the canonical
    // `HeadlessHarness::dump_png` / `write_rgba_png` (headless.rs:682): create
    // the parent dir and IGNORE write errors. `DUMP_DIR` is a session-scoped
    // scratchpad path that is absent under a different session, and a framedump
    // is evidence for human review — never an assertion — so a missing dump dir
    // must not panic the programmatic asserts.
    if let Some(parent) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, data.as_bytes());
}

/// Diagnostic frame-dump directory (`OPENAPP_DUMP_DIR` or the OS temp dir; Windows-port Wave 0, dev-09).
fn dump_dir() -> std::path::PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/D")
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-cv-1 — a node in the middle of the path is removed: paint stays
// total, the removed node's highlight vanishes, siblings still paint.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn selection_path_child_removed_paint_stays_total() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, shared) = miller();
            let cv: ColumnView<SharedMap> = column_view(model, openapp_widgets::TreeCell::display);
            cv.select_row_for_test(0, 0); // Apples (col 0 row 0)
            cv.select_row_for_test(1, 1); // Fuji   (col 1 row 1) — Apples' 2nd child
            assert_eq!(cv.path_for_test(), vec![APPLES, FUJI], "pre: path");

            let cv = MountedColumns::new(cv);
            let before = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&before, 1, 1),
                "pre: Fuji highlighted at col1 row1"
            );
            assert_eq!(
                paragraphs_in_column(&before, 1),
                3,
                "pre: col1 shows Apples' 3 kids"
            );

            // ── Adversity: delete Fuji (the deeper path node) live.
            shared.borrow_mut().remove_subtree(FUJI).unwrap();

            // Card `w5-24` (R1): the path is DERIVED from the selected node, so a
            // removed node has none — no stale id survives in what the columns
            // show (it used to, when the path was stored).
            assert_eq!(
                cv.path_for_test(),
                Vec::<u64>::new(),
                "post: a removed selected node shows no path (no stale Fuji id)"
            );

            let after = paint_columns(&cv, bounds());
            // Card `w5-24`, R1 for a hierarchy (coordinator ruling): the nearest
            // live row of a vanished node is its nearest live ANCESTOR. Deleting
            // the selected Fuji selects Apples and keeps the columns open — the
            // browse state survives (Finder's column view), and no SIBLING
            // (Gala) is jumped onto.
            assert_eq!(
                cv.selection_signal().peek().first().copied(),
                Some(APPLES),
                "post: deleting the selected node selects its parent"
            );
            assert_eq!(
                cv.path_for_test(),
                vec![APPLES],
                "post: the columns stay open to the parent"
            );
            assert_eq!(
                paragraphs_in_column(&after, 1),
                2,
                "post: col1 paints Apples' 2 surviving children"
            );
            assert!(
                selection_fill_covers(&after, 0, 0),
                "post: Apples is highlighted in col0"
            );
            assert_eq!(
                overlay_fill_count(&after),
                1,
                "post: exactly one highlight — no sibling took Fuji's place"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-cv-2 — the PARENT anchoring a deep path is removed: every downstream
// column resolves to an empty (unknown) source node and paints nothing —
// total, no panic.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn selection_path_parent_removed_downstream_columns_stay_total() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, shared) = miller();
            let cv: ColumnView<SharedMap> = column_view(model, openapp_widgets::TreeCell::display);
            cv.select_row_for_test(0, 0); // Apples
            cv.select_row_for_test(1, 1); // Fuji
            assert_eq!(cv.path_for_test(), vec![APPLES, FUJI], "pre: path");

            // ── Adversity: delete Apples — this also removes its whole subtree
            // (Granny, Fuji, Gala) via remove_subtree's descendant sweep.
            shared.borrow_mut().remove_subtree(APPLES).unwrap();

            let cv = MountedColumns::new(cv);
            let after = paint_columns(&cv, bounds());
            // Col 0: root's SURVIVING children (Bananas, Cherries) — Apples gone.
            assert_eq!(
                paragraphs_in_column(&after, 0),
                2,
                "post: col0 shows root's 2 surviving children"
            );
            // Col 1 source = path[0] = Apples (stale) → child_count 0 → empty.
            // Col 2 source = path[1] = Fuji (stale)  → child_count 0 → empty.
            assert_eq!(
                paragraphs_in_column(&after, 1),
                0,
                "post: col1 (stale Apples) empty"
            );
            assert_eq!(
                paragraphs_in_column(&after, 2),
                0,
                "post: col2 (stale Fuji) empty"
            );
            // Card `w5-24` (R1): the removed node DROPPED OUT of the selection —
            // no jump onto a surviving root child (Cherries), the clamp this cell
            // used to pin — and no highlight resolves against a removed source.
            assert!(
                cv.selection_signal().peek().is_empty(),
                "the removed Fuji dropped out of the selection"
            );
            assert_eq!(
                cv.path_for_test(),
                Vec::<u64>::new(),
                "no path survives the removed ancestor"
            );
            assert_eq!(
                overlay_fill_count(&after),
                0,
                "post: no highlight anywhere (no jump, no phantom)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-cv-3 — REORDER: a parent's children are reordered under the widget.
// The identity-keyed highlight must FOLLOW the node to its new row (the miller
// invariant is carried by NodeId, not by row index). Positive robustness proof.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn selection_highlight_follows_node_identity_across_reorder() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, shared) = miller();
            let cv: ColumnView<SharedMap> = column_view(model, openapp_widgets::TreeCell::display);
            cv.select_row_for_test(0, 0); // Apples, at col 0 row 0
            assert_eq!(cv.path_for_test(), vec![APPLES], "pre: path == [Apples]");

            let cv = MountedColumns::new(cv);
            let before = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&before, 0, 0),
                "pre: Apples highlighted at row 0"
            );
            assert!(
                !selection_fill_covers(&before, 0, 2),
                "pre: row 2 not highlighted"
            );
            framedump(
                &cv,
                &format!(
                    "{}/cv_cell3_before_reorder_apples_row0.png",
                    dump_dir().display()
                ),
            );

            // ── Adversity: reorder root's children so Apples moves to the tail.
            // Re-inserting an already-parented key under the same parent detaches
            // it from its old slot (row 0) and re-attaches at the tail (row 2)
            // (map_tree_model.rs case 2 — the shipped re-parent path).
            shared
                .borrow_mut()
                .insert_child(ROOT, APPLES, "Apples".into())
                .unwrap();

            // The path Signal is UNCHANGED — it carries the node identity, not a
            // row index, so a reorder needs no path edit.
            assert_eq!(
                cv.path_for_test(),
                vec![APPLES],
                "post: selection_path is identity-carried — unchanged across a reorder"
            );

            let after = paint_columns(&cv, bounds());
            assert!(
                selection_fill_covers(&after, 0, 2),
                "post: the highlight FOLLOWS Apples to its new row 2 (identity-keyed)"
            );
            assert!(
                !selection_fill_covers(&after, 0, 0),
                "post: row 0 (now Bananas) is NOT highlighted — the highlight is not \
                 pinned to a row index"
            );
            assert_eq!(
                overlay_fill_count(&after),
                1,
                "post: exactly one highlight band"
            );
            framedump(
                &cv,
                &format!(
                    "{}/cv_cell3_after_reorder_apples_row2.png",
                    dump_dir().display()
                ),
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-cv-4 — `select_in_column` with a stale path parent is a total no-op;
// selecting against a SURVIVING source recovers cleanly.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn select_in_column_with_stale_parent_is_total_noop_and_recovers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, shared) = miller();
            let cv: ColumnView<SharedMap> = column_view(model, openapp_widgets::TreeCell::display);
            cv.select_row_for_test(0, 0); // Apples
            cv.select_row_for_test(1, 1); // Fuji
            assert_eq!(cv.path_for_test(), vec![APPLES, FUJI], "pre: path");

            // ── Adversity: remove Apples (+ its subtree).
            shared.borrow_mut().remove_subtree(APPLES).unwrap();

            // Card `w5-24` (R1): the path is derived, so the removed Apples/Fuji
            // chain shows no path at all — no stale source column is left to
            // select against.
            assert_eq!(
                cv.path_for_test(),
                Vec::<u64>::new(),
                "post: the removed chain shows no path"
            );
            // The next frame's preparation drops the vanished node (R1).
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());
            assert!(
                cv.selection_signal().peek().is_empty(),
                "post: the removed Fuji dropped out"
            );
            // Selecting in a column the (empty) path does not open is a no-op:
            // nothing is selected, nothing phantom is pushed.
            cv.select_row_for_test(1, 0);
            assert!(
                cv.selection_signal().peek().is_empty(),
                "post: select against a column that is not shown is a no-op (no phantom)"
            );
            cv.select_row_for_test(2, 0);
            assert!(
                cv.selection_signal().peek().is_empty(),
                "post: likewise one column deeper"
            );

            // Recovery: selecting a SURVIVING root child truncates + repopulates.
            cv.select_row_for_test(0, 0); // now Bananas (Apples gone)
            let path = cv.path_for_test();
            assert_eq!(path.len(), 1, "recovery: path reset to depth 1");
            assert_eq!(
                path[0], BANANAS,
                "recovery: the surviving row-0 child is Bananas"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL D-cv-5 — the real `Widget::handle` MouseDown hit-test after a shrink:
// a click on a row past the shrunk child_count is Ignored — total, no panic,
// no path corruption.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn mousedown_after_model_shrink_is_total() {
    use openapp_platform::{Modifiers, MouseButton};
    use openapp_widget::EventResult;

    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, shared) = miller();
            let cv: ColumnView<SharedMap> = column_view(model, openapp_widgets::TreeCell::display);
            // Bind committed bounds before exercising the pointer path.
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // ── Adversity: shrink root to a single child.
            shared.borrow_mut().remove_subtree(BANANAS).unwrap();
            shared.borrow_mut().remove_subtree(CHERRIES).unwrap();
            // Root now has only Apples (row 0).

            // Click column 0, row 3 (y past the single surviving row) → Ignored.
            let res = cv.dispatch(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::<openapp_geo::space::Window>::new(
                        COLUMN_WIDTH * 0.5,
                        column_row_height() * 3.5,
                    ),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                res,
                EventResult::Ignored,
                "a click past the shrunk column's last row must be Ignored, not a panic \
                 or a phantom selection"
            );
            assert!(
                cv.path_for_test().is_empty(),
                "the out-of-range click leaves the (empty) selection path untouched"
            );

            // A click on the surviving row 0 still selects — recovery.
            let res = cv.dispatch(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::<openapp_geo::space::Window>::new(
                        COLUMN_WIDTH * 0.5,
                        column_row_height() * 0.5,
                    ),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                res,
                EventResult::Handled,
                "recovery: clicking the surviving row selects"
            );
            assert_eq!(
                cv.path_for_test(),
                vec![APPLES],
                "recovery: the surviving row-0 node (Apples) is selected"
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

// U4-9: model-mutation observations include the mounted column children.
use common::column_fixture::{paint_columns, MountedColumns};
