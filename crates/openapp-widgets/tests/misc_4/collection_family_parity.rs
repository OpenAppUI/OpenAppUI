//! **Card C (collection-parity) — THE FAMILY PARITY LOCK.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHY THIS FILE EXISTS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The four collection widgets — [`ListView`], [`TableView`], [`VirtualList`],
//! [`Tree`] — share a set of *family affordances*. Cards A + B closed the two
//! that had drifted (wheel/trackpad scroll + detached item/cell sizing
//! fidelity). This file is the ANTI-REGRESSION LOCK: it drives ALL FOUR widgets
//! across every shared parity dimension in ONE cohesive matrix, with the
//! deliberate N/A cases ASSERTED (not merely commented) and each N/A's WHY
//! named — so a NEW sibling added to the family cannot ship missing a shared
//! affordance without a red arm here, and an accidental divergence in an
//! existing sibling re-REDs immediately.
//!
//! ## The matrix (rows = parity dimensions, columns = the four widgets)
//!
//! | dimension                    | ListView | TableView | VirtualList        | Tree            |
//! |------------------------------|----------|-----------|--------------------|-----------------|
//! | wheel/trackpad self-scroll   | ✔ advance/saturate/edge | ✔ | ✔ (standalone) / N/A (windowed) | N/A (no offset) |
//! | keyboard scroll-follow       | ✔ Arrow  | ✔ Arrow   | N/A (event-less)   | ✔ Arrow         |
//! | selection: click + keyboard  | ✔ index  | ✔ index   | N/A (no selection) | ✔ NodeId        |
//! | stale-selection clamp        | ✔        | ✔         | N/A                | N/A (by id)     |
//! | detached item/cell sizing    | ✔ item   | ✔ cell    | ✔ item             | (row-band own)  |
//!
//! ### The N/A rationale (named, so the lock is legible)
//!
//! - **VirtualList(parent_offset_windowing) + Tree own NO scroll offset of their
//!   own for the wheel** — the wrapping `ScrollArea` owns the single offset +
//!   translate, so the wheel MUST bubble (`Ignored`) to that scroller. Asserted
//!   below with a LIVE clamp window primed, so the ONLY reason the wheel is
//!   refused is the deliberate non-handling (not a missing metric window).
//! - **VirtualList is the selection-less paint substrate** — selection +
//!   row navigation live on the composing `ListView`. Since w3-19 a
//!   self-bounded `VirtualList` is a Tab stop whose keys SCROLL it (ArrowDown
//!   one row, through the wheel's clamp); it still selects nothing. Asserted
//!   below.
//! - **Tree selection is keyed by `NodeId`, not a flat index**, so the
//!   flat-index stale-clamp dimension is structurally N/A for it (a `NodeId`
//!   either exists in the model or does not).
//!
//! ## Naming standardization (Card C, PART 2)
//!
//! This file calls the family through the STANDARDIZED ScrollController surface:
//! controller INJECTION is `.scroll(controller)` on the collections that scroll
//! themselves (ListView, TableView, VirtualList); the controller READER is
//! `.controller()` on the same. Card w6-07b: a Tree scrolls in the viewport
//! around it and has NO controller API (the conf_3 source arm pins the absence);
//! its keyboard follow is observed on that viewport. Before Card C, `ListView` spelled the
//! injector `with_controller` and `VirtualList` spelled the reader
//! `scroll_controller`. This file therefore does NOT COMPILE until those two
//! renames land — the compiler is the RED→GREEN witness for the standardization
//! (a green build proves every call site was updated). `ScrollArea` is a
//! DIFFERENT (non-collection) widget and keeps its own `with_controller`.
//!
//! ## Band-aid immunity
//!
//! Every arm drives the PRODUCTION `Widget::handle` / `Renderable::paint` path
//! and reads a real observable — the bound `ScrollController::offset_signal`, the live
//! `Selection`/`selected`/`selected_id` signal, or the painted `FillRect`
//! geometry out of a `MockPainter`. No-crash is never the oracle; no source
//! string is asserted. The detached-sizing arms are the END-TO-END companion to
//! Card B's arena-vs-detached equivalence lock
//! (`tests/cardb_detached_arena_flex_parity.rs`), which is the binding
//! anti-drift guarantee that the two solve paths stay identical.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{
    ColumnSpec, ColumnWidth, ListChange, ListModel, Notifier, Selection, SelectionMode,
    TableChange, TableModel, VecModel,
};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers, MouseButton, ScrollPhase, UiEvent};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, PaintCtx, Renderable, Sizable, Widget,
};
use openapp_widgets::{
    container, list_view, row, table_view, virtual_list, ListView, ScrollController, TableView,
    Tree,
};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

// ─────────────────────────────────────────────────────────────────────────
// Shared constants
// ─────────────────────────────────────────────────────────────────────────

const ROW_H: f32 = 20.0;
/// `TableView`'s baked sticky-header band height (`table_view.rs` HEADER_HEIGHT).
/// The TableView sticky header band: the Small label's R15 line box + 15, never
/// under 28 (`table_view.rs` `table_header_height`; public reader `TableView::header_height`).
fn header_h() -> f32 {
    28.0_f32.max(crate::common::line_box(openapp_style::Theme::light().type_scale.small) + 15.0)
}
/// An overflowing model: `30 * 20 = 600` of content vs a 200 viewport.
const ROWS: usize = 30;
/// Distinct fills so a child's painted box is identifiable in the op stream.
const FIXED_FILL: Color = Color::from_rgba_u32(0xFF_11_22_33);
const GROW_FILL: Color = Color::from_rgba_u32(0xFF_44_55_66);

