//! **w5-121 — a pointer press never scrolls what it pressed.**
//!
//! Measured on sniff b4e455d9f before this card: the runtime reveals the
//! focused widget in its nearest scroll viewport on EVERY focus change,
//! whatever caused it. A press on a control that lies half under a
//! viewport's edge focuses it; the end-of-frame reveal scrolls it clear; the
//! release then lands on whatever moved under the pointer, and the click is
//! lost. The control under the pointer is visible by definition.
//!
//! The rule: a press that focuses a node ON ITS HIT PATH reveals nothing.
//! Keyboard focus (Tab), programmatic focus, and a focus the press's handler
//! sends OFF the path (a label that focuses its field) reveal as before.
//!
//! Method: a 300 × 200 ScrollArea whose content puts the subject across the
//! bottom edge (precondition asserted from the committed rects); the press
//! goes to the subject's visible part; the witness is the controller's
//! offset and the subject's own effect (a click, a caret, a selection).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::HashSet;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::{MapTreeModel, Selection};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    button, code_area, column, container, labeled, scroll_area, spacer_of, text_field,
    ScrollController, TreeCell,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 400.0,
};
const AREA_W: f32 = 300.0;
const AREA_H: f32 = 200.0;

thread_local! {
    static CLICKS: Cell<u32> = const { Cell::new(0) };
}

fn clicks() -> u32 {
    CLICKS.with(Cell::get)
}

/// A counted button `h` px tall.
fn counted(label: &str, h: f32) -> impl Widget {
    let b = button(label.to_string()).height(h);
    b.clicked().listen(|_| CLICKS.with(|c| c.set(c.get() + 1)));
    b
}

/// The fixture: `content()` (the subject pushed down to the bottom edge by a
/// spacer, a 600 px spacer after it keeping the content overflowing) in a
/// 300 × 200 ScrollArea on the window's top edge.
fn mounted(
    ctrl: &ScrollController,
    content: impl Fn() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    install_default_text_model_registry_factory();
    CLICKS.with(|c| c.set(0));
    let c = ctrl.clone();
    let app = WidgetApp::new(move || {
        let area = scroll_area(content()).with_controller(c.clone());
        WidgetApp::root(column().child(container().width(AREA_W).height(AREA_H).body(area)))
    });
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
    h
}

