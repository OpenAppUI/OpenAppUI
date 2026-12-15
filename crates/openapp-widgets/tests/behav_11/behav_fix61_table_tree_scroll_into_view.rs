//! **fix61 / TABLE-TREE-SCROLL (bug #2) — arrow-key selection scrolls the new
//! row into view, for both `TableView` and `Tree`.**
//!
//! `ListView` had the KeyDown → `scroll_to_index` →
//! `ScrollController::ensure_visible` WIRING (witnessed by
//! `behav_p5_3_list_view.rs::b_lv_2_*`), but at fix61 time its paint did NOT
//! commit `viewport_size`/`content_size` either — the b_lv_2 fixtures primed
//! the controller manually, so standalone it was just as scroll-dead (fixed
//! in hunt712 C4, `behav_hunt712_listview_scroll_metrics.rs`). Its two
//! siblings lacked even the wiring:
//!
//! - **`TableView`** owns a `ScrollController` but its `KeyDown` arm only set
//!   `selected` — it never scrolled — AND `paint` never committed
//!   `viewport_size` / `content_size` to the controller, so even a manual
//!   `ensure_visible` would have had a zero clamp window. Selection walked below
//!   the fold; Enter acted off-screen.
//! - **`Tree`** owned NO controller at all and relied on a wrapping `ScrollArea`
//!   for the offset, but its `select()` / `KeyDown` arms never asked that
//!   `ScrollArea` to scroll the new row in. Card w6-07b: the Tree still holds
//!   no controller — `select()` / keyboard-nav reveal the row through the
//!   runtime (`MountedNode::reveal`) in the nearest declared viewport around
//!   the MOUNTED tree; the legs observe that ScrollArea's own controller.
//!
//! ## What this pins (band-aid-immune), tested to the hilt
//!
//! TableView:
//! - **T-1 (paint commits sizes):** after ≥1 paint, the controller's
//!   `viewport_size` (body viewport = `bounds.h - HEADER_H`) and `content_size`
//!   (body content = `rows * row_h`) are committed — the precondition the
//!   scroll-follow clamp needs. (At HEAD both stay zero → the clamp window is
//!   empty → no scroll.)
//! - **T-2 (scroll-follow down through the real paint path):** 30 rows, ~12-row
//!   body viewport, click row 0, then 20× ArrowDown driven through the
//!   production `Widget::handle` (after paint frames, NO manual size
//!   priming) → `offset.y` advances so the selected row (19) is inside the
//!   visible body window `[first_row, last_row)`.
//! - **T-3 (ArrowUp back to the top resets the offset to 0).**
//! - **T-4 (boundary — last fully-visible row does NOT scroll; one past DOES).**
//!
//! Tree:
//! - **TR-1 (scroll-follow down):** a tall expanded tree mounted in a ~5-row
//!   ScrollArea, ArrowDown past the fold advances that viewport's `offset.y` so
//!   the selected row is inside the window.
//! - **TR-2 (ArrowUp back to the top resets the offset to 0).**
//! - **TR-3 (programmatic `select()` also reveals — the imperative path).**
//! - **TR-4 (boundary — last fully-visible row does NOT scroll; one past DOES).**
//!
//! ## AP#18 revert-replay
//!
//! Reverting the TableView KeyDown scroll-follow (or the paint size-commit)
//! leaves `offset.y == 0` → re-RED T-1/T-2/T-4. Reverting the Tree's reveal
//! (`MountedNode::reveal`) leaves the viewport's `offset.y` where it was →
//! re-RED TR-1/TR-3/TR-4. Do NOT weaken, ignore, invert, or delete any witness to pass.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_platform::{EventResult, Key};
use openapp_signals::SignalScope;
use openapp_widget::{Renderable, Widget};
use openapp_widgets::{table_view, ScrollController, TableView, Tree};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 22.0;
/// The TableView sticky header band: the Small label's R15 line box + 15, never
/// under 28 (`table_view.rs` `table_header_height`; public reader `TableView::header_height`).
fn header_h() -> f32 {
    28.0_f32.max(crate::common::line_box(openapp_style::Theme::light().type_scale.small) + 15.0)
}

// ─────────────────────────────────────────────────────────────────────────
// TableView fixture model
// ─────────────────────────────────────────────────────────────────────────
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