// ─────────────────────────────────────────────────────────────────────────
// Shared leaf + event helpers
// ─────────────────────────────────────────────────────────────────────────

/// A trivial leaf row/cell widget (paints nothing — the offset/selection arms
/// care about the controller + selection state, not the ink).
struct Plain;
impl Renderable for Plain {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Plain {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Drive `event` through the PRODUCTION `Widget::handle` path.
fn dispatch<W: Widget + ?Sized>(
    scope: &SignalScope,
    w: &W,
    event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, event)
}

fn scroll_event(
    pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    delta_y: f32,
) -> openapp_platform::UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        pos,
        delta_x: 0.0,
        delta_y,
        modifiers: Modifiers::default(),
        phase: ScrollPhase::Moved,
    }
}

fn rect(width: f32, height: f32) -> Rect {
    Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size { width, height },
    }
}

/// The painted `FillRrect`/`FillRect` rect for the given solid fill color, if any
/// (the FIRST such call — i.e. row 0's cell/item in a multi-row paint).
fn fill_rect_for(mock: &MockPainter, color: Color) -> Option<Rect> {
    mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRrect { rect, paint, .. } | PaintCall::FillRect { rect, paint } => {
            match paint {
                Paint::Solid(pc) if *pc == color => Some(*rect),
                _ => None,
            }
        }
        _ => None,
    })
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.6
}

// ─────────────────────────────────────────────────────────────────────────
// Model fixtures
// ─────────────────────────────────────────────────────────────────────────

/// A fixed-length `ListModel` over `0..n`.
#[derive(Clone)]
struct VecList {
    items: Rc<Vec<u32>>,
    notifier: Notifier<ListChange>,
}
impl VecList {
    fn new(n: usize) -> Self {
        Self {
            items: Rc::new((0..n as u32).collect()),
            notifier: Notifier::<ListChange>::new(),
        }
    }
}
impl ListModel for VecList {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.items.len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.items.get(index).copied()
    }
}

impl openapp_model::ModelPublisher for VecList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

fn one_fixed_column() -> Vec<ColumnSpec<Col>> {
    vec![ColumnSpec::new(Col::A, "Alpha", ColumnWidth::Fixed(100.0))]
}