/// Every mounted node whose type is `name` (its path's last segment,
/// generic or not), top to bottom.
fn ids(h: &HeadlessHarness<WidgetApp>, name: &str) -> Vec<WidgetId> {
    let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
    let arena = rt.arena();
    let (generic, plain) = (format!("::{name}<"), format!("::{name}"));
    let root = rt.root().expect("a root");
    let mut out: Vec<WidgetId> = std::iter::once(root)
        .chain(rt.descendants(root))
        .filter(|id| {
            arena.get(*id).is_some_and(|w| {
                let tn = w.type_name();
                tn == name || tn.contains(&generic) || tn.ends_with(&plain)
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let (ra, rb) = (
            allocation(h, *a).unwrap_or_default(),
            allocation(h, *b).unwrap_or_default(),
        );
        ra.origin.y.total_cmp(&rb.origin.y)
    });
    out
}

// These premises need the full native allocation across the viewport boundary;
// that projection already applies scroll once, so `visible_bottom` must not
// subtract it again.
fn allocation(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Option<Rect> {
    h.app()
        .runtime(h.window_id())
        .expect("receiving runtime")
        .native_allocation_for_test(id)
}

fn area(h: &HeadlessHarness<WidgetApp>) -> Rect {
    let id = ids(h, "ScrollArea")[0];
    allocation(h, id).expect("the ScrollArea is laid out")
}

fn focused(h: &HeadlessHarness<WidgetApp>) -> Option<WidgetId> {
    h.app()
        .runtime(h.window_id())
        .expect("the app's runtime")
        .focus()
        .focused()
        .map(|f| f.id())
}

/// The subject straddles the area's bottom edge; the point is inside its
/// visible part, 5 px above the edge.
fn straddle(h: &HeadlessHarness<WidgetApp>, subject: Rect, what: &str) -> Point {
    let a = area(h);
    let edge = a.origin.y + a.size.height;
    assert!(
        subject.origin.y < edge - 6.0 && subject.origin.y + subject.size.height > edge + 1.0,
        "[w5-121 precondition] the {what} must straddle the viewport's bottom edge {edge}: it spans {} .. {}",
        subject.origin.y,
        subject.origin.y + subject.size.height
    );
    Point::new(subject.origin.x + 20.0, edge - 5.0)
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=a press that focuses the control under the pointer reveals nothing: one press on a button half below a viewport's bottom edge clicks it and the offset does not move
//
// Measured: the click itself survives on the base whatever the visible part —
// a MINIMAL reveal moves the button's hidden edge onto the viewport's edge, so
// the pointer stays over it. The interaction a press-reveal loses is pinned
// where the focused node is larger than what was pressed (a list half below
// the edge: `a_second_press_on_a_list_half_below_an_outer_edge_lands_on_the_same_row`)
// and where the reveal's bound is not the visible edge (w5-115's band: the
// corner press, conf_6 `a_corner_press_belongs_to_the_content`).
#[test]
fn a_press_on_a_button_half_below_the_edge_clicks_it_and_scrolls_nothing() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, || {
            Box::new(
                column()
                    .child(spacer_of(180.0))
                    .child(counted("half", 40.0))
                    .child(spacer_of(600.0)),
            )
        });
        let half = ids(&h, "Button")[0];
        let at = straddle(&h, allocation(&h, half).unwrap(), "button");
        let before = ctrl.offset_signal().peek();
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let after = ctrl.offset_signal().peek();
        assert!(
            clicks() == 1 && (after.y - before.y).abs() < 0.5 && focused(&h) == Some(half),
            "[w5-121] one press on a button half below the edge must click it and move nothing: clicks {}, \
             offset {before:?} → {after:?}, focused on it: {}",
            clicks(),
            focused(&h) == Some(half)
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=guard; mechanism=keyboard focus still reveals: Tab onto the button half below the edge scrolls it wholly into the viewport
#[test]
fn tab_onto_a_button_half_below_the_edge_reveals_it() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, || {
            Box::new(
                column()
                    .child(counted("top", 30.0))
                    .child(spacer_of(150.0))
                    .child(counted("half", 40.0))
                    .child(spacer_of(600.0)),
            )
        });
        let [top, half] = ids(&h, "Button")[..] else {
            panic!("two buttons")
        };
        let _ = straddle(&h, allocation(&h, half).unwrap(), "button");
        let w = h.window_id();
        h.app_mut()
            .runtime_mut(w)
            .expect("runtime")
            .set_focus(Some(top));
        h.tick();
        h.press_key(Key::Tab);
        h.tick();
        let a = area(&h);
        let b = allocation(&h, half).unwrap();
        let o = ctrl.offset_signal().peek();
        // The owner projection already applies scroll exactly once.
        let visible_bottom = b.origin.y + b.size.height;
        assert!(
            focused(&h) == Some(half) && o.y > 0.0 && visible_bottom <= a.origin.y + a.size.height + 0.5,
            "[w5-121] Tab onto the half-hidden button must reveal it: focused on it {}, offset {o:?}, its \
             visible bottom {visible_bottom} vs the edge {}",
            focused(&h) == Some(half),
            a.origin.y + a.size.height
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=guard; mechanism=a focus the press sends OFF its hit path still reveals (a label click focuses its field below the fold), and a programmatic focus after a pointer press still reveals
#[test]
fn a_focus_sent_off_the_pressed_path_and_a_later_programmatic_focus_still_reveal() {
    on_main(|| {
        let mut failures = Vec::new();
        // (a) the label is visible above the edge, its field below it.
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, || {
            Box::new(
                column()
                    .child(spacer_of(170.0))
                    .child(labeled(
                        "Name",
                        text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                            .build()
                            .height(40.0),
                    ))
                    .child(spacer_of(600.0)),
            )
        });
        let field = ids(&h, "TextField")[0];
        let label = ids(&h, "Text")
            .into_iter()
            .find(|id| {
                allocation(&h, *id).is_some_and(|b| b.origin.y > 160.0 && b.origin.y < 200.0)
            })
            .expect("the label");
        let a = area(&h);
        let fb = allocation(&h, field).unwrap();
        assert!(
            fb.origin.y + fb.size.height > a.origin.y + a.size.height + 1.0,
            "[w5-121 precondition] the field reaches below the edge"
        );
        let lb = allocation(&h, label).unwrap();
        let at = Point::new(lb.origin.x + 5.0, lb.origin.y + lb.size.height * 0.5);
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let o = ctrl.offset_signal().peek();
        if focused(&h) != Some(field) || o.y <= 0.0 {
            failures.push(format!(
                "a label click focuses its field below the fold (OFF the pressed path) and must reveal it: focused \
                 on the field {}, offset {o:?}",
                focused(&h) == Some(field)
            ));
        }
        // (b) a pointer press focuses a visible button; a programmatic focus
        // of a button far below, later, still reveals.
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, || {
            Box::new(
                column()
                    .child(counted("top", 30.0))
                    .child(spacer_of(600.0))
                    .child(counted("deep", 30.0)),
            )
        });
        let [top, deep] = ids(&h, "Button")[..] else {
            panic!("two buttons")
        };
        let tb = allocation(&h, top).unwrap();
        let at = Point::new(tb.origin.x + 10.0, tb.origin.y + 10.0);
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let w = h.window_id();
        h.app_mut()
            .runtime_mut(w)
            .expect("runtime")
            .set_focus(Some(deep));
        h.tick();
        let o = ctrl.offset_signal().peek();
        if focused(&h) != Some(deep) || o.y <= 0.0 {
            failures.push(format!(
                "a programmatic focus after a pointer press must reveal the button below the fold: focused on it {}, \
                 offset {o:?}",
                focused(&h) == Some(deep)
            ));
        }
        assert!(failures.is_empty(), "[w5-121]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=a press into an editor half below the edge places its caret and scrolls nothing (TextField and CodeArea)
#[test]
fn a_press_into_an_editor_half_below_the_edge_places_the_caret_and_scrolls_nothing() {
    on_main(|| {
        let mut failures = Vec::new();
        for editor in ["TextField", "CodeArea"] {
            let ctrl = ScrollController::new();
            let mut h = mounted(&ctrl, move || -> Box<dyn Widget> {
                let head = column().child(spacer_of(175.0));
                let head = match editor {
                    "TextField" => head.child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            "hello world".to_string(),
                        )))
                        .build()
                        .height(40.0),
                    ),
                    _ => head.child(
                        code_area(EditHistory::new(openapp_text::GapBuffer::from(
                            "fn main() {}\nlet x = 1;\n".to_string(),
                        )))
                        .height(60.0),
                    ),
                };
                Box::new(head.child(spacer_of(600.0)))
            });
            let id = ids(&h, editor)[0];
            let at = straddle(&h, allocation(&h, id).unwrap(), editor);
            let before = ctrl.offset_signal().peek();
            h.mouse_down(at);
            h.mouse_up(at);
            h.tick();
            let after = ctrl.offset_signal().peek();
            if focused(&h) != Some(id) || (after.y - before.y).abs() > 0.5 {
                failures.push(format!(
                    "{editor}: a press into its visible part must focus it and move nothing: focused {}, offset \
                     {before:?} → {after:?}",
                    focused(&h) == Some(id)
                ));
            }
        }
        assert!(failures.is_empty(), "[w5-121]\n{}", failures.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=the other half of w5-121 (w7-15c ruling c): the press placed the caret without arming the follow, but a KEY move of the caret into the editor's hidden part reveals it through the engine's chain
#[test]
fn arrow_down_into_the_half_hidden_line_reveals_it() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, move || -> Box<dyn Widget> {
            let head = column().child(spacer_of(175.0));
            let head = head.child(
                code_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "fn main() {}\nlet x = 1;\nlet y = 2;\n".to_string(),
                )))
                .height(60.0),
            );
            Box::new(head.child(spacer_of(600.0)))
        });
        let id = ids(&h, "CodeArea")[0];
        let at = straddle(&h, allocation(&h, id).unwrap(), "CodeArea");
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let pressed = ctrl.offset_signal().peek();
        assert_eq!(
            focused(&h),
            Some(id),
            "[w5-121] the press focuses the editor"
        );
        for _ in 0..2 {
            h.press_key(Key::ArrowDown);
        }
        h.tick_until_idle();
        let after = ctrl.offset_signal().peek();
        assert!(
            after.y > pressed.y + 0.5,
            "[w5-121 / w7-15c ruling c] a KEY move of the caret into the editor's hidden lines must reveal them \
             (the press only disarmed the follow): outer offset {pressed:?} → {after:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=a press on a Tree row half below an outer viewport's edge selects it and scrolls nothing (the Tree's own press reveal, card w6-07b)
#[test]
fn a_press_on_a_tree_row_half_below_the_edge_selects_it_and_scrolls_nothing() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let selection: Signal<Selection<u32>> = Signal::new(Selection::default());
        let sel = selection.clone();
        let mut h = mounted(&ctrl, move || {
            let mut model = MapTreeModel::new(0u32, "root".to_owned());
            for id in 1..=12u32 {
                model.insert_child(0, id, format!("row {id}")).unwrap();
            }
            let tree = openapp_widgets::tree(model, TreeCell::display)
                .row_height(24.0)
                .expanded(Signal::new(HashSet::from([0u32])))
                .selection(sel.clone());
            // Row k (0-based, the root first) spans 188 + 24k: row 0 straddles.
            Box::new(
                column()
                    .child(spacer_of(188.0))
                    .child(tree)
                    .child(spacer_of(600.0)),
            )
        });
        let a = area(&h);
        let edge = a.origin.y + a.size.height;
        let tree = ids(&h, "Tree")[0];
        let tb = allocation(&h, tree).unwrap();
        assert!(
            tb.origin.y < edge - 6.0 && tb.origin.y + 24.0 > edge + 1.0,
            "[w5-121 precondition] the tree's first row straddles the edge: {tb:?}"
        );
        let at = Point::new(tb.origin.x + 60.0, edge - 5.0);
        let before = ctrl.offset_signal().peek();
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let after = ctrl.offset_signal().peek();
        let selected = selection.peek().contains(&0);
        assert!(
            selected && (after.y - before.y).abs() < 0.5,
            "[w5-121] a press on the Tree row half below the edge must select it and move nothing: selected {selected}, \
             offset {before:?} → {after:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=pin; mechanism=a secondary press (the context menu) on a field half below the edge scrolls nothing — measured before the card
#[test]
fn a_secondary_press_on_a_field_half_below_the_edge_scrolls_nothing() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let mut h = mounted(&ctrl, || {
            Box::new(
                column()
                    .child(spacer_of(175.0))
                    .child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            "hello".to_string(),
                        )))
                        .build()
                        .height(40.0),
                    )
                    .child(spacer_of(600.0)),
            )
        });
        let id = ids(&h, "TextField")[0];
        let at = straddle(&h, allocation(&h, id).unwrap(), "field");
        let before = ctrl.offset_signal().peek();
        h.right_click_at(at);
        h.tick();
        let after = ctrl.offset_signal().peek();
        assert!(
            (after.y - before.y).abs() < 0.5,
            "[w5-121] a secondary press on the half-hidden field must move nothing: offset {before:?} → {after:?}"
        );
    });
}