#[derive(Clone)]
struct TModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl TModel {
    fn new(rows: usize) -> Self {
        let columns = vec![ColumnSpec::new(Col::A, "A", ColumnWidth::Fixed(100.0))];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for TModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        if row < self.rows {
            Some(row)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for TModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn make_table(rows: usize, controller: &ScrollController) -> TableView<TModel> {
    table_view(TModel::new(rows))
        .row_height(ROW_H)
        .scroll(controller.clone())
        .cell_template(|_row, _col, _item: &usize| PlainCell)
}

// The visible body window [first_row, last_row) implied by a scroll offset +
// body viewport — the EXACT virtualization math `TableView::paint` runs.
fn table_window(oy: f32, body_viewport_h: f32) -> (usize, usize) {
    let first = (oy / ROW_H).floor() as usize;
    let count = (body_viewport_h / ROW_H).ceil() as usize + 1;
    (first, first + count)
}

// ─────────────────────────────────────────────────────────────────────────
// T-1 — paint commits viewport_size + content_size to the controller.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn t1_table_paint_commits_viewport_and_content_size() {
    const ROWS: usize = 30;
    let body_viewport_h = 12.0 * ROW_H;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: header_h() + body_viewport_h,
        },
    };

    let (vp, cs) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            // w5-14b: the table is MOUNTED — its declared viewport's extents
            // are the runtime's commit (the widget writes none).
            let controller = ScrollController::new();
            let c = controller.clone();
            let _h = openapp_widgets_testkit::mount_at(
                Size {
                    width: 400.0,
                    height: 800.0,
                },
                bounds.size,
                move || make_table(ROWS, &c),
            );
            (
                controller.viewport_size_signal().get(),
                controller.content_size_signal().get(),
            )
        })
    });

    // Body viewport height = bounds.height - HEADER_H. (The body scroll math is
    // body-relative; the header is sticky.)
    assert!(
        (vp.height - body_viewport_h).abs() <= 0.5,
        "T-1: the mounted table's declared viewport must commit the BODY viewport \
         height ({body_viewport_h}) to controller.viewport_size, got {}. When \
         nothing sets it (stays 0) ensure_visible has an empty clamp window.",
        vp.height
    );
    // Body content height = rows * row_h (body-relative; excludes the sticky header).
    let expected_content = ROWS as f32 * ROW_H;
    assert!(
        (cs.height - expected_content).abs() <= 0.5,
        "T-1: the mounted table's declared viewport must commit the BODY content \
         height ({expected_content}) to controller.content_size, got {}.",
        cs.height
    );
}

