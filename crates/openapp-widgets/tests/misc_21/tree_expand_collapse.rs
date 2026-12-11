//! P4.10 PLAN §8.5 test #23 — Tree<N> expand/collapse + lazy-load +
//! Signal-recompute-count + V-22 painted-pixel ship-gates.
//!
//! Per `docs/build/phase4/p4-10-tree-widget.md` § Sub-deliverable F + G.
//! This file is the load-bearing acceptance test for P4.10. It
//! exercises:
//!
//! 1. **Expand/collapse semantics** — root collapsed shows 1 row;
//!    expanding root shows root + children; expanding a child shows
//!    root + children + grandchildren; collapsing root returns to 1
//!    row.
//! 2. **Signal-recompute count** — exactly one `signal::set` event
//!    per expand operation (lazy-load load-bearing proof per
//!    Binding-contract #5).
//! 3. **Lazy-load contract** — `BasicTreeModel::children(id)` is
//!    called ONLY for nodes present in `expanded_ids`.
//! 4. **V-22 painted-pixel goldens (3 states)** — collapsed / partial-
//!    expanded / fully-expanded. Each asserts non-uniform-color
//!    pixels in the expected tree-row regions.
//!
//! All test bodies route through [`common::on_main`] because
//! `openapp-signals` is single-thread-affine.

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use openapp_widget::WidgetArena;
use openapp_widgets::Tree;

use common::on_main;

// ─────────────────────────────────────────────────────────────────────────
// MockTreeModel — deterministic 3-level fixture (per Sub-deliverable F)
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct MockNode {
    label: String,
    expandable: bool,
}
impl MockNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for MockNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// 10-node fixture: 1 root, 3 children, 2 grandchildren each.
///
/// ```text
/// 0 Root
/// ├ 1 ChildA
/// │  ├ 2 GrandA1
/// │  └ 3 GrandA2
/// ├ 4 ChildB
/// │  ├ 5 GrandB1
/// │  └ 6 GrandB2
/// └ 7 ChildC
///    ├ 8 GrandC1
///    └ 9 GrandC2
/// ```
struct CountedModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<MockNode>,
    children_calls: Rc<RefCell<Vec<u32>>>,
}
impl CountedModel {
    fn new() -> (Self, Rc<RefCell<Vec<u32>>>) {
        let nodes = vec![
            MockNode {
                label: "Root".into(),
                expandable: true,
            },
            MockNode {
                label: "ChildA".into(),
                expandable: true,
            },
            MockNode {
                label: "GrandA1".into(),
                expandable: false,
            },
            MockNode {
                label: "GrandA2".into(),
                expandable: false,
            },
            MockNode {
                label: "ChildB".into(),
                expandable: true,
            },
            MockNode {
                label: "GrandB1".into(),
                expandable: false,
            },
            MockNode {
                label: "GrandB2".into(),
                expandable: false,
            },
            MockNode {
                label: "ChildC".into(),
                expandable: true,
            },
            MockNode {
                label: "GrandC1".into(),
                expandable: false,
            },
            MockNode {
                label: "GrandC2".into(),
                expandable: false,
            },
        ];
        let counter: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(vec![0; 10]));
        (
            Self {
                notifier: Default::default(),
                nodes,
                children_calls: counter.clone(),
            },
            counter,
        )
    }
}
impl openapp_model::TreeNavigation for CountedModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense({
            self.children_calls.borrow_mut()[id as usize] += 1;
            match id {
                0 => vec![1, 4, 7],
                1 => vec![2, 3],
                4 => vec![5, 6],
                7 => vec![8, 9],
                _ => vec![],
            }
        })
    }
}

impl openapp_model::ModelPublisher for CountedModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for CountedModel {
    type Item = MockNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        // Its OWN O(1) parent (card w6-07a): this fixture counts its child
        // loads, so a search through `children` would inflate the lazy-load
        // witness it exists for.
        match id {
            1 | 4 | 7 => Some(0),
            2 | 3 => Some(1),
            5 | 6 => Some(4),
            8 | 9 => Some(7),
            _ => None,
        }
    }

    fn item_untracked(&self, id: u32) -> Option<MockNode> {
        let node: &MockNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &MockNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 300;
const TREE_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

fn render_tree(t: &Tree<CountedModel>) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &openapp_paint::Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    openapp_widgets_testkit::paint_node(&mut ctx, t, TREE_BOUNDS);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    (buf[2], buf[1], buf[0], buf[3])
}