// ── The collection roster: a press on a row half under the collection's OWN
// edge ─────────────────────────────────────────────────────────────────────

/// Every declared viewport's offset in the window, by node.
fn offsets(
    h: &HeadlessHarness<WidgetApp>,
) -> Vec<(
    WidgetId,
    openapp_geo::space::Point<openapp_geo::space::Content>,
)> {
    let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
    let root = rt.root().expect("a root");
    std::iter::once(root)
        .chain(rt.descendants(root))
        .filter_map(|id| rt.scroll_viewport_offset_for_test(id).map(|o| (id, o)))
        .collect()
}

/// One collection of the roster: its build, the node that frames its rows,
/// its row pitch, and what it picked (`None`: it has no selection).
struct Collection {
    name: &'static str,
    node: &'static str,
    pitch: f32,
    build: Box<dyn Fn() -> Box<dyn Widget>>,
    picked: Box<dyn Fn() -> Option<String>>,
    /// Scroll a row reveal writes that is no declared viewport's.
    inner_scroll: Option<InnerScroll>,
}

/// A collection's own scroll state, read off its mounted node.
type InnerScroll = Box<dyn Fn(&HeadlessHarness<WidgetApp>, WidgetId) -> Vec<f32>>;

/// `openapp_widgets::column_view::COLUMN_ROW_HEIGHT` (not re-exported).
const COLUMN_ROW: f32 = 22.0;