// ─────────────────────────────────────────────────────────────────────────
// T-2 — scroll-follow down through the REAL paint + handle path (no manual
//       size priming). 20× ArrowDown must keep the selected row on screen.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn t2_table_arrow_down_scrolls_selected_row_into_view() {
    const ROWS: usize = 30;
    let body_viewport_h = 12.0 * ROW_H;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: header_h() + body_viewport_h,
        },
    };

    let offset_y = on_main(move || {
        // w7-15b — the follow is the runtime's (`MountedNode::reveal_content`):
        // the table is mounted and focused, the keys dispatched.
        let (mut h, controller, selection) = mounted_table(ROWS, bounds);
        // w6-05a re-point (SETUP): the selection is SEEDED on row 0 (the subject
        // is the keyboard walk, not the click).
        seed_selection(&h, |s| s.select_only(0));
        h.tick_until_idle();
        // 20× ArrowDown → selection walks from row 0 to row 20, well below
        // the ~12-row fold.
        for _ in 0..20 {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "T-2: ArrowDown is Handled");
        }
        h.tick_until_idle();
        assert_eq!(
            selection.get().first().copied(),
            Some(20),
            "T-2: 20 ArrowDowns from row 0 land on row 20"
        );
        controller.offset_signal().get().y
    });

    // The selected row (20) must be inside the visible body window the offset
    // implies. At HEAD offset stays 0 → window is [0, 13) → 20 is below the
    // fold → FAIL.
    let (first, last) = table_window(offset_y, body_viewport_h);
    assert!(
        first <= 20 && 20 < last,
        "T-2: after 20 ArrowDowns the selected row 20 must be inside the visible \
         body window [{first}, {last}) implied by offset.y = {offset_y}. A no-scroll \
         (revert the KeyDown scroll-follow, or the paint size-commit) leaves offset 0 \
         → window [0, 13) → row 20 off-screen → FAIL."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// T-3 — ArrowUp all the way back to the top resets the offset to 0.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn t3_table_arrow_up_to_top_resets_offset() {
    const ROWS: usize = 30;
    let body_viewport_h = 12.0 * ROW_H;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: header_h() + body_viewport_h,
        },
    };

    let offset_y = on_main(move || {
        // w7-15b — mounted, focused, the keys dispatched (see T-2).
        let (mut h, controller, selection) = mounted_table(ROWS, bounds);
        // Drive selection to the bottom first (SEEDED on row 0, w6-05a).
        seed_selection(&h, |s| s.select_only(0));
        h.tick_until_idle();
        for _ in 0..ROWS {
            let _ = h.press_key(Key::ArrowDown);
        }
        h.tick_until_idle();
        assert!(
            controller.offset_signal().get().y > 0.0,
            "T-3 setup: scrolling to the bottom advances the offset"
        );
        // Now ArrowUp all the way back to row 0.
        for _ in 0..ROWS {
            let _ = h.press_key(Key::ArrowUp);
        }
        h.tick_until_idle();
        assert_eq!(
            selection.get().first().copied(),
            Some(0),
            "T-3: ArrowUp ×ROWS returns the selection to row 0"
        );
        controller.offset_signal().get().y
    });

    assert!(
        offset_y.abs() <= 0.5,
        "T-3: ArrowUp back to row 0 must scroll the offset to the top (0.0), got \
         {offset_y}. Reverting the ArrowUp scroll-follow leaves the offset stuck at \
         the bottom."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// T-4 — boundary: selecting the LAST fully-visible row does NOT scroll; the
//       first row PAST the fold DOES.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn t4_table_boundary_last_visible_no_scroll_one_past_scrolls() {
    const ROWS: usize = 30;
    // Exactly 12 fully-visible body rows (no partial row).
    let visible_rows = 12usize;
    let body_viewport_h = visible_rows as f32 * ROW_H;
    let bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: header_h() + body_viewport_h,
        },
    };

    let (offset_at_last_visible, offset_one_past) = on_main(move || {
        // w7-15b — mounted, focused, the keys dispatched (see T-2).
        // ── Case A: select the last fully-visible row (index 11). ────────
        let (mut h, controller_a, selection) = mounted_table(ROWS, bounds);
        seed_selection(&h, |s| s.select_only(0));
        h.tick_until_idle();
        for _ in 0..(visible_rows - 1) {
            let _ = h.press_key(Key::ArrowDown);
        }
        h.tick_until_idle();
        assert_eq!(
            selection.get().first().copied(),
            Some(visible_rows - 1),
            "T-4 case A: selection at the last fully-visible row {}",
            visible_rows - 1
        );
        let offset_at_last_visible = controller_a.offset_signal().get().y;

        // ── Case B: one more ArrowDown → row 12, just past the fold. ─────
        let _ = h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(selection.get().first().copied(), Some(visible_rows));
        let offset_one_past = controller_a.offset_signal().get().y;

        (offset_at_last_visible, offset_one_past)
    });

    assert!(
        offset_at_last_visible.abs() <= 0.5,
        "T-4: selecting the last fully-visible row (11) must NOT scroll (offset stays \
         0), got {offset_at_last_visible}."
    );
    assert!(
        offset_one_past >= ROW_H - 0.5,
        "T-4: selecting one row past the fold (12) must scroll by at least one row \
         (>= {}), got {offset_one_past}. A no-scroll leaves it at 0.",
        ROW_H
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Tree
// ═════════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct TreeNode {
    label: String,
    expandable: bool,
}
impl TreeNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for TreeNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

// A flat tree: root (id 0, expandable) with `n` leaf children (ids 1..=n).
// Expanding the root makes (1 + n) visible rows — a deterministic flat stack
// whose row index == node id.
struct FlatTreeModel {
    notifier: openapp_model::TreeNotifier,
    n: usize,
}
impl FlatTreeModel {
    fn new(n: usize) -> Self {
        Self {
            notifier: Default::default(),
            n,
        }
    }
}
impl openapp_model::TreeNavigation for FlatTreeModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 {
            (1..=self.n as u32).collect()
        } else {
            vec![]
        })
    }
}