/// A fixed row-count `TableModel`, single fixed-100 column.
#[derive(Clone)]
struct TableRows {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl TableRows {
    fn new(rows: usize) -> Self {
        Self {
            rows,
            columns: Rc::new(one_fixed_column()),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for TableRows {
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

impl openapp_model::ModelPublisher for TableRows {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A `TableModel` whose row count lives in an interior `Cell` so a test can
/// SHRINK the model mid-flight (the §28 stale-selection scenario for
/// `TableView`, mirroring `Rc<VecModel>::remove` for `ListView`).
#[derive(Clone)]
struct ShrinkTable {
    rows: Rc<Cell<usize>>,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl ShrinkTable {
    /// Returns the model + the shared row-count handle the test shrinks through.
    fn new(rows: usize) -> (Self, Rc<Cell<usize>>) {
        let handle = Rc::new(Cell::new(rows));
        let model = Self {
            rows: Rc::clone(&handle),
            columns: Rc::new(one_fixed_column()),
            notifier: Notifier::<TableChange>::new(),
        };
        (model, handle)
    }
}
impl TableModel for ShrinkTable {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows.get()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < self.rows.get()).then_some(row)
    }
}

impl openapp_model::ModelPublisher for ShrinkTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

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

/// A flat tree: root (id 0, expandable) with `n` leaf children (ids `1..=n`).
/// Expanding the root makes `1 + n` visible rows — a deterministic flat stack
/// whose row index == node id.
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

// ─────────────────────────────────────────────────────────────────────────
// Widget builders (all through the STANDARDIZED `.scroll(controller)` injector)
// ─────────────────────────────────────────────────────────────────────────

fn build_list(controller: &ScrollController, rows: usize) -> ListView<VecList, Plain> {
    list_view(VecList::new(rows), |_v: &u32, _| Plain)
        .row_height(ROW_H)
        .scroll(controller.clone())
}

/// [`build_list`] with its selection bound (card `w5-24`: keyed by the row's
/// item — here the row number), returned so a witness can read it.
fn build_selecting_list(
    controller: &ScrollController,
    rows: usize,
) -> (ListView<VecList, Plain, u32>, Signal<Selection<u32>>) {
    let selection = Signal::new(Selection::default());
    let list = build_list(controller, rows).selection(selection.clone(), |v: &u32| *v);
    (list, selection)
}

fn build_table(controller: &ScrollController, rows: usize) -> TableView<TableRows> {
    table_view(TableRows::new(rows))
        .row_height(ROW_H)
        .scroll(controller.clone())
        .cell_template(|_row, _col, _item: &usize| Plain)
}

// The visible body window [first, last) a scroll offset implies — the exact
// virtualization math the widgets' paint runs (fix61 helpers).
fn list_window(oy: f32, viewport_h: f32) -> (usize, usize) {
    let first = (oy / ROW_H).floor() as usize;
    let count = (viewport_h / ROW_H).ceil() as usize + 1;
    (first, first + count)
}

// ═════════════════════════════════════════════════════════════════════════
// DIMENSION 1 — wheel / trackpad self-scroll
// ═════════════════════════════════════════════════════════════════════════

/// The window the wheel fixtures mount in (the widget in its top-left corner).
const WHEEL_WIN: Size = Size {
    width: 600.0,
    height: 1000.0,
};

/// Mount `build` at `bounds` through the real runtime (w5-14a: the wheel is
/// the runtime's declared-viewport step, not `Widget::handle`).
fn mounted<W: Widget + 'static>(
    bounds: Rect,
    build: impl FnOnce() -> W + 'static,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    openapp_widgets_testkit::mount_at(WHEEL_WIN, bounds.size, build)
}

/// One bare wheel notch at `pos` through the real dispatcher.
fn wheel(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    pos: Point,
    delta_y: f32,
) -> EventResult {
    openapp_widgets_testkit::wheel(h, pos, 0.0, delta_y)
}

/// ListView: wheel advances, saturates at the clamp, is Ignored at the edge,
/// and is Ignored outside its bounds (w5-14a: a declared scroll viewport the
/// runtime drives, `EdgePolicy::Chain`).
#[test]
fn wheel_list_view_advance_saturate_edge() {
    // 30*20 = 600 content, 200 viewport → max_y = 400.
    let bounds = rect(200.0, 200.0);
    let (advance, saturate, edge_result, edge_y, outside_result) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || build_list(&c, ROWS));
        let r = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        assert_eq!(r, EventResult::Handled, "wheel over a scrollable ListView");
        let advance = controller.offset_signal().get().y;
        let _ = wheel(&mut h, Point::new(10.0, 100.0), 100_000.0);
        let saturate = controller.offset_signal().get().y;
        // edge (already at the bottom) bubbles
        let edge_result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        let edge_y = controller.offset_signal().get().y;
        // outside the list bubbles + does not move
        let outside_result = wheel(&mut h, Point::new(10.0, 500.0), 50.0);
        (advance, saturate, edge_result, edge_y, outside_result)
    });
    assert!(
        approx(advance, 50.0),
        "wheel advances offset.y by 50, got {advance}"
    );
    assert!(
        approx(saturate, 400.0),
        "wheel saturates at max_y = 400, got {saturate}"
    );
    assert_eq!(
        edge_result,
        EventResult::Ignored,
        "at the bottom edge the wheel bubbles"
    );
    assert!(
        approx(edge_y, 400.0),
        "the edge wheel does not move the offset"
    );
    assert_eq!(
        outside_result,
        EventResult::Ignored,
        "outside-bounds wheel bubbles"
    );
}

/// TableView: identical wheel contract, over the sticky-header body viewport.
#[test]
fn wheel_table_view_advance_saturate_edge() {
    let bounds = rect(200.0, header_h() + 200.0); // body max_y = 400
    let (advance, saturate, edge_result, edge_y, outside_result, non_overflow_result) =
        on_main(move || {
            let controller = ScrollController::new();
            let c = controller.clone();
            let mut h = mounted(bounds, move || build_table(&c, ROWS));
            let r = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
            assert_eq!(r, EventResult::Handled, "wheel over a scrollable TableView");
            let advance = controller.offset_signal().get().y;
            let _ = wheel(&mut h, Point::new(10.0, 100.0), 100_000.0);
            let saturate = controller.offset_signal().get().y;
            let edge_result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
            let edge_y = controller.offset_signal().get().y;
            let outside_result = wheel(&mut h, Point::new(10.0, 900.0), 50.0);
            // A non-overflowing table (content fits the viewport) bubbles too.
            let controller_b = ScrollController::new();
            let mut h_b = mounted(bounds, move || build_table(&controller_b, 2));
            let non_overflow_result = wheel(&mut h_b, Point::new(10.0, 100.0), 50.0);
            (
                advance,
                saturate,
                edge_result,
                edge_y,
                outside_result,
                non_overflow_result,
            )
        });
    assert!(
        approx(advance, 50.0),
        "wheel advances TableView offset by 50, got {advance}"
    );
    assert!(
        approx(saturate, 400.0),
        "wheel saturates at max_y = 400, got {saturate}"
    );
    assert_eq!(
        edge_result,
        EventResult::Ignored,
        "bottom-edge wheel bubbles"
    );
    assert!(approx(edge_y, 400.0), "edge wheel does not move the offset");
    assert_eq!(
        outside_result,
        EventResult::Ignored,
        "outside-bounds wheel bubbles"
    );
    assert_eq!(
        non_overflow_result,
        EventResult::Ignored,
        "a non-overflowing table's wheel bubbles"
    );
}

/// VirtualList STANDALONE (`parent_offset_windowing = false`): wheel advances +
/// saturates its own offset.
#[test]
fn wheel_virtual_list_standalone_advance_saturate() {
    let bounds = rect(200.0, 200.0); // max_y = 400
    let (advance_result, advance, saturate) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
        });
        let advance_result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        let advance = controller.offset_signal().get().y;
        let _ = wheel(&mut h, Point::new(10.0, 100.0), 100_000.0);
        let saturate = controller.offset_signal().get().y;
        (advance_result, advance, saturate)
    });
    assert_eq!(
        advance_result,
        EventResult::Handled,
        "standalone VirtualList wheel is Handled"
    );
    assert!(
        approx(advance, 50.0),
        "standalone VirtualList advances by 50, got {advance}"
    );
    assert!(
        approx(saturate, 400.0),
        "standalone VirtualList saturates at 400, got {saturate}"
    );
}