fn pixel_is_non_white(p: (u8, u8, u8, u8)) -> bool {
    !(p.0 > 240 && p.1 > 240 && p.2 > 240)
}

fn count_non_white_in_rect(
    surface: &mut skia_safe::Surface,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> u32 {
    let mut count = 0u32;
    for yy in y..(y + h) {
        for xx in x..(x + w) {
            let p = read_pixel(surface, xx, yy);
            if pixel_is_non_white(p) {
                count += 1;
            }
        }
    }
    count
}

// ─────────────────────────────────────────────────────────────────────────
// Test 1: expand/collapse — visible-row count
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree.expand → expanded_ids.update → walk_visible row count grows; PLAN §8.5 #23
#[test]
fn tree_expand_collapse_changes_visible_row_count() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);

        let mut rows = Vec::new();
        t.walk_visible(|_d, id| rows.push(id));
        assert_eq!(rows, vec![0], "initial: only root visible");

        t.expand(0);
        let mut rows = Vec::new();
        t.walk_visible(|_d, id| rows.push(id));
        assert_eq!(
            rows,
            vec![0, 1, 4, 7],
            "after expand(root): root + 3 children"
        );

        t.expand(1);
        let mut rows = Vec::new();
        t.walk_visible(|_d, id| rows.push(id));
        assert_eq!(
            rows,
            vec![0, 1, 2, 3, 4, 7],
            "after expand(ChildA): root + ChildA(+grandkids) + ChildB + ChildC"
        );

        t.collapse(0);
        let mut rows = Vec::new();
        t.walk_visible(|_d, id| rows.push(id));
        assert_eq!(rows, vec![0], "after collapse(root): only root visible");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=expand triggers exactly one signal::set event on expanded_ids per Binding-contract #5 — PLAN §8.5 #23 lazy-load load-bearing proof