impl openapp_model::ModelPublisher for FlatTreeModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for FlatTreeModel {
    type Item = TreeNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<TreeNode> {
        let node: &TreeNode = {
            // Leak a stable per-id node — fine for a test fixture.
            Box::leak(Box::new(TreeNode {
                label: format!("n{id}"),
                expandable: id == 0,
            }))
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &TreeNode = {
            // Leak a stable per-id node — fine for a test fixture.
            Box::leak(Box::new(TreeNode {
                label: format!("n{id}"),
                expandable: id == 0,
            }))
        };
        node.is_expandable()
    }
}

// Visible-row window for the tree given the viewport's offset. The tree paints
// row `idx` at content-Y `idx * ROW_H` (the wrapping ScrollArea translates by
// -offset), so the visible rows are those whose content rect intersects
// [offset, offset + viewport_h].
fn tree_window(oy: f32, viewport_h: f32) -> (usize, usize) {
    let first = (oy / ROW_H).floor() as usize;
    let count = (viewport_h / ROW_H).ceil() as usize + 1;
    (first, first + count)
}

/// Card w6-07b — a Tree holds no controller: it is MOUNTED inside a ScrollArea
/// `viewport_h` tall, and reveals its selected row through the runtime in that
/// nearest declared viewport. The ScrollArea's OWN controller is the
/// observation point.
fn mounted_tree(
    n: usize,
    viewport_h: f32,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    ScrollController,
) {
    use openapp_widget::Sizable;
    let controller = ScrollController::new();
    let c = controller.clone();
    let app = openapp_widget::WidgetApp::new_once(move || {
        let tree =
            Tree::new(FlatTreeModel::new(n), openapp_widgets::TreeCell::display).row_height(ROW_H);
        tree.expand(0);
        openapp_widget::WidgetApp::root(
            openapp_widgets::ScrollArea::new(tree)
                .with_controller(c)
                .width(200.0)
                .height(viewport_h),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 400.0,
        };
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
    (h, controller)
}

/// The mounted Tree (the programmatic `select` door).
fn mounted_select(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    id: u32,
) {
    {
        let rt = common::main_runtime(h);
        let root = rt.root().expect("mounted");
        let arena = rt.arena();
        let tree = rt
            .find(openapp_platform::query::Query::of::<Tree<FlatTreeModel>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<FlatTreeModel>>())
            .expect("the Tree is mounted");
        tree.select(Some(id));
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The Tree's selection, read from the mounted Tree.
fn mounted_selected(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> Option<u32> {
    let rt = common::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let tree = rt
        .find(openapp_platform::query::Query::of::<Tree<FlatTreeModel>>().in_subtree(root))
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<FlatTreeModel>>())
        .expect("the Tree is mounted");
    tree.selection_signal().peek().anchor().copied()
}

// ─────────────────────────────────────────────────────────────────────────
// TR-1 — Tree ArrowDown past the fold scrolls the viewport around it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tr1_tree_arrow_down_scrolls_into_view() {
    // 30 leaf children → 31 visible rows once root is expanded. Viewport = 5
    // rows. ArrowDown walks well below the fold.
    const N: usize = 30;
    let viewport_h = 5.0 * ROW_H;

    let offset_y = on_main(move || {
        let (mut h, controller) = mounted_tree(N, viewport_h);
        // Tab gives the Tree the keyboard; seed the root, then 20× ArrowDown.
        let _ = h.press_key(Key::Tab);
        mounted_select(&mut h, 0);
        for _ in 0..20 {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "TR-1: ArrowDown is Handled");
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            mounted_selected(&h),
            Some(20),
            "TR-1: 20 ArrowDowns from root land on node/row 20"
        );
        controller.offset_signal().peek().y
    });

    let (first, last) = tree_window(offset_y, viewport_h);
    assert!(
        first <= 20 && 20 < last,
        "TR-1: after 20 ArrowDowns the selected row 20 must be inside the visible \
         window [{first}, {last}) implied by the ScrollArea's offset.y = {offset_y}: \
         the Tree did not reveal it."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// TR-2 — Tree ArrowUp back to the root scrolls the viewport to the top.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tr2_tree_arrow_up_to_top_resets_offset() {
    const N: usize = 30;
    let viewport_h = 5.0 * ROW_H;

    let offset_y = on_main(move || {
        let (mut h, controller) = mounted_tree(N, viewport_h);
        let _ = h.press_key(Key::Tab);
        mounted_select(&mut h, 0);
        for _ in 0..N {
            let _ = h.press_key(Key::ArrowDown);
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            controller.offset_signal().peek().y > 0.0,
            "TR-2 setup: walking to the bottom scrolls the viewport"
        );
        for _ in 0..N {
            let _ = h.press_key(Key::ArrowUp);
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            mounted_selected(&h),
            Some(0),
            "TR-2: ArrowUp ×N returns the selection to the root"
        );
        controller.offset_signal().peek().y
    });

    assert!(
        offset_y.abs() <= 0.5,
        "TR-2: ArrowUp back to the root must scroll the viewport to the top \
         (0.0), got {offset_y}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// TR-3 — programmatic `select()` also reveals (the imperative path).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tr3_tree_programmatic_select_scrolls_into_view() {
    const N: usize = 30;
    let viewport_h = 5.0 * ROW_H;

    let offset_y = on_main(move || {
        let (mut h, controller) = mounted_tree(N, viewport_h);
        // Jump straight to row 25 via the imperative select().
        mounted_select(&mut h, 25);
        controller.offset_signal().peek().y
    });

    let (first, last) = tree_window(offset_y, viewport_h);
    assert!(
        first <= 25 && 25 < last,
        "TR-3: a programmatic select(25) must scroll row 25 into the visible window \
         [{first}, {last}) (offset.y = {offset_y}). Reverting the select() \
         reveal leaves offset 0 → row 25 off-screen → FAIL."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// TR-4 — boundary: selecting the last fully-visible row does NOT scroll; one
//        past DOES.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn tr4_tree_boundary_last_visible_no_scroll_one_past_scrolls() {
    const N: usize = 30;
    // 5 fully-visible rows. Rows 0..=4 visible at offset 0; row 5 is one past.
    let visible_rows = 5usize;
    let viewport_h = visible_rows as f32 * ROW_H;

    let (offset_at_last_visible, offset_one_past) = on_main(move || {
        let (mut h, controller) = mounted_tree(N, viewport_h);
        // Select the last fully-visible row (index 4).
        mounted_select(&mut h, (visible_rows - 1) as u32);
        let offset_at_last_visible = controller.offset_signal().peek().y;
        // Select one past the fold (index 5).
        mounted_select(&mut h, visible_rows as u32);
        let offset_one_past = controller.offset_signal().peek().y;
        (offset_at_last_visible, offset_one_past)
    });

    assert!(
        offset_at_last_visible.abs() <= 0.5,
        "TR-4: selecting the last fully-visible row (4) must NOT scroll (offset stays \
         0), got {offset_at_last_visible}."
    );
    assert!(
        offset_one_past >= ROW_H - 0.5,
        "TR-4: selecting one row past the fold (5) must scroll by at least one row \
         (>= {}), got {offset_one_past}.",
        ROW_H
    );
}

/// w7-15b — a `rows`-row table mounted at `bounds` (the window's top-left)
/// and focused: its controller and its selection. Was `stand_in_table_extents`
/// — the detached key witnesses' hand-set extents.
fn mounted_table(
    rows: usize,
    bounds: Rect,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    ScrollController,
    openapp_signals::ReadSignal<openapp_model::Selection<usize>>,
) {
    let controller = ScrollController::new();
    let c = controller.clone();
    let mut h = openapp_widgets_testkit::mount_at(
        Size {
            width: 600.0,
            height: 800.0,
        },
        bounds.size,
        move || make_table(rows, &c),
    );
    let selection = {
        let rt = common::main_runtime(&h);
        let root = rt.root().expect("mounted");
        let arena = rt.arena();
        rt.find(openapp_platform::query::Query::of::<TableView<TModel>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<TableView<TModel>>())
            .expect("the table is mounted")
            .selection_signal()
            .clone()
    };
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    let id = runtime.find(openapp_platform::query::Query::type_name("TableView"))[0];
    runtime
        .focus_mut()
        .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
    h.tick_until_idle();
    (h, controller, selection)
}

/// Seed the MOUNTED table's selection (card w7-18a: the selection goes out
/// read-only; the table's named test writer stands in for a click).
fn seed_selection(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    edit: impl FnOnce(&mut openapp_model::Selection<usize>),
) {
    let rt = common::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let table = rt
        .find(openapp_platform::query::Query::of::<TableView<TModel>>().in_subtree(root))
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<TableView<TModel>>())
        .expect("the table is mounted");
    let mut selection = table.selection_signal().peek();
    edit(&mut selection);
    table.set_selection_for_test(selection);
}