/// N/A — VirtualList(parent_offset_windowing=true): the wrapping `ScrollArea`
/// owns the single offset + translate, so a windowed list declares no viewport
/// and the wheel bubbles even with a LIVE clamp window primed (proving the
/// refusal is the deliberate windowing gate, not a missing metric window).
#[test]
fn wheel_virtual_list_windowed_is_na_and_bubbles() {
    let bounds = rect(200.0, 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
                .parent_offset_windowing(true)
        });
        // Live clamp window: max_y would be 400 if the list were a viewport.
        controller.set_viewport_size_for_test(Size {
            width: 200.0,
            height: 200.0,
        });
        controller.set_content_size_for_test(Size {
            width: 200.0,
            height: 600.0,
        });
        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "N/A: a windowed VirtualList must bubble the wheel to its wrapping ScrollArea"
    );
    assert!(
        approx(offset_y, 0.0),
        "N/A: a windowed VirtualList must not touch the shared offset"
    );
}

/// N/A — Tree owns NO scroll viewport of its own; the wrapping `ScrollArea`
/// owns the offset + wheel. A wheel over a bare `Tree` bubbles (`Ignored`) (card
/// w6-07b: it has no controller at all; before, even one injected with a live
/// clamp window primed stayed still — proving the
/// refusal is the deliberate non-declaration).
#[test]
fn wheel_tree_is_na_and_bubbles() {
    let bounds = rect(200.0, 5.0 * ROW_H);
    let result = on_main(move || {
        // Card w6-07b: a Tree has no controller to inject — the wheel has
        // nothing of the Tree's to move, and must bubble.
        let mut h = mounted(bounds, move || {
            let tree = Tree::new(FlatTreeModel::new(ROWS), openapp_widgets::TreeCell::display)
                .row_height(ROW_H);
            tree.expand(0);
            tree
        });
        wheel(&mut h, Point::new(10.0, 40.0), 50.0)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "N/A: Tree owns no scroll offset — the wheel must bubble to the wrapping ScrollArea"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// DIMENSION 1b — the STANDARDIZED controller reader (`.controller()`) reads the
//                SAME injected `ScrollController` on every widget. Exercises the
//                Card C rename `VirtualList::scroll_controller → controller`
//                (and is the compile-RED witness for it until the rename lands).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn controller_reader_parity_all_widgets() {
    let (list_y, table_y, virtual_y) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            // Inject one shared controller into each widget, write a distinct
            // offset THROUGH it, and read it back THROUGH each widget's
            // `.controller()` reader — proving the reader hands back the shared
            // handle (same Signal backing), not a private copy.
            let lc = ScrollController::new();
            let lv = build_list(&lc, ROWS);
            lc.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 11.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let list_y = lv.controller().offset_signal().get().y;

            let tc = ScrollController::new();
            let tv = build_table(&tc, ROWS);
            tc.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 22.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let table_y = tv.controller().offset_signal().get().y;

            let vc = ScrollController::new();
            let vl = virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(vc.clone());
            vc.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 33.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let virtual_y = vl.controller().offset_signal().get().y;

            // Card w6-07b: Tree has no controller reader (it scrolls in the
            // viewport around it); the conf_3 source arm pins the absence.
            (list_y, table_y, virtual_y)
        })
    });
    assert!(
        approx(list_y, 11.0),
        "ListView::controller() reads the shared offset, got {list_y}"
    );
    assert!(
        approx(table_y, 22.0),
        "TableView::controller() reads the shared offset, got {table_y}"
    );
    assert!(
        approx(virtual_y, 33.0),
        "VirtualList::controller() reads the shared offset, got {virtual_y}"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// DIMENSION 2 — keyboard scroll-follow (Arrow keys move the offset)
// ═════════════════════════════════════════════════════════════════════════

/// Focus the one mounted `type_name` node and settle.
fn focus_type(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    type_name: &str,
) {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(type_name));
    assert_eq!(ids.len(), 1, "one {type_name} in the fixture");
    runtime
        .focus_mut()
        .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(ids[0]));
    h.tick_until_idle();
}

/// ListView: 21× ArrowDown walks the selection to row 20, past the ~10-row fold,
/// and the offset follows so row 20 is inside the implied visible window.
#[test]
fn keyboard_follow_list_view() {
    let viewport_h = 200.0; // 10 rows
    let bounds = rect(200.0, viewport_h);
    let (offset_y, selected_row) = on_main(move || {
        // w7-15b — the follow goes through the runtime (`MountedNode::
        // reveal_content`), so the list is mounted and the keys dispatched.
        let controller = ScrollController::new();
        let selection = Signal::new(Selection::default());
        let (c, sel) = (controller.clone(), selection.clone());
        let mut h = mounted(bounds, move || {
            build_list(&c, ROWS).selection(sel, |v: &u32| *v)
        });
        focus_type(&mut h, "ListView");
        // First ArrowDown (no anchor) selects row 0; 20 more → row 20.
        for _ in 0..21 {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "ArrowDown is Handled");
        }
        h.tick_until_idle();
        let selected_row = selection.get().anchor().map(|row| *row as usize);
        (controller.offset_signal().get().y, selected_row)
    });
    assert_eq!(
        selected_row,
        Some(20),
        "keyboard moves the selection anchor to row 20"
    );
    let (first, last) = list_window(offset_y, viewport_h);
    assert!(
        first <= 20 && 20 < last,
        "keyboard scroll-follow: row 20 must be inside the visible window [{first}, {last}) \
         implied by offset.y = {offset_y}"
    );
}