/// A one-column table of names.
#[derive(Clone)]
struct Names {
    rows: std::rc::Rc<Vec<String>>,
    columns: std::rc::Rc<Vec<openapp_model::ColumnSpec<u8>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl openapp_model::TableModel for Names {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.len()
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        self.rows.get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for Names {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

fn names_table(rows: Vec<String>) -> Names {
    Names {
        rows: std::rc::Rc::new(rows),
        columns: std::rc::Rc::new(vec![openapp_model::ColumnSpec::new(
            0,
            "Name".to_string(),
            openapp_model::ColumnWidth::Fixed(160.0),
        )]),
        notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
    }
}

fn roster() -> Vec<Collection> {
    const ROW: f32 = 24.0;
    let names = || (0..40).map(|i| format!("row {i}")).collect::<Vec<_>>();
    let list_sel: Signal<Selection<String>> = Signal::new(Selection::default());
    let table_sel: Signal<Selection<usize>> = Signal::new(Selection::default());
    let column_sel: Signal<Selection<u32>> = Signal::new(Selection::default());
    let sheet_sel: Signal<openapp_grid::engine::Selection2D> = Signal::new(Default::default());
    let tree_model = || {
        let mut model = MapTreeModel::new(0u32, "root".to_owned());
        for id in 1..=40u32 {
            model.insert_child(0, id, format!("row {id}")).unwrap();
        }
        model
    };
    let (ls, ts, cs, ss) = (
        list_sel.clone(),
        table_sel.clone(),
        column_sel.clone(),
        sheet_sel.clone(),
    );
    vec![
        Collection {
            name: "ListView",
            node: "ListView",
            pitch: ROW,
            build: Box::new(move || {
                Box::new(
                    openapp_widgets::list_view(
                        std::rc::Rc::new(openapp_model::VecModel::from(names())),
                        |s: &String, _| openapp_widgets::text(s.clone()),
                    )
                    .selection(ls.clone(), |s: &String| s.clone())
                    .row_height(ROW)
                    .width(240.0)
                    .height(4.5 * ROW),
                )
            }),
            picked: Box::new(move || list_sel.peek().anchor().cloned()),
            inner_scroll: None,
        },
        Collection {
            name: "TableView",
            node: "TableView",
            pitch: ROW,
            build: Box::new(move || {
                Box::new(
                    openapp_widgets::table_view(names_table(names()))
                        .selection(ts.clone(), |row| row.index())
                        .cell_template(|_, _, name: &String| openapp_widgets::text(name.clone()))
                        .row_height(ROW)
                        .width(240.0)
                        .height(4.5 * ROW + 30.0),
                )
            }),
            picked: Box::new(move || table_sel.peek().anchor().map(|i| format!("row {i}"))),
            inner_scroll: None,
        },
        Collection {
            name: "VirtualList",
            node: "VirtualList",
            pitch: ROW,
            build: Box::new(|| {
                Box::new(
                    openapp_widgets::virtual_list(
                        openapp_model::RangeModel::new(0..40usize),
                        |i: &usize, _| openapp_widgets::text(format!("row {i}")),
                    )
                    .row_height(ROW)
                    .width(240.0)
                    .height(4.5 * ROW),
                )
            }),
            picked: Box::new(|| None),
            inner_scroll: None,
        },
        Collection {
            name: "ColumnView",
            node: "ColumnView",
            pitch: COLUMN_ROW,
            build: Box::new(move || {
                Box::new(
                    openapp_widgets::column_view(tree_model(), TreeCell::display)
                        .selection(cs.clone())
                        .width(420.0)
                        .height(4.5 * COLUMN_ROW),
                )
            }),
            picked: Box::new(move || column_sel.peek().anchor().map(|id| format!("node {id}"))),
            inner_scroll: Some(Box::new(|h, id| {
                let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
                let arena = rt.arena();
                let w = arena.get(id).expect("the column view is mounted");
                (w as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::ColumnView<MapTreeModel<u32, String>>>()
                    .expect("a ColumnView over the map model")
                    .column_scroll_for_test()
            })),
        },
        Collection {
            name: "SheetView",
            node: "SheetView",
            pitch: 20.0,
            build: Box::new(move || {
                Box::new(
                    openapp_widgets::SheetView::new(openapp_model::SparseGridModel::new())
                        .row_axis(openapp_grid::engine::AxisMetrics::new(40, 20.0))
                        .col_axis(openapp_grid::engine::AxisMetrics::new(4, 80.0))
                        .selection(ss.clone())
                        .width(360.0)
                        .height(22.0 + 4.5 * 20.0),
                )
            }),
            picked: Box::new(move || {
                let a = sheet_sel.peek().active();
                Some(format!("cell ({}, {})", a.row, a.col))
            }),
            inner_scroll: None,
        },
    ]
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=one rule for every collection: a press on a row half under the collection's own bottom edge moves no offset, and a second press at the same point picks the same row
#[test]
fn a_press_on_a_row_half_under_its_collections_edge_moves_no_offset() {
    on_main(|| {
        let mut failures = Vec::new();
        for c in roster() {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            install_default_text_model_registry_factory();
            let build = c.build;
            let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(build())));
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
            let id = ids(&h, c.node)[0];
            let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
            let bounds = rt.bounds_for_test_support().get(id).expect("laid out");
            let committed_body = rt
                .scroll_viewport_body_for_test(id, bounds)
                .unwrap_or(bounds);
            let body = rt
                .committed_rect_to_window_for_test(id, committed_body)
                .expect("the actual scroll body has a native projection");
            let rem = body.size.height % c.pitch;
            if !(rem > 4.0 && rem < c.pitch - 1.0) {
                failures.push(format!("{}: precondition — no row straddles the body's bottom edge (body {body:?}, pitch {})", c.name, c.pitch));
                continue;
            }
            let at = Point::new(body.origin.x + 30.0, body.origin.y + body.size.height - 3.0);
            let before = (offsets(&h), c.inner_scroll.as_ref().map(|f| f(&h, id)));
            h.mouse_down(at);
            h.mouse_up(at);
            h.tick();
            let first = (c.picked)();
            let after = (offsets(&h), c.inner_scroll.as_ref().map(|f| f(&h, id)));
            h.mouse_down(at);
            h.mouse_up(at);
            h.tick();
            let second = (c.picked)();
            let moved = before
                .0
                .iter()
                .zip(&after.0)
                .any(|((_, a), (_, b))| (a.x - b.x).abs() > 0.5 || (a.y - b.y).abs() > 0.5)
                || before
                    .1
                    .as_ref()
                    .zip(after.1.as_ref())
                    .is_some_and(|(a, b)| {
                        a.iter()
                            .zip(b.iter().chain(std::iter::repeat(&0.0)))
                            .any(|(x, y)| (x - y).abs() > 0.5)
                            || b.iter().skip(a.len()).any(|y| y.abs() > 0.5)
                    });
            if moved || first != second {
                failures.push(format!(
                    "{}: a press on the row half under its bottom edge moved {} (declared offsets {:?} → {:?}, inner {:?} → {:?}); \
                     picked {first:?} then {second:?}",
                    c.name,
                    if moved { "an offset" } else { "nothing" },
                    before.0.iter().map(|(_, o)| (o.x, o.y)).collect::<Vec<_>>(),
                    after.0.iter().map(|(_, o)| (o.x, o.y)).collect::<Vec<_>>(),
                    before.1,
                    after.1
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-121] roster:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=mechanism-witness; mechanism=the interaction a press-reveal loses: a focusable list half below an outer viewport's edge jumps by its hidden height on a press, and the second press of a double click lands on another row
#[test]
fn a_second_press_on_a_list_half_below_an_outer_edge_lands_on_the_same_row() {
    on_main(|| {
        let ctrl = ScrollController::new();
        let sel: Signal<Selection<String>> = Signal::new(Selection::default());
        let s = sel.clone();
        let mut h = mounted(&ctrl, move || {
            let list = openapp_widgets::list_view(
                std::rc::Rc::new(openapp_model::VecModel::from(
                    (0..40).map(|i| format!("row {i}")).collect::<Vec<_>>(),
                )),
                |s: &String, _| openapp_widgets::text(s.clone()),
            )
            .selection(s.clone(), |s: &String| s.clone())
            .row_height(24.0)
            .width(240.0)
            .height(160.0);
            Box::new(
                column()
                    .child(spacer_of(150.0))
                    .child(list)
                    .child(spacer_of(600.0)),
            )
        });
        let list = ids(&h, "ListView")[0];
        let lb = allocation(&h, list).unwrap();
        let _ = straddle(&h, lb, "list");
        let at = Point::new(lb.origin.x + 30.0, lb.origin.y + 12.0);
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let first = sel.peek().anchor().cloned();
        let moved = ctrl.offset_signal().peek();
        h.mouse_down(at);
        h.mouse_up(at);
        h.tick();
        let second = sel.peek().anchor().cloned();
        assert!(
            first.is_some() && first == second && moved.y.abs() < 0.5,
            "[w5-121] two presses at one point on the list half below the edge must pick one row and move nothing: \
             picked {first:?} then {second:?}, the outer offset after the first press {moved:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FOCUS-REVEAL × L8; kind=pin; mechanism=a popup list's hover over a row half under its edge scrolls nothing (Combobox highlights on hover; Dropdown and CommandPalette keep a separate hover row) — measured
#[test]
fn hovering_a_popup_row_half_under_its_edge_scrolls_nothing() {
    on_main(|| {
        let mut failures = Vec::new();
        // Combobox: 30 results, 10 shown; a half-row wheel leaves the last
        // visible row half under the bottom edge.
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = std::rc::Rc::clone(&slot);
        // Heat 3 / U5-1 b2: the connected solve's answer for a twin body.
        let size = openapp_widgets_testkit::solved_size(
            openapp_geo::BoxConstraints {
                min: Size {
                    width: 0.0,
                    height: 0.0,
                },
                max: Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || {
                openapp_widgets::ComboboxBody::new_for_test(
                    (0..30).map(|i| format!("Item {i}")).collect(),
                    10,
                )
            },
        );
        let mut h = openapp_widgets_testkit::mount_at(
            Size {
                width: 600.0,
                height: 800.0,
            },
            size,
            move || {
                let body = openapp_widgets::ComboboxBody::new_for_test(
                    (0..30).map(|i| format!("Item {i}")).collect(),
                    10,
                );
                *sink.borrow_mut() = Some(body.scroll_controller_for_test());
                body
            },
        );
        let scroll = slot.borrow_mut().take().expect("the body was built");
        let _ = openapp_widgets_testkit::wheel(&mut h, Point::new(100.0, 100.0), 0.0, 12.0);
        h.tick();
        let before = scroll.offset_signal().peek();
        h.mouse_move(Point::new(100.0, size.height - 4.0));
        h.tick();
        let after = scroll.offset_signal().peek();
        if (after.y - before.y).abs() > 0.5 {
            failures.push(format!("Combobox: hovering the row half under the bottom edge scrolled the list {before:?} → {after:?}"));
        }
        assert!(
            failures.is_empty(),
            "[w5-121] popups:\n{}",
            failures.join("\n")
        );
    });
}
