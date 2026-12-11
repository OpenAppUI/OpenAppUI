//! Card `w7-15b` — the hosts outside the editors scroll through the engine.
//!
//! Each host here used to spell its own scroll onto its controller: a cursor
//! follow (ListView `scroll_to_index`, TableView's row follow, SheetView's
//! cell follow), the viewport keys (ScrollArea, VirtualList), a reset. Once
//! they go through w7-15a's doors (`MountedNode::reveal_content`,
//! `ScrollViewport::keyboard()`, the controller's clamped resets), the engine
//! decides — so a follow CHAINS: a cursor moved in a collection that sits in
//! a scrolled-away outer viewport comes back on screen, as a focused node
//! does. Three families of legs, each measured (the commit that adds this file
//! records which were RED):
//!
//! 1. **The follow chains** — a focused ListView / TableView / SheetView in a
//!    200 px box at the top of an outer ScrollArea; the outer is scrolled
//!    away (offset 1000), then the cursor moves to the box's bottom row: the
//!    outer must bring the box's bottom band, where the followed row sits,
//!    back on screen.
//! 2. **The edge per the declared `EdgePolicy` (ruling R1)** — a latched wheel
//!    gesture that starts over a host already at its top edge: a Chain host
//!    (ListView) passes the scroll outward, a Contain host (SheetView)
//!    swallows it.
//! 3. **The viewport keys** — PageDown scrolls one body height through the
//!    engine on ScrollArea (a focused descendant leaves the key) and a
//!    focused VirtualList.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::rc::Rc;

use openapp_geo::space::Point as SpacePoint;
use openapp_geo::{Point, Size};
use openapp_model::{
    ColumnSpec, ColumnWidth, Notifier, RangeModel, SparseGridModel, TableChange, TableModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, ScrollPhase, UiEvent};
use openapp_widget::{Renderable, Sizable, Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{
    button, column, container, list_view, scroll_area, spacer_of, table_view, virtual_list,
    ScrollController, SheetView,
};

use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 300.0,
    height: 200.0,
};
const BOX_H: f32 = 200.0;
const ROW_H: f32 = 24.0;

struct PlainRow;
impl Renderable for PlainRow {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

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
        (row < self.rows).then_some(row)
    }
}
impl openapp_model::ModelPublisher for TModel {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}

/// `host` in a `BOX_H` box at the top of an outer ScrollArea with 2000 px
/// below it; returns the harness and the outer controller.
fn in_outer<W: Widget + 'static>(
    host: impl FnOnce() -> W + 'static,
) -> (HeadlessHarness<WidgetApp>, ScrollController) {
    let outer = ScrollController::new();
    let oc = outer.clone();
    let h = common::mount(WINDOW, move || {
        scroll_area(
            column()
                .child(container().height(BOX_H).body(host()))
                .child(spacer_of(2000.0)),
        )
        .with_controller(oc)
    });
    (h, outer)
}

fn focus_type(h: &mut HeadlessHarness<WidgetApp>, type_name: &str) {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(type_name));
    assert_eq!(ids.len(), 1, "one {type_name} in the fixture");
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(ids[0]));
    h.tick_until_idle();
}

/// Scroll the outer viewport away from the host (a test-side write), then
/// run `keys`; the followed row sits at the bottom of the host's box, so the
/// outer must come back to at most `BOX_H - 1` (the box's bottom band on
/// screen).
fn follow_brings_the_row_back(
    name: &str,
    h: &mut HeadlessHarness<WidgetApp>,
    outer: &ScrollController,
    inner: &ScrollController,
    keys: &[Key],
) {
    outer.scroll_to(SpacePoint::new(0.0, 1000.0));
    h.tick_until_idle();
    for key in keys {
        h.press_key(key.clone());
    }
    h.tick_until_idle();
    let (i, o) = (inner.offset_signal().get().y, outer.offset_signal().get().y);
    assert!(
        i > 0.0,
        "{name}: the cursor moved below the host's fold, so the host scrolled (inner offset.y {i})"
    );
    assert!(
        o < BOX_H - 1.0,
        "{name}: the followed row must be ON SCREEN — the outer viewport has to bring the host's bottom band back \
         (outer offset.y {o}; the host's box is 0..{BOX_H} in the outer content). A host that writes its own controller \
         scrolls itself and nothing outside it"
    );
}

#[test]
fn a_list_view_cursor_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        let inner = ScrollController::new();
        let ic = inner.clone();
        let selection = openapp_signals::Signal::new(openapp_model::Selection::<usize>::default());
        let (mut h, outer) = in_outer(move || {
            list_view(RangeModel::new(0..100), |_: &usize, _| PlainRow)
                .row_height(ROW_H)
                .scroll(ic)
                .selection(selection, |v: &usize| *v)
        });
        focus_type(&mut h, "ListView");
        follow_brings_the_row_back("ListView End", &mut h, &outer, &inner, &[Key::End]);
    });
}