/// TableView: identical keyboard scroll-follow over the sticky-header body.
#[test]
fn keyboard_follow_table_view() {
    let body_viewport_h = 200.0; // 10 rows
    let bounds = rect(200.0, header_h() + body_viewport_h);
    let (offset_y, selected_row) = on_main(move || {
        // w7-15b — mounted, the keys dispatched (the follow is the runtime's).
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || build_table(&c, ROWS));
        focus_type(&mut h, "TableView");
        for _ in 0..21 {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "ArrowDown is Handled");
        }
        h.tick_until_idle();
        let rt = common::main_runtime(&h);
        let root = rt.root().expect("mounted");
        let arena = rt.arena();
        let tv = rt
            .find(openapp_platform::query::Query::of::<TableView<TableRows>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| {
                (widget as &dyn std::any::Any).downcast_ref::<TableView<TableRows>>()
            })
            .expect("the TableView is mounted");
        let selected = tv.selection_signal().get().first().copied();
        (controller.offset_signal().get().y, selected)
    });
    assert_eq!(
        selected_row,
        Some(20),
        "keyboard moves the TableView selection to row 20"
    );
    let (first, last) = list_window(offset_y, body_viewport_h);
    assert!(
        first <= 20 && 20 < last,
        "keyboard scroll-follow: row 20 must be inside the visible body window [{first}, {last}) \
         implied by offset.y = {offset_y}"
    );
}

/// Tree: ArrowDown past the fold scrolls the viewport AROUND the mounted tree
/// (card w6-07b: the Tree holds no controller; it reveals its selected row
/// through the runtime in the nearest declared viewport — here a ScrollArea,
/// whose own controller is the observation point).
#[test]
fn keyboard_follow_tree() {
    let viewport_h = 5.0 * ROW_H;
    let (offset_y, selected_id) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let app = openapp_widget::WidgetApp::new_once(move || {
            let tree = Tree::new(FlatTreeModel::new(ROWS), openapp_widgets::TreeCell::display)
                .row_height(ROW_H);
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
            let __w606_mount_size = WHEEL_WIN;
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
        let _ = h.press_key(Key::Tab);
        // Seed the root through the mounted tree, then 20× ArrowDown → row 20.
        {
            let rt = common::main_runtime(&h);
            let root = rt.root().expect("mounted");
            let arena = rt.arena();
            rt.find(openapp_platform::query::Query::of::<Tree<FlatTreeModel>>().in_subtree(root))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| {
                    (widget as &dyn std::any::Any).downcast_ref::<Tree<FlatTreeModel>>()
                })
                .expect("the Tree is mounted")
                .select(Some(0));
        }
        for _ in 0..20 {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "Tree ArrowDown is Handled");
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rt = common::main_runtime(&h);
        let root = rt.root().expect("mounted");
        let arena = rt.arena();
        let tree = rt
            .find(openapp_platform::query::Query::of::<Tree<FlatTreeModel>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<Tree<FlatTreeModel>>())
            .expect("the Tree is mounted");
        let selected = tree.selection_signal().peek().anchor().copied();
        (controller.offset_signal().peek().y, selected)
    });
    assert_eq!(
        selected_id,
        Some(20),
        "keyboard moves the Tree selection to node/row 20"
    );
    let (first, last) = list_window(offset_y, viewport_h);
    assert!(
        first <= 20 && 20 < last,
        "keyboard scroll-follow: Tree row 20 must be inside the visible window [{first}, {last}) \
         implied by the viewport's offset.y = {offset_y}"
    );
}

/// w3-19 — a self-bounded VirtualList is a Tab stop and its ArrowDown scrolls
/// ONE row through the wheel's clamp (it has no selection: row navigation lives
/// on the composing `ListView`). Was `keyboard_virtual_list_is_na` (the key was
/// `Ignored`, which left a Tab-reachable list inert).
#[test]
fn keyboard_virtual_list_scrolls_one_row() {
    let bounds = rect(200.0, 200.0);
    let (result, offset_y) = on_main(move || {
        // w7-15b — the list's ArrowDown is the engine's (`arrow_step`), so it is
        // mounted and the key dispatched.
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
        });
        focus_type(&mut h, "VirtualList");
        let result = h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Handled,
        "a focused VirtualList owns its ArrowDown"
    );
    assert!(
        approx(offset_y, ROW_H),
        "a VirtualList ArrowDown scrolls exactly one row (got offset.y = {offset_y})"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// DIMENSION 3 — selection: click selects, keyboard moves
// ═════════════════════════════════════════════════════════════════════════

// Card `w6-05a` re-point (SUBJECT, the three below): the collection is the
// window's root in the production runtime and the click is the harness's; a
// click's row is the runtime's item host's.

/// ListView: a click selects the clicked row index.
#[test]
fn selection_click_list_view() {
    let size = Size {
        width: 200.0,
        height: 200.0,
    };
    let selected = on_main(move || {
        let controller = ScrollController::new();
        let (lv, lv_sel) = build_selecting_list(&controller, ROWS);
        let mut probe = RuntimeProbe::mount(lv, size, Theme::light());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        // Row 3 center at offset 0.
        let _ = probe
            .harness_mut()
            .click_at(Point::new(10.0, 3.0 * ROW_H + ROW_H / 2.0));
        lv_sel.get().contains(&3)
    });
    assert!(selected, "a click on ListView row 3 selects index 3");
}

/// TableView: a click on a body row selects that row index.
#[test]
fn selection_click_table_view() {
    let size = Size {
        width: 200.0,
        height: header_h() + 200.0,
    };
    let selected = on_main(move || {
        let controller = ScrollController::new();
        let tv = build_table(&controller, ROWS);
        let selection = tv.selection_signal().clone();
        let mut probe = RuntimeProbe::mount(tv, size, Theme::light());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        // Body row 3 center (below the sticky header) at offset 0.
        let _ = probe
            .harness_mut()
            .click_at(Point::new(10.0, header_h() + 3.0 * ROW_H + ROW_H / 2.0));
        selection.get().first().copied()
    });
    assert_eq!(
        selected,
        Some(3),
        "a click on TableView body row 3 selects Some(3)"
    );
}

/// Tree: a click on a row selects that node by its stable `NodeId` (not a flat
/// index).
#[test]
fn selection_click_tree_by_node_id() {
    let size = Size {
        width: 200.0,
        height: 10.0 * ROW_H,
    };
    let selected = on_main(move || {
        let tree = Tree::new(FlatTreeModel::new(ROWS), openapp_widgets::TreeCell::display)
            .row_height(ROW_H);
        tree.expand(0);
        let selection = tree.selection_signal().clone();
        let mut probe = RuntimeProbe::mount(tree, size, Theme::light());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        // Row 1 == child node id 1; click well past the disclosure triangle
        // (x large) so it selects rather than toggles.
        let _ = probe
            .harness_mut()
            .click_at(Point::new(150.0, 1.0 * ROW_H + ROW_H / 2.0));
        selection.get().first().copied()
    });
    assert_eq!(
        selected,
        Some(1),
        "a click on Tree row 1 selects node id 1 (by NodeId)"
    );
}

/// N/A — VirtualList has no selection concept: a `MouseDown` is `Ignored` and
/// changes nothing (there is no selection signal to read).
#[test]
fn selection_virtual_list_is_na() {
    let bounds = rect(200.0, 200.0);
    let result = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let mut vl = virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(controller.clone());
            let mut vl_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut vl, &mut vl_geo, bounds);
            dispatch(&scope, &vl, &{
                let __w606_input_0 =
                    openapp_geo::space::Point::new(10.0, 3.0 * ROW_H + ROW_H / 2.0);
                let pos: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            })
        })
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "N/A: a bare VirtualList has no selection to set"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// DIMENSION 3b — STALE out-of-range selection clamps into the live range
//                BEFORE the ±1 keyboard step (ListView + TableView both).
// ─────────────────────────────────────────────────────────────────────────

