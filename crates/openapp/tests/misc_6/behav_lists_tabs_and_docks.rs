#![cfg(feature = "ui-testing")]
//! Everyday work in lists, trees, tabs, docks and paths, driven through the
//! public harness: a drag moves only the rows of the list it began in, a press
//! that slides off its button clicks nothing, the keys of a control in a pane
//! stay with that control, and what the pointer can reach the keyboard can too.
use std::{collections::HashSet, time::Duration};

use openapp::{
    prelude::*, space, testing::run, tree_grid, AxRole, ColumnSpec, ColumnWidth, MapTreeModel,
};
use openapp_platform::{headless::HeadlessHarness, input_recipe::KeyDown};

type Harness = HeadlessHarness<WidgetApp>;

/// Long enough for every animation an input starts to end.
const REST: Duration = Duration::from_millis(600);
const ROW: f32 = 40.0;

fn mount(body: impl Fn() -> Column + 'static) -> Harness {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let mut h = Harness::new(
        WidgetApp::new(move || WidgetApp::root(body())),
        Size {
            width: 900.0,
            height: 700.0,
        },
    );
    h.advance(REST);
    h
}

/// The box of the first published node named `name`.
fn bounds(h: &Harness, name: &str) -> Rect {
    h.ax_walk()
        .into_iter()
        .filter(|hit| hit.announced_label.as_deref() == Some(name))
        .find_map(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("nothing named {name:?}"))
}