#[test]
fn a_table_view_cursor_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        let inner = ScrollController::new();
        let ic = inner.clone();
        let (mut h, outer) = in_outer(move || {
            table_view(TModel::new(100))
                .row_height(22.0)
                .scroll(ic)
                .cell_template(|_row, _col, _item: &usize| PlainRow)
        });
        focus_type(&mut h, "TableView");
        follow_brings_the_row_back("TableView End", &mut h, &outer, &inner, &[Key::End]);
    });
}

#[test]
fn a_sheet_view_cursor_follow_chains_through_the_outer_viewport() {
    on_main(|| {
        let inner = ScrollController::new();
        let ic = inner.clone();
        let (mut h, outer) = in_outer(move || SheetView::new(SparseGridModel::new()).scroll(ic));
        focus_type(&mut h, "SheetView");
        follow_brings_the_row_back(
            "SheetView ArrowDown ×20",
            &mut h,
            &outer,
            &inner,
            &vec![Key::ArrowDown; 20],
        );
    });
}

/// A latched gesture over the host at its top edge, scrolling up, with the
/// outer scrolled down to 100: returns the outer's offset after it.
fn edge_gesture(h: &mut HeadlessHarness<WidgetApp>, outer: &ScrollController) -> f32 {
    // The host's box is 0..200 in the outer content: at outer offset 100 its
    // lower half shows at window y 0..100, under the pointer at y 50.
    outer.scroll_to(SpacePoint::new(0.0, 100.0));
    h.tick_until_idle();
    let pos = Point::new(50.0, 50.0);
    for (phase, dy) in [
        (ScrollPhase::Started, -30.0),
        (ScrollPhase::Moved, -30.0),
        (ScrollPhase::Ended, 0.0),
    ] {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            pos,
            delta_x: 0.0,
            delta_y: dy,
            modifiers: Modifiers::NONE,
            phase,
        });
        h.tick();
    }
    h.tick_until_idle();
    outer.offset_signal().get().y
}

#[test]
fn at_its_edge_a_chain_host_passes_the_wheel_outward_and_a_contain_host_swallows_it() {
    on_main(|| {
        // Chain: a ListView at offset 0, scrolled up.
        let inner = ScrollController::new();
        let ic = inner.clone();
        let (mut h, outer) = in_outer(move || {
            list_view(RangeModel::new(0..100), |_: &usize, _| PlainRow)
                .row_height(ROW_H)
                .scroll(ic)
        });
        let o = edge_gesture(&mut h, &outer);
        assert!(
            inner.offset_signal().get().y.abs() <= 0.5,
            "precondition: the list stays at its top edge"
        );
        assert!(o < 100.0 - 0.5, "Chain (ListView): at its edge the wheel passes outward — the outer scrolls up from 100; got {o}");

        // Contain: a SheetView at offset 0, scrolled up.
        let inner = ScrollController::new();
        let ic = inner.clone();
        let (mut h, outer) = in_outer(move || SheetView::new(SparseGridModel::new()).scroll(ic));
        let o = edge_gesture(&mut h, &outer);
        assert!(
            inner.offset_signal().get().y.abs() <= 0.5,
            "precondition: the sheet stays at its top edge"
        );
        assert!((o - 100.0).abs() <= 0.5, "Contain (SheetView): at its edge the wheel is swallowed — the outer stays at 100; got {o}");
    });
}

#[test]
fn page_down_scrolls_a_scroll_area_and_a_virtual_list_one_body_height() {
    on_main(|| {
        // ScrollArea: a focused button inside leaves PageDown to the viewport.
        let outer = ScrollController::new();
        let oc = outer.clone();
        let mut h = common::mount(WINDOW, move || {
            scroll_area(column().child(button("Top")).child(spacer_of(2000.0))).with_controller(oc)
        });
        focus_type(&mut h, "Button");
        h.press_key(Key::PageDown);
        h.tick_until_idle();
        let y = outer.offset_signal().get().y;
        assert!(
            (y - WINDOW.height).abs() <= 0.5,
            "ScrollArea PageDown → one body height ({}); got {y}",
            WINDOW.height
        );

        // VirtualList: focused, standalone (a Tab stop that owns its keys).
        let list = ScrollController::new();
        let lc = list.clone();
        let mut h = common::mount(WINDOW, move || {
            virtual_list(RangeModel::new(0..100), |_: &usize, _| PlainRow)
                .row_height(ROW_H)
                .scroll(lc)
        });
        focus_type(&mut h, "VirtualList");
        h.press_key(Key::PageDown);
        h.tick_until_idle();
        let y = list.offset_signal().get().y;
        assert!(
            (y - WINDOW.height).abs() <= 0.5,
            "VirtualList PageDown → one body height ({}); got {y}",
            WINDOW.height
        );
    });
}