/// ListView: model-shrink-then-arrow (card `w5-24`, R1). Select row 25, shrink
/// the model 30 → 20: the keyed selection's row 25 VANISHED. The next ArrowUp
/// lands on the live row nearest to it — 19, the last live row (the arrow
/// lands there, it does not step past it) — and nothing out of range remains
/// selected: no phantom, and never the un-clamped 24.
#[test]
fn vanished_selection_resumes_on_the_nearest_live_row_list_view() {
    let bounds = rect(200.0, 200.0);
    let (resumed_19, any_ge_20) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let model: Rc<VecModel<usize>> = Rc::new((0..30).collect::<Vec<_>>().into());
            let selection = Signal::new(Selection::new(SelectionMode::Single));
            let mut lv = list_view(Rc::clone(&model), |_v: &usize, _| Plain)
                .row_height(ROW_H)
                .selection(selection.clone(), |v: &usize| *v)
                .scroll(controller.clone());
            let mut lv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut lv, &mut lv_geo, bounds);
            selection.update(|s| s.click(25));

            // Shrink 30 → 20: below the selected index 25.
            while model.len() > 20 {
                model.remove(model.len() - 1);
            }
            assert_eq!(model.len(), 20, "setup: model shrank to 20 rows");

            let _ = dispatch(&scope, &lv, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let sel = selection.get();
            let any_ge_20 = (20..30).any(|i| sel.contains(&i));
            (sel.contains(&19) && sel.len() == 1, any_ge_20)
        })
    });
    assert!(
        resumed_19,
        "ArrowUp after the selected row 25 vanished from a 20-row model must land on the nearest \
         live row 19 alone (never the out-of-range 24)."
    );
    assert!(!any_ge_20, "no out-of-range row may remain selected");
}

/// TableView: the same (card `w5-24`, R1), driven by a real model shrink
/// (30 → 20) with row 25 selected: the row vanished, so the next ArrowUp lands
/// on the nearest live row — 19 — alone (never the out-of-range 24).
#[test]
fn vanished_selection_resumes_on_the_nearest_live_row_table_view() {
    let selected = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let (model, rows) = ShrinkTable::new(30);
            // The shrink table's rows carry no identity: keyed by row number.
            let selected = Signal::new(Selection::single(25usize));
            let tv = table_view(model)
                .row_height(ROW_H)
                .selection(selected.clone(), |table_row| table_row.index())
                .cell_template(|_row, _col, _item: &usize| Plain);
            // Shrink 30 → 20: row 25 is gone.
            rows.set(20);

            let _ = dispatch(&scope, &tv, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let sel = tv.selection_signal().get();
            (sel.first().copied(), sel.len())
        })
    });
    assert_eq!(
        selected,
        (Some(19), 1),
        "ArrowUp after the selected row 25 vanished from a 20-row table must land on the nearest \
         live row 19 alone (never the out-of-range 24)."
    );
}

// ═════════════════════════════════════════════════════════════════════════
// DIMENSION 4 — detached item/cell fixed-size + grow fidelity (Card B, end to
//               end through each widget's real per-row/per-cell paint seam).
//
// Companion to the arena-vs-detached equivalence lock
// (`tests/cardb_detached_arena_flex_parity.rs`): here we prove the widgets
// actually EXERCISE the fixed-fidelity solve for their item/cell templates. A
// fixed-size child keeps its declared width; a grow (`.fill()`) sibling absorbs
// the remaining track.
// ═════════════════════════════════════════════════════════════════════════