#[test]
fn tree_expand_emits_exactly_one_signal_set_per_operation() {
    on_main(|| {
        use openapp_trace::TestSubscriber;
        let installed = TestSubscriber::install();
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);
        let baseline = installed.subscriber().count_events_named("signal::set");

        t.expand(0);
        let after_expand = installed.subscriber().count_events_named("signal::set");
        assert_eq!(
            after_expand - baseline,
            1,
            "expand(0) should emit exactly 1 signal::set; got delta={}",
            after_expand - baseline,
        );

        t.collapse(0);
        let after_collapse = installed.subscriber().count_events_named("signal::set");
        assert_eq!(
            after_collapse - after_expand,
            1,
            "collapse(0) should emit exactly 1 signal::set; got delta={}",
            after_collapse - after_expand,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Lazy-load — children() call counter strictly grows under expansion only; Tree<N> does not pre-walk per Binding-contract #5
#[test]
fn tree_lazy_load_call_counter_grows_with_expand_only() {
    on_main(|| {
        let (model, counter) = CountedModel::new();
        let t = Tree::new(model, openapp_widgets::TreeCell::display);

        // Walk #1: root collapsed → children() NEVER called.
        let _ = t.walk_visible(|_, _| {});
        {
            let c = counter.borrow();
            assert!(
                c.iter().all(|x| *x == 0),
                "before any expand, children() must not have fired; got {c:?}"
            );
        }

        // Expand root → walk #2 → children(root) called exactly once.
        t.expand(0);
        let _ = t.walk_visible(|_, _| {});
        {
            let c = counter.borrow();
            assert_eq!(
                c[0], 1,
                "after expand(0), children(0) called once; got {c:?}"
            );
            assert!(
                c[1..].iter().all(|x| *x == 0),
                "non-expanded subtrees must NOT have queried children; got {c:?}"
            );
        }

        // Expand ChildA → walk #3 → children(0) AND children(1) called.
        t.expand(1);
        let _ = t.walk_visible(|_, _| {});
        {
            let c = counter.borrow();
            assert_eq!(c[0], 2, "after expand(1), children(0) called total 2x");
            assert_eq!(c[1], 1, "children(1) called once");
            assert_eq!(c[4], 0, "ChildB.children() never queried; got {c:?}");
            assert_eq!(c[7], 0, "ChildC.children() never queried; got {c:?}");
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────
// V-22 painted-pixel ship-gates — three states (Sub-deliverable F)
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=paint-pixel-witness; mechanism=V-22 collapsed-state painted-pixel — only root row paints non-white pixels
#[test]
fn v22_tree_fully_collapsed_paints_only_root_row() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);
        let mut surface = render_tree(&t);

        let row_h = openapp_widgets_testkit::stock_small_row() as i32;
        let row0_painted = count_non_white_in_rect(&mut surface, 0, 0, 120, row_h);
        assert!(
            row0_painted > 0,
            "collapsed-state: root row must paint glyph + label; got 0 non-white pixels"
        );

        let row1_painted = count_non_white_in_rect(&mut surface, 0, row_h, 120, row_h);
        assert_eq!(
            row1_painted, 0,
            "collapsed-state: row 1 must NOT render any pixels (only root visible); got {row1_painted} non-white pixels"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=paint-pixel-witness; mechanism=V-22 partial-expanded — root + 3 children visible; grandchildren NOT painted
#[test]
fn v22_tree_partial_expanded_paints_root_plus_three_children() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);
        t.expand(0);
        let mut surface = render_tree(&t);

        let row_h = openapp_widgets_testkit::stock_small_row() as i32;

        for row_idx in 0..4 {
            let row_y = row_idx * row_h;
            let painted = count_non_white_in_rect(&mut surface, 0, row_y, 240, row_h);
            assert!(
                painted > 0,
                "partial-expanded: row {row_idx} (y={row_y}..{}) must render label; got 0 non-white pixels",
                row_y + row_h
            );
        }

        let row4_y = 4 * row_h;
        let row4_painted = count_non_white_in_rect(&mut surface, 0, row4_y, 240, row_h);
        assert_eq!(
            row4_painted, 0,
            "partial-expanded: row 4 must NOT render any pixels (grandchildren not expanded); got {row4_painted} non-white pixels"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=paint-pixel-witness; mechanism=V-22 fully-expanded — all 10 nodes visible; grandchildren paint with deeper indent
#[test]
fn v22_tree_fully_expanded_paints_all_ten_rows() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);
        t.expand(0);
        t.expand(1);
        t.expand(4);
        t.expand(7);
        let mut surface = render_tree(&t);

        let row_h = openapp_widgets_testkit::stock_small_row() as i32;
        for row_idx in 0..10 {
            let row_y = row_idx * row_h;
            let painted = count_non_white_in_rect(&mut surface, 0, row_y, 240, row_h);
            assert!(
                painted > 0,
                "fully-expanded: row {row_idx} (y={row_y}..{}) must render label; got 0 non-white pixels",
                row_y + row_h
            );
        }

        // Indent cascade — grandchild at depth 2 (indent 36). Leftmost
        // 8 px column on a grandchild row must be white.
        let granda1_left = read_pixel(&mut surface, 4, 2 * row_h + row_h / 2);
        assert!(
            !pixel_is_non_white(granda1_left),
            "fully-expanded: GrandA1 row leftmost px (x=4) should be white (indented past 36 px); got {granda1_left:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=signal-driven re-render — Tree paint body reads expanded_ids on each call; expand → next paint reflects new row count
#[test]
fn tree_paint_reflects_expanded_ids_change_between_frames() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);

        let mut surface_collapsed = render_tree(&t);
        let row_h = openapp_widgets_testkit::stock_small_row() as i32;
        let row1_collapsed = count_non_white_in_rect(&mut surface_collapsed, 0, row_h, 120, row_h);
        assert_eq!(
            row1_collapsed, 0,
            "frame 1 (collapsed): row 1 must be empty"
        );

        t.expand(0);

        let mut surface_expanded = render_tree(&t);
        let row1_expanded = count_non_white_in_rect(&mut surface_expanded, 0, row_h, 120, row_h);
        assert!(
            row1_expanded > 0,
            "frame 2 (after expand): row 1 must paint child label; got {row1_expanded} non-white pixels"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree intrinsic visible row count grows in lockstep with expanded_ids
#[test]
fn tree_visible_row_count_grows_with_expansion() {
    on_main(|| {
        let (m, _counter) = CountedModel::new();
        let t = Tree::new(m, openapp_widgets::TreeCell::display);

        let mut rows = 0usize;
        t.walk_visible(|_, _| rows += 1);
        assert_eq!(rows, 1, "collapsed: 1 visible row");

        t.expand(0);
        let mut rows = 0usize;
        t.walk_visible(|_, _| rows += 1);
        assert_eq!(rows, 4, "expanded root: 4 visible rows");

        t.expand(1);
        t.expand(4);
        t.expand(7);
        let mut rows = 0usize;
        t.walk_visible(|_, _| rows += 1);
        assert_eq!(rows, 10, "fully expanded: 10 visible rows");
    });
}