fn centre(h: &Harness, name: &str) -> Point {
    let r = bounds(h, name);
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

fn drag(h: &mut Harness, from: Point, to: Point) {
    h.drag(from, to, 8);
    h.advance(REST);
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

fn songs(items: &Signal<Vec<String>>) -> ReorderableColumn<String> {
    reorderable_column(items.clone(), String::clone, |s: &String| text(s.clone()))
        .row_height(ROW)
        .width(200.0)
}

/// A root named `root` (id 0) over children 1 and 2; child 1 has child 3.
fn library(root: &str, first: &str, second: &str) -> MapTreeModel<u64, String> {
    let mut model = MapTreeModel::new(0, root.to_string());
    for (parent, id, name) in [(0, 1, first), (0, 2, second), (1, 3, "nested")] {
        model
            .insert_child(parent, id, name.to_string())
            .expect("a new id under a present parent");
    }
    model
}

fn library_tree(
    model: &MapTreeModel<u64, String>,
    open: &Signal<HashSet<u64>>,
) -> Tree<MapTreeModel<u64, String>> {
    tree(model.clone(), |name: &String| TreeCell::new(name.clone()))
        .expanded(open.clone())
        .reorderable()
        .row_height(ROW)
        .width(200.0)
}

// SEAM-TEST-TAXONOMY: cell=two-lists-of-one-type × L8; kind=mechanism-witness; mechanism=an own-drags-only drop target asks for the drag's source
#[test]
fn a_row_dragged_onto_another_list_moves_no_row_there() {
    run(|| {
        let left = Signal::new(names(&["Aria", "Bolero", "Canon"]));
        let right = Signal::new(names(&["Dirge", "Etude", "Fugue"]));
        let (l, r) = (left.clone(), right.clone());
        let mut h =
            mount(move || column().child(row().gap(20.0).child(songs(&l)).child(songs(&r))));

        let (from, to) = (centre(&h, "Aria"), centre(&h, "Fugue"));
        drag(&mut h, from, to);
        assert_eq!(right.peek(), names(&["Dirge", "Etude", "Fugue"]));
        assert_eq!(left.peek(), names(&["Aria", "Bolero", "Canon"]));

        // Each list still orders its own rows.
        let (from, to) = (centre(&h, "Dirge"), centre(&h, "Fugue"));
        drag(&mut h, from, to);
        assert_eq!(right.peek(), names(&["Etude", "Fugue", "Dirge"]));
    });
}

// SEAM-TEST-TAXONOMY: cell=two-trees-of-one-id-type × L8; kind=mechanism-witness; mechanism=an own-drags-only drop target asks for the drag's source
#[test]
fn a_node_dragged_onto_another_tree_moves_no_node_there() {
    run(|| {
        let (work, home) = (
            library("Work", "Plans", "Notes"),
            library("Home", "Photos", "Letters"),
        );
        let (a, b) = (work.clone(), home.clone());
        let open = Signal::new(HashSet::from([0u64]));
        let mut h = mount(move || {
            column().child(
                row()
                    .gap(20.0)
                    .child(library_tree(&a, &open))
                    .child(library_tree(&b, &open)),
            )
        });

        let below = |h: &Harness, name| {
            let r = bounds(h, name);
            Point::new(r.origin.x + 100.0, r.origin.y + ROW - 5.0)
        };
        let (from, to) = (centre(&h, "Plans"), below(&h, "Letters"));
        drag(&mut h, from, to);
        assert_eq!(
            (work.children(0), home.children(0)),
            (vec![1, 2], vec![1, 2])
        );

        let (from, to) = (centre(&h, "Photos"), below(&h, "Letters"));
        drag(&mut h, from, to);
        assert_eq!(home.children(0), [2, 1], "its own node still moves");
    });
}

// SEAM-TEST-TAXONOMY: cell=drag-from-no-row × L8; kind=mechanism-witness; mechanism=a drag source declines a press that took no row
#[test]
fn a_drag_that_began_on_no_row_moves_nothing() {
    run(|| {
        let model = library("Work", "Plans", "Notes");
        let open = Signal::new(HashSet::from([0u64]));
        let (m, o) = (model.clone(), open.clone());
        let mut h = mount(move || {
            column().child(
                library_tree(&m, &o)
                    .row_enabled(|name: &String| name != "Notes")
                    .height(400.0),
            )
        });
        let plans = bounds(&h, "Plans");
        let onto_plans = centre(&h, "Plans");
        let starts = [
            ("the space below the rows", Point::new(60.0, 300.0)),
            ("a disabled row", centre(&h, "Notes")),
            (
                "a disclosure triangle",
                Point::new(plans.origin.x + 20.0, plans.origin.y + ROW * 0.5),
            ),
        ];
        // Once with nothing pressed before, and once after a click on a row,
        // which must not be the row those drags pick up.
        for clicked in [false, true] {
            for (what, from) in starts {
                if clicked {
                    let root = centre(&h, "Plans");
                    h.click_at(root);
                }
                let to = if from.y < 250.0 {
                    Point::new(from.x + 40.0, from.y + 60.0)
                } else {
                    onto_plans
                };
                drag(&mut h, from, to);
                assert_eq!(
                    model.children(0),
                    [1, 2],
                    "{what}, clicked first: {clicked}"
                );
                open.set(HashSet::from([0u64]));
                h.advance(REST);
            }
        }

        let songs_in = Signal::new(names(&["Aria", "Bolero", "Canon"]));
        let s = songs_in.clone();
        let mut h = mount(move || column().child(songs(&s).height(400.0)));
        drag(&mut h, Point::new(60.0, 300.0), Point::new(60.0, 20.0));
        assert_eq!(songs_in.peek(), names(&["Aria", "Bolero", "Canon"]));
    });
}

// SEAM-TEST-TAXONOMY: cell=keyboard-after-shift-click × L8; kind=mechanism-witness; mechanism=tree and tree-grid keys start at Selection::current
#[test]
fn the_arrow_keys_go_on_from_the_row_a_shift_click_reached() {
    run(|| {
        let mut model = MapTreeModel::new(0u64, "Root".to_string());
        for id in 1..8 {
            model
                .insert_child(0, id, format!("Item {id}"))
                .expect("new");
            model
                .insert_child(id, 10 + id, format!("Part {id}"))
                .expect("new");
        }
        let multiple = || Signal::new(Selection::<u64>::new(SelectionMode::MultipleWithModifier));
        let selected = |s: &Signal<Selection<u64>>| s.peek().iter().collect::<Vec<_>>();

        let (picked, open) = (multiple(), Signal::new(HashSet::from([0u64])));
        let (m, p, o) = (model.clone(), picked.clone(), open.clone());
        let mut h = mount(move || {
            column().child(
                tree(m.clone(), |s: &String| TreeCell::new(s.clone()))
                    .expanded(o.clone())
                    .selection(p.clone())
                    .row_height(ROW)
                    .width(200.0),
            )
        });
        let (first, last) = (centre(&h, "Item 2"), centre(&h, "Item 5"));
        h.click_at(first);
        h.click_with(last, Modifiers::SHIFT);
        assert_eq!(selected(&picked), [2, 3, 4, 5]);
        h.press_key(Key::ArrowDown);
        assert_eq!(selected(&picked), [6]);

        let (picked, open) = (multiple(), Signal::new(HashSet::from([0u64])));
        let (p, o) = (picked.clone(), open.clone());
        let mut h = mount(move || {
            let columns = vec![ColumnSpec::new(0, "Name", ColumnWidth::Fixed(200.0))];
            let grid = tree_grid(model.clone(), columns, 0, |_, _, item: Option<&String>| {
                text(item.cloned().unwrap_or_default())
            })
            .expect("the tree column is declared");
            column().child(
                grid.expanded(o.clone())
                    .node_selection(p.clone())
                    .width(300.0)
                    .height(500.0),
            )
        });
        let (first, last) = (centre(&h, "Item 2"), centre(&h, "Item 4"));
        h.click_at(first);
        h.click_with(last, Modifiers::SHIFT);
        h.press_key(Key::ArrowRight);
        assert_eq!(open.peek(), HashSet::from([0, 4]), "the last row opens");
    });
}

// SEAM-TEST-TAXONOMY: cell=dock-rearrange × L8; kind=mechanism-witness; mechanism=DockLayout::remove_panel empties a bare leaf and drops the slots it emptied
#[test]
fn a_dock_shows_each_panel_once_and_leaves_no_empty_slot() {
    const FILES: DockPanelId = DockPanelId::named("files");
    const EDITOR: DockPanelId = DockPanelId::named("editor");
    const OUTPUT: DockPanelId = DockPanelId::named("output");
    run(|| {
        let area = space::Rect::new(0.0, 0.0, 100.0, 100.0);
        let corner = space::Rect::new(0.0, 0.0, 10.0, 10.0);
        let placed = |layout: &DockLayout| {
            let mut out = Vec::new();
            layout.carve_regions(area, &mut out);
            out.sort_by_key(|(panel, _)| [FILES, EDITOR, OUTPUT].iter().position(|p| p == panel));
            out
        };
        let even = |panels: Vec<DockLayout>| {
            DockLayout::horizontal(panels.into_iter().map(|p| DockNode::new(p, 1.0)).collect())
        };

        // Float one of two panels, then drop the other onto it.
        let mut layout = even(vec![DockLayout::leaf(FILES), DockLayout::leaf(EDITOR)]);
        layout.float_panel(EDITOR, corner);
        layout.move_panel(FILES, EDITOR);
        assert_eq!(placed(&layout), [(FILES, area), (EDITOR, corner)]);

        let mut layout = DockLayout::leaf(FILES);
        layout.float_panel(FILES, corner);
        assert_eq!(placed(&layout), [(FILES, corner)], "a dock's only panel");

        // The last tab of a slot, and the last panel of a nested split.
        let half = |x| space::Rect::new(x, 0.0, 50.0, 100.0);
        for slot in [
            DockLayout::tabbed(vec![FILES], Signal::new(0usize)),
            DockLayout::vertical(vec![DockNode::new(DockLayout::leaf(FILES), 1.0)]),
        ] {
            let mut layout = even(vec![slot, DockLayout::leaf(EDITOR)]);
            layout.move_panel(FILES, EDITOR);
            assert_eq!(placed(&layout), [(FILES, half(50.0)), (EDITOR, half(0.0))]);
        }
    });
}

/// Press at `from`, slide to `to` and release there.
fn slide(h: &mut Harness, from: Point, to: Point) {
    drag(h, from, to);
}

/// A counter and a listener that adds to it.
fn counter() -> (Signal<u32>, impl Fn() + Clone + 'static) {
    let count = Signal::new(0);
    let n = count.clone();
    (count, move || n.update(|n| *n += 1))
}

// SEAM-TEST-TAXONOMY: cell=slid-press × L8; kind=mechanism-witness; mechanism=avatar, chip and tab bar compare the button pressed with the button released
#[test]
fn a_press_that_slides_to_another_button_clicks_neither() {
    run(|| {
        let (opened, open) = counter();
        let mut h = mount(move || {
            let face = avatar("Ann Lee");
            let open = open.clone();
            face.clicked().listen(move |_| open());
            column().child(row().child(face)).child(spacer())
        });
        let face = centre(&h, "Ann Lee");
        slide(&mut h, face, Point::new(600.0, 500.0));
        assert_eq!(opened.peek(), 0, "released away from the avatar");
        h.click_at(face);
        assert_eq!(opened.peek(), 1);

        let ((picked, pick), (removed, remove)) = (counter(), counter());
        let mut h = mount(move || {
            let filter = chip("Filter by owner").removable(true);
            let (pick, remove) = (pick.clone(), remove.clone());
            filter.clicked().listen(move |_| pick());
            filter.removed().listen(move |_| remove());
            column().child(row().child(filter)).child(spacer())
        });
        let body = centre(&h, "Filter by owner");
        let r = bounds(&h, "Filter by owner");
        let cross = Point::new(r.origin.x + r.size.width - 12.0, body.y);
        slide(&mut h, body, cross);
        slide(&mut h, cross, body);
        assert_eq!((picked.peek(), removed.peek()), (0, 0));
        h.click_at(body);
        h.click_at(cross);
        assert_eq!((picked.peek(), removed.peek()), (1, 1));

        let (tab, closed) = (Signal::new(2u32), Signal::new(Vec::<u32>::new()));
        let (t, c) = (tab.clone(), closed.clone());
        let mut h = mount(move || {
            let tabs = tab_panel(t.clone())
                .closable(true)
                .tab(1, "Alpha", text("First"))
                .tab(2, "Beta", text("Second"));
            let c = c.clone();
            tabs.closed()
                .listen(move |v: &u32| c.update(|all| all.push(*v)));
            column().child(tabs.width(500.0).height(300.0))
        });
        let r = bounds(&h, "Alpha");
        let label = Point::new(r.origin.x + 14.0, r.origin.y + r.size.height * 0.5);
        let cross = Point::new(r.origin.x + r.size.width - 22.0, label.y);
        slide(&mut h, label, cross);
        assert_eq!(
            (tab.peek(), closed.peek()),
            (1, vec![]),
            "a tab is one target"
        );
        slide(&mut h, cross, label);
        assert!(closed.peek().is_empty());
        h.click_at(cross);
        assert_eq!(closed.peek(), [1]);
    });
}

// SEAM-TEST-TAXONOMY: cell=keys-in-a-pane × L8; kind=mechanism-witness; mechanism=tab panel and splitter act on keys aimed at them, not on bubbled ones
#[test]
fn an_arrow_in_a_pane_switches_no_tab_and_moves_no_divider() {
    run(|| {
        let tab = Signal::new(1u32);
        let t = tab.clone();
        let mut h = mount(move || {
            let tabs =
                tab_panel(t.clone())
                    .tab(1, "Alpha", button("Save"))
                    .tab(2, "Beta", button("Send"));
            column().child(tabs.width(500.0).height(300.0))
        });
        assert!(h.ax_focus("Save"));
        h.press_key(Key::ArrowRight);
        assert_eq!(tab.peek(), 1);
        let bar = centre(&h, "Alpha");
        h.click_at(bar);
        h.press_key(Key::ArrowRight);
        assert_eq!(tab.peek(), 2, "the bar's own arrows still switch");

        let sizes = Signal::new(vec![1.0f32, 1.0]);
        let s = sizes.clone();
        let mut h = mount(move || {
            let pane = |name: &'static str| column().child(button(name));
            column().child(
                splitter(vec![pane("Left"), pane("Right")])
                    .sizes(s.clone())
                    .width(600.0)
                    .height(300.0),
            )
        });
        assert!(h.ax_focus("Left"));
        h.press_key(Key::ArrowRight);
        h.press_key(Key::PageUp);
        assert_eq!(sizes.peek(), [1.0, 1.0]);
        let seam = Point::new(300.0, 150.0);
        h.click_at(seam);
        h.press_key(Key::ArrowRight);
        assert!(
            sizes.peek()[0] > sizes.peek()[1],
            "the divider's own arrows"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=held-key × L8; kind=mechanism-witness; mechanism=DisclosureGroup ignores the key repeats its header lets through
#[test]
fn a_held_space_opens_a_disclosure_group_once() {
    run(|| {
        let open = Signal::new(false);
        let o = open.clone();
        let mut h =
            mount(move || column().child(disclosure_group("More", o.clone()).body(text("Inside"))));
        h.press_key(Key::Tab);
        for repeat in [false, true, true, true] {
            let event = KeyDown {
                repeat,
                ..KeyDown::new(Key::Space)
            };
            h.dispatch_event(&event.build());
            assert!(open.peek(), "repeat: {repeat}");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=hidden-path-segments × L8; kind=mechanism-witness; mechanism=the ellipsis list takes focus, moves a highlight and publishes its rows
#[test]
fn the_hidden_segments_of_a_path_open_from_the_keyboard() {
    run(|| {
        let path = Signal::new(names(&["Home", "Projects", "Guide", "Chapters", "Seven"]));
        let picked = Signal::new(Vec::new());
        let p = picked.clone();
        let mut h = mount(move || {
            let crumbs = breadcrumb(path.clone(), String::clone).accessibility_label("Path");
            let p = p.clone();
            crumbs
                .clicked()
                .listen(move |hit: &(usize, String)| p.update(|all| all.push(hit.clone())));
            column().child(crumbs)
        });
        h.press_key(Key::Tab);
        h.press_key(Key::ArrowRight);
        h.press_key(Key::Enter);
        h.advance(REST);
        assert!(h.has_open_popup());
        let listed: Vec<_> = h
            .ax_walk()
            .into_iter()
            .filter(|hit| hit.node.role == AxRole::ListBoxOption)
            .filter_map(|hit| hit.announced_label)
            .collect();
        assert_eq!(listed, ["Projects", "Guide"]);

        h.press_key(Key::ArrowDown);
        h.press_key(Key::ArrowDown);
        h.press_key(Key::Enter);
        h.advance(REST);
        assert_eq!(picked.peek(), [(2, "Guide".to_string())]);
        assert!(!h.has_open_popup());
    });
}