const FIDELITY_ROW_H: f32 = 24.0;

/// TableView cells: a `row(fixed 20, fill)` cell template in a 100-wide column
/// renders the fixed child at 20 and the fill child at the remaining 80.
#[test]
fn detached_fidelity_table_view_cell() {
    let bounds = rect(200.0, 80.0);
    let (fixed, grow) = on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let tv = table_view(TableRows::new(ROWS))
                .row_height(FIDELITY_ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| {
                    row()
                        .gap(0.0)
                        .child(
                            container()
                                .background(Paint::Solid(FIXED_FILL))
                                .width(20.0)
                                .height(20.0),
                        )
                        .child(container().background(Paint::Solid(GROW_FILL)).fill())
                });
            // The mounted table's runtime paint (a table's rows are mounted
            // nodes).
            let mock = mounted_paint(tv, bounds);
            (
                fill_rect_for(&mock, FIXED_FILL),
                fill_rect_for(&mock, GROW_FILL),
            )
        })
    });
    let fixed = fixed.expect("TableView fixed cell child must paint its fill");
    let grow = grow.expect("TableView fill cell child must paint its fill");
    assert!(
        approx(fixed.size.width, 20.0),
        "fixed cell child stays 20 wide, got {:?}",
        fixed.size
    );
    assert!(
        approx(grow.size.width, 80.0),
        "the fill cell child grows to the remaining 80 of the 100-wide column, got {:?}",
        grow.size
    );
}

/// ListView items: a `row(fixed 20, fill)` item template in a 200-wide list
/// renders the fixed child at 20 and the fill child at the remaining 180.
#[test]
fn detached_fidelity_list_view_item() {
    let bounds = rect(200.0, 80.0);
    let (fixed, grow) = on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let lv = list_view(VecList::new(ROWS), |_v: &u32, _| {
                row()
                    .gap(0.0)
                    .child(
                        container()
                            .background(Paint::Solid(FIXED_FILL))
                            .width(20.0)
                            .height(20.0),
                    )
                    .child(container().background(Paint::Solid(GROW_FILL)).fill())
            })
            .row_height(FIDELITY_ROW_H)
            .scroll(controller.clone());
            // The mounted list's runtime paint.
            let mock = mounted_paint(lv, bounds);
            (
                fill_rect_for(&mock, FIXED_FILL),
                fill_rect_for(&mock, GROW_FILL),
            )
        })
    });
    let fixed = fixed.expect("ListView fixed item child must paint its fill");
    let grow = grow.expect("ListView fill item child must paint its fill");
    assert!(
        approx(fixed.size.width, 20.0),
        "fixed item child stays 20 wide, got {:?}",
        fixed.size
    );
    assert!(
        approx(grow.size.width, 180.0),
        "the fill item child grows to the remaining 180 of the 200-wide list, got {:?}",
        grow.size
    );
}

/// VirtualList items: same fidelity (VirtualList is the paint substrate the
/// `ListView` composes).
#[test]
fn detached_fidelity_virtual_list_item() {
    let bounds = rect(200.0, 80.0);
    let (fixed, grow) = on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let vl = virtual_list(VecList::new(ROWS), |_v: &u32, _| {
                row()
                    .gap(0.0)
                    .child(
                        container()
                            .background(Paint::Solid(FIXED_FILL))
                            .width(20.0)
                            .height(20.0),
                    )
                    .child(container().background(Paint::Solid(GROW_FILL)).fill())
            })
            .row_height(FIDELITY_ROW_H)
            .scroll(controller.clone());
            // The mounted list's runtime paint.
            let mock = mounted_paint(vl, bounds);
            (
                fill_rect_for(&mock, FIXED_FILL),
                fill_rect_for(&mock, GROW_FILL),
            )
        })
    });
    let fixed = fixed.expect("VirtualList fixed item child must paint its fill");
    let grow = grow.expect("VirtualList fill item child must paint its fill");
    assert!(
        approx(fixed.size.width, 20.0),
        "fixed item child stays 20 wide, got {:?}",
        fixed.size
    );
    assert!(
        approx(grow.size.width, 180.0),
        "the fill item child grows to the remaining 180 of the 200-wide list, got {:?}",
        grow.size
    );
}

// ═════════════════════════════════════════════════════════════════════════
// DIMENSION 5 — edge arms (empty model, single row, model-shrink, over-scroll)
// ═════════════════════════════════════════════════════════════════════════

/// Empty model: ArrowDown / wheel are inert across the family (no panic, no
/// offset move, keyboard `Ignored` on the empty collections).
#[test]
fn edge_empty_model_is_inert() {
    let bounds = rect(200.0, 200.0);
    let (lv_key, lv_off, tv_key, tv_off, vl_wheel, vl_off) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let lc = ScrollController::new();
            let mut lv = build_list(&lc, 0);
            let mut lv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut lv, &mut lv_geo, bounds);
            let lv_key = dispatch(&scope, &lv, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });

            let tc = ScrollController::new();
            let mut tv = build_table(&tc, 0);
            let mut tv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut tv, &mut tv_geo, rect(200.0, header_h() + 200.0));
            let tv_key = dispatch(&scope, &tv, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });

            let vc = ScrollController::new();
            let mut vl = virtual_list(VecList::new(0), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(vc.clone());
            let mut vl_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut vl, &mut vl_geo, bounds);
            let vl_wheel = dispatch(
                &scope,
                &vl,
                &scroll_event(openapp_geo::space::Point::new(10.0, 50.0), 50.0),
            );

            (
                lv_key,
                lc.offset_signal().get().y,
                tv_key,
                tc.offset_signal().get().y,
                vl_wheel,
                vc.offset_signal().get().y,
            )
        })
    });
    assert_eq!(
        lv_key,
        EventResult::Ignored,
        "empty ListView ignores ArrowDown"
    );
    assert!(approx(lv_off, 0.0), "empty ListView offset stays 0");
    assert_eq!(
        tv_key,
        EventResult::Ignored,
        "empty TableView ignores ArrowDown"
    );
    assert!(approx(tv_off, 0.0), "empty TableView offset stays 0");
    assert_eq!(
        vl_wheel,
        EventResult::Ignored,
        "empty VirtualList wheel bubbles"
    );
    assert!(approx(vl_off, 0.0), "empty VirtualList offset stays 0");
}

/// Single row that fits the viewport: the wheel bubbles (no overflow) for every
/// self-scrolling sibling; ArrowDown selects the sole row without moving the
/// offset.
#[test]
fn edge_single_row_no_overflow() {
    let bounds = rect(200.0, 200.0);
    let (lv_wheel, lv_key, lv_sel, lv_off) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let (mut lv, selection) = build_selecting_list(&controller, 1);
            let mut lv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut lv, &mut lv_geo, bounds);
            let lv_wheel = dispatch(
                &scope,
                &lv,
                &scroll_event(openapp_geo::space::Point::new(10.0, 50.0), 50.0),
            );
            let lv_key = dispatch(&scope, &lv, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let _ = prepare_and_paint(&mut lv, &mut lv_geo, bounds);
            let lv_sel = selection.get().contains(&0);
            (lv_wheel, lv_key, lv_sel, controller.offset_signal().get().y)
        })
    });
    assert_eq!(
        lv_wheel,
        EventResult::Ignored,
        "a non-overflowing single-row list bubbles the wheel"
    );
    assert_eq!(
        lv_key,
        EventResult::Handled,
        "ArrowDown on a single-row list selects row 0"
    );
    assert!(lv_sel, "ArrowDown selects the sole row 0");
    assert!(approx(lv_off, 0.0), "a fitting single row moves no offset");
}

/// Over-scroll from the top: a NEGATIVE wheel at offset 0 cannot move the
/// clamped offset below zero, so it bubbles (`Ignored`) for every self-scroller.
#[test]
fn edge_over_scroll_top_bubbles() {
    let list_bounds = rect(200.0, 200.0);
    let table_bounds = rect(200.0, header_h() + 200.0);
    let (lv_result, lv_off, tv_result, tv_off, vl_result, vl_off) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let lc = ScrollController::new();
            let mut lv = build_list(&lc, ROWS);
            let mut lv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut lv, &mut lv_geo, list_bounds);
            let lv_result = dispatch(
                &scope,
                &lv,
                &scroll_event(openapp_geo::space::Point::new(10.0, 50.0), -50.0),
            );

            let tc = ScrollController::new();
            let mut tv = build_table(&tc, ROWS);
            let mut tv_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut tv, &mut tv_geo, table_bounds);
            let tv_result = dispatch(
                &scope,
                &tv,
                &scroll_event(
                    openapp_geo::space::Point::new(10.0, header_h() + 50.0),
                    -50.0,
                ),
            );

            let vc = ScrollController::new();
            let mut vl = virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(vc.clone());
            let mut vl_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepare_and_paint(&mut vl, &mut vl_geo, list_bounds);
            let vl_result = dispatch(
                &scope,
                &vl,
                &scroll_event(openapp_geo::space::Point::new(10.0, 50.0), -50.0),
            );

            (
                lv_result,
                lc.offset_signal().get().y,
                tv_result,
                tc.offset_signal().get().y,
                vl_result,
                vc.offset_signal().get().y,
            )
        })
    });
    assert_eq!(
        lv_result,
        EventResult::Ignored,
        "over-scroll up at the top bubbles (ListView)"
    );
    assert!(
        approx(lv_off, 0.0),
        "over-scroll up cannot drive the offset below 0 (ListView)"
    );
    assert_eq!(
        tv_result,
        EventResult::Ignored,
        "over-scroll up at the top bubbles (TableView)"
    );
    assert!(
        approx(tv_off, 0.0),
        "over-scroll up cannot drive the offset below 0 (TableView)"
    );
    assert_eq!(
        vl_result,
        EventResult::Ignored,
        "over-scroll up at the top bubbles (VirtualList)"
    );
    assert!(
        approx(vl_off, 0.0),
        "over-scroll up cannot drive the offset below 0 (VirtualList)"
    );
}

/// Card `w6-05b2-i` — paint `widget` mounted as the root of a `bounds`-sized
/// window through the production runtime, into a mock. A list's rows are
/// MOUNTED nodes now: a detached list (`prepare_and_paint`) mounts none.
fn mounted_paint(widget: impl Widget + 'static, bounds: Rect) -> MockPainter {
    let mut probe = RuntimeProbe::mount(widget, bounds.size, Theme::light());
    let h = probe.harness_mut();
    for _ in 0..2 {
        let _ = h.now();
        let _ = h.tick();
    }
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the probe's runtime");
    runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter);
    painter
}

// Detached collection fixtures explicitly prepare before consuming geometry.
fn prepare_and_paint(
    widget: &mut dyn openapp_widget::Widget,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> common::MockPainter {
    geo.prepare(widget, bounds);
    paint_into_mock(&*widget, bounds)
}
