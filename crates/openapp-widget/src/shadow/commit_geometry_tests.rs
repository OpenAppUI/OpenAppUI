//! Independent commit-geometry contract fixtures. Expected rectangles are literal sums of
//! the declarations below, never copied from either geometry walk. Malformed
//! attachment metadata is sent ONLY to the checker, never the live collector.

use super::ShadowTree;
use crate::root_geometry::PopupBounds;
use crate::runtime::tests_support::on_main;
use crate::{Renderable, Widget, WidgetArena};
use openapp_geo::space::{Committed, Popup};
use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<Popup>;
type Rect = openapp_geo::space::Rect<Popup>;
use openapp_signals::SignalScope;
use std::collections::{HashMap, HashSet};

struct GeometryLeaf;

impl Renderable for GeometryLeaf {
    fn paint(&self, _: &mut crate::PaintCtx<'_>, _: openapp_geo::space::Rect<Committed>) {}
}

impl Widget for GeometryLeaf {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
}

#[derive(Clone, Copy)]
struct Node {
    id: WidgetId,
    taffy: taffy::NodeId,
}

struct Fixture {
    shadow: ShadowTree,
    arena: WidgetArena,
}

fn on_worker(test: impl FnOnce() + Send + 'static) {
    on_main(move || SignalScope::new().run(test));
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        origin: Point::new(x, y),
        size: Size { width, height },
    }
}

fn declaration(x: f32, y: f32, width: f32, height: f32) -> taffy::Style {
    taffy::Style {
        position: taffy::Position::Absolute,
        inset: taffy::Rect {
            left: taffy::LengthPercentageAuto::length(x),
            top: taffy::LengthPercentageAuto::length(y),
            right: taffy::LengthPercentageAuto::auto(),
            bottom: taffy::LengthPercentageAuto::auto(),
        },
        size: taffy::Size {
            width: taffy::Dimension::length(width),
            height: taffy::Dimension::length(height),
        },
        ..Default::default()
    }
}

fn literal(entries: &[(WidgetId, Rect)]) -> HashMap<WidgetId, Rect> {
    let out: HashMap<_, _> = entries.iter().copied().collect();
    assert_eq!(
        out.len(),
        entries.len(),
        "duplicate key in independent fixture"
    );
    out
}

fn previous(entries: &[(WidgetId, Rect)]) -> PopupBounds {
    let mut out = PopupBounds::new();
    for &(id, bounds) in entries {
        assert!(out.insert(id, bounds).is_none());
    }
    out
}

fn independent_bits(value: Rect) -> [u32; 4] {
    [
        value.origin.x.to_bits(),
        value.origin.y.to_bits(),
        value.size.width.to_bits(),
        value.size.height.to_bits(),
    ]
}

fn assert_exact_map(actual: &HashMap<WidgetId, Rect>, expected: &HashMap<WidgetId, Rect>) {
    let mut actual_keys: Vec<_> = actual.keys().map(|id| id.raw().get()).collect();
    let mut expected_keys: Vec<_> = expected.keys().map(|id| id.raw().get()).collect();
    actual_keys.sort_unstable();
    expected_keys.sort_unstable();
    assert_eq!(actual_keys, expected_keys, "complete geometry key set");
    for (id, bounds) in expected {
        assert_eq!(
            independent_bits(actual[id]),
            independent_bits(*bounds),
            "literal declaration for WidgetId {}",
            id.raw().get()
        );
    }
}

impl Fixture {
    fn new() -> Self {
        Self {
            shadow: ShadowTree::new(),
            arena: WidgetArena::new(),
        }
    }

    fn arena_id(&mut self) -> WidgetId {
        self.arena.insert_dyn(Box::new(GeometryLeaf)).0
    }

    fn node(&mut self, style: taffy::Style, children: &[Node]) -> Node {
        let id = self.arena_id();
        let ids: Vec<_> = children.iter().map(|node| node.taffy).collect();
        let taffy = self.shadow.tree.new_with_children(style, &ids).unwrap();
        assert!(self.shadow.nodes.insert(id, taffy).is_none());
        Node { id, taffy }
    }

    fn solve(&mut self, root: taffy::NodeId) {
        self.shadow
            .tree
            .compute_layout(
                root,
                taffy::Size {
                    width: taffy::AvailableSpace::Definite(240.0),
                    height: taffy::AvailableSpace::Definite(200.0),
                },
            )
            .unwrap();
        self.arena.clear_all_dirty_bits();
    }

    fn root(&mut self, root: Node) {
        self.shadow.root_widget = Some(root.id);
        self.solve(root.taffy);
    }

    fn accepts(&self, candidate: &HashMap<WidgetId, Rect>, prev: &PopupBounds) {
        if !self.shadow.scroll_content_roots.is_empty() {
            self.owned()
                .unwrap()
                .evaluate(candidate, prev, false)
                .expect("valid owned forest rejected");
            return;
        }
        let diagnostic = self
            .shadow
            .validate_commit_geometry(candidate, prev)
            .err()
            .map(|error| error.to_string());
        assert!(
            diagnostic.is_none(),
            "valid independent geometry rejected: {diagnostic:?}"
        );
    }

    fn accepts_and_collects(&self, expected: &HashMap<WidgetId, Rect>, prev: &PopupBounds) {
        if !self.shadow.scroll_content_roots.is_empty() {
            let (actual, _, _) = self
                .owned()
                .unwrap()
                .evaluate(expected, prev, true)
                .expect("valid owned forest rejected");
            assert_exact_map(&actual, expected);
            return;
        }
        self.accepts(expected, prev);
        let actual = self.shadow.absolute_rects_pruned(prev, &self.arena).out;
        assert_exact_map(&actual, expected);
    }

    fn rejects_widget(
        &self,
        candidate: &HashMap<WidgetId, Rect>,
        prev: &PopupBounds,
        id: WidgetId,
    ) {
        let diagnostic = self
            .shadow
            .validate_commit_geometry(candidate, prev)
            .expect_err("geometry corruption was silently accepted")
            .to_string();
        let token = format!("WidgetId {} ", id.raw().get());
        assert!(
            diagnostic.contains(&token),
            "wrong affected widget: {diagnostic}"
        );
    }

    fn invalid(&self, candidate: &HashMap<WidgetId, Rect>) {
        if !self.shadow.scroll_content_roots.is_empty() {
            let error = self
                .owned()
                .and_then(|forest| forest.evaluate(candidate, &PopupBounds::new(), false))
                .expect_err("malformed owned forest accepted");
            assert!(
                error.contains("InvalidInput"),
                "wrong ownership diagnostic: {error}"
            );
            return;
        }
        let diagnostic = self
            .shadow
            .validate_commit_geometry(candidate, &PopupBounds::new())
            .expect_err("malformed geometry input was silently accepted")
            .to_string();
        assert!(
            diagnostic.contains("InvalidInput"),
            "malformed input must be diagnosed before comparing rectangles: {diagnostic}"
        );
    }
}

fn ordinary() -> (Fixture, Vec<(WidgetId, Rect)>) {
    let mut f = Fixture::new();
    let b = f.node(declaration(5.0, 7.0, 23.0, 17.0), &[]);
    let a = f.node(declaration(11.0, 13.0, 80.0, 60.0), &[b]);
    let c = f.node(declaration(101.0, 19.0, 31.0, 21.0), &[]);
    let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[a, c]);
    f.root(r);
    (
        f,
        vec![
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (a.id, rect(11.0, 13.0, 80.0, 60.0)),
            (b.id, rect(16.0, 20.0, 23.0, 17.0)),
            (c.id, rect(101.0, 19.0, 31.0, 21.0)),
        ],
    )
}

#[test]
fn literal_ordinary_tree_has_exact_keys_and_bits() {
    on_worker(|| {
        let (f, entries) = ordinary();
        let expected = literal(&entries);
        f.accepts_and_collects(&expected, &PopupBounds::new());
    });
}

#[test]
fn each_missing_extra_and_one_ulp_field_is_rejected() {
    on_worker(|| {
        let (mut f, entries) = ordinary();
        let expected = literal(&entries);
        let prev = PopupBounds::new();
        for &(id, bounds) in &entries {
            let mut missing = expected.clone();
            missing.remove(&id);
            f.rejects_widget(&missing, &prev, id);
            for field in 0..4 {
                let mut value = bounds;
                let target = match field {
                    0 => &mut value.origin.x,
                    1 => &mut value.origin.y,
                    2 => &mut value.size.width,
                    _ => &mut value.size.height,
                };
                *target = f32::from_bits(target.to_bits() + 1);
                let mut corrupt = expected.clone();
                corrupt.insert(id, value);
                f.rejects_widget(&corrupt, &prev, id);
            }
        }
        let extra = f.arena_id();
        let mut invented = expected.clone();
        invented.insert(extra, rect(0.0, 0.0, 1.0, 1.0));
        f.rejects_widget(&invented, &prev, extra);
        let mut signed_zero = expected;
        let root = entries[0].0;
        signed_zero.get_mut(&root).unwrap().origin.x = -0.0;
        f.rejects_widget(&signed_zero, &prev, root);
    });
}

#[test]
fn bit_equality_distinguishes_signed_zero_and_nan_payloads() {
    let plus = rect(0.0, 1.0, 2.0, 3.0);
    let mut minus = plus;
    minus.origin.x = -0.0;
    assert!(!super::rect_bits_eq(plus, minus));
    let mut nan = plus;
    nan.origin.y = f32::from_bits(0x7fc0_0042);
    assert!(super::rect_bits_eq(nan, nan));
    let mut other_nan = nan;
    other_nan.origin.y = f32::from_bits(0x7fc0_0043);
    assert!(!super::rect_bits_eq(nan, other_nan));
}

fn scroll_chain(three: bool) -> (Fixture, HashMap<WidgetId, Rect>) {
    let mut f = Fixture::new();
    let v0 = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
    let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[v0]);
    let v1 = f.node(declaration(5.0, 17.0, 60.0, 40.0), &[]);
    let c0 = f.node(declaration(0.0, 0.0, 100.0, 160.0), &[v1]);
    let child = f.node(
        declaration(
            3.0,
            7.0,
            if three { 40.0 } else { 23.0 },
            if three { 30.0 } else { 19.0 },
        ),
        &[],
    );
    let c1 = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[child]);
    f.root(r);
    f.solve(c0.taffy);
    f.solve(c1.taffy);
    f.shadow.scroll_content_roots = vec![(v0.id, c0.id, false), (v1.id, c1.id, false)];
    let mut entries = vec![
        (r.id, rect(0.0, 0.0, 200.0, 160.0)),
        (v0.id, rect(11.0, 13.0, 100.0, 70.0)),
        (c0.id, rect(11.0, 13.0, 100.0, 160.0)),
        (v1.id, rect(16.0, 30.0, 60.0, 40.0)),
        (c1.id, rect(16.0, 30.0, 60.0, 90.0)),
        (
            child.id,
            rect(
                19.0,
                37.0,
                if three { 40.0 } else { 23.0 },
                if three { 30.0 } else { 19.0 },
            ),
        ),
    ];
    if three {
        let leaf = f.node(declaration(2.0, 4.0, 17.0, 11.0), &[]);
        let c2 = f.node(declaration(0.0, 0.0, 40.0, 70.0), &[leaf]);
        f.solve(c2.taffy);
        f.shadow.scroll_content_roots.push((child.id, c2.id, false));
        entries.extend([
            (c2.id, rect(19.0, 37.0, 40.0, 70.0)),
            (leaf.id, rect(21.0, 41.0, 17.0, 11.0)),
        ]);
    }
    (f, literal(&entries))
}

fn scroll_record_multiset(f: &Fixture) -> Vec<(u64, u64, bool)> {
    let mut records: Vec<_> = f
        .shadow
        .scroll_content_roots
        .iter()
        .map(|(owner, content, horizontal)| (owner.raw().get(), content.raw().get(), *horizontal))
        .collect();
    records.sort_unstable();
    records
}

#[test]
fn reversed_two_scroll_roots_accept_the_same_literal_map() {
    on_worker(|| {
        let (mut f, expected) = scroll_chain(false);
        let records = scroll_record_multiset(&f);
        f.accepts_and_collects(&expected, &PopupBounds::new());
        f.shadow.scroll_content_roots.reverse();
        assert_eq!(scroll_record_multiset(&f), records);
        f.accepts_and_collects(&expected, &PopupBounds::new());
    });
}

#[test]
fn all_three_scroll_root_permutations_accept_the_same_literal_map() {
    on_worker(|| {
        let (mut f, expected) = scroll_chain(true);
        let original = f.shadow.scroll_content_roots.clone();
        let records = scroll_record_multiset(&f);
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            f.shadow.scroll_content_roots = order.map(|i| original[i]).to_vec();
            assert_eq!(scroll_record_multiset(&f), records);
            f.accepts_and_collects(&expected, &PopupBounds::new());
        }
    });
}

#[test]
fn direct_nested_viewport_keeps_raw_child_origin_and_published_anchor_distinct() {
    on_worker(|| {
        let mut f = Fixture::new();
        let v0 = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[v0]);
        let ordinary_child = f.node(declaration(2.0, 3.0, 11.0, 13.0), &[]);
        let v1 = f.node(declaration(0.0, 0.0, 100.0, 70.0), &[ordinary_child]);
        // Owned viewport root: solve a real zero-local root, then detach its carrier.
        // Root solves normally stamp zero; no layout record is hand-written.
        let carrier = f
            .shadow
            .tree
            .new_with_children(declaration(0.0, 0.0, 200.0, 160.0), &[v1.taffy])
            .unwrap();
        f.solve(carrier);
        f.shadow.tree.set_children(carrier, &[]).unwrap();
        assert_eq!(f.shadow.tree.parent(v1.taffy), None);
        let raw = f.shadow.tree.layout(v1.taffy).unwrap();
        assert_eq!((raw.location.x, raw.location.y), (0.0, 0.0));
        let leaf = f.node(declaration(4.0, 6.0, 17.0, 19.0), &[]);
        let c1 = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[leaf]);
        f.root(r);
        f.solve(c1.taffy);
        f.shadow.scroll_content_roots = vec![(v0.id, v1.id, false), (v1.id, c1.id, false)];
        let expected = literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (v0.id, rect(11.0, 13.0, 100.0, 70.0)),
            (v1.id, rect(11.0, 13.0, 100.0, 70.0)),
            (ordinary_child.id, rect(13.0, 16.0, 11.0, 13.0)),
            (c1.id, rect(11.0, 13.0, 60.0, 90.0)),
            (leaf.id, rect(15.0, 19.0, 17.0, 19.0)),
        ]);
        f.accepts_and_collects(&expected, &PopupBounds::new());
    });
}

#[test]
fn boundary_interior_uses_owner_origin_without_publishing_bare_root() {
    on_worker(|| {
        let mut f = Fixture::new();
        let boundary = f.node(declaration(7.0, 9.0, 80.0, 40.0), &[]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[boundary]);
        let leaf = f.node(declaration(3.0, 4.0, 10.0, 12.0), &[]);
        let inner = f
            .shadow
            .tree
            .new_with_children(declaration(0.0, 0.0, 80.0, 40.0), &[leaf.taffy])
            .unwrap();
        f.root(r);
        f.solve(inner);
        f.shadow.layout_boundary_roots.push((boundary.id, inner));
        f.accepts_and_collects(
            &literal(&[
                (r.id, rect(0.0, 0.0, 200.0, 160.0)),
                (boundary.id, rect(7.0, 9.0, 80.0, 40.0)),
                (leaf.id, rect(10.0, 13.0, 10.0, 12.0)),
            ]),
            &PopupBounds::new(),
        );
    });
}

#[test]
fn hidden_history_traverses_a_missing_intermediate_previous_entry() {
    on_worker(|| {
        let mut f = Fixture::new();
        let leaf = f.node(declaration(4.0, 6.0, 7.0, 9.0), &[]);
        let middle = f.node(declaration(3.0, 5.0, 20.0, 15.0), &[leaf]);
        let hidden = f.node(declaration(11.0, 13.0, 40.0, 30.0), &[middle]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[hidden]);
        f.root(r);
        let old = [
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (hidden.id, rect(11.0, 13.0, 40.0, 30.0)),
            (middle.id, rect(14.0, 18.0, 20.0, 15.0)),
            (leaf.id, rect(18.0, 24.0, 7.0, 9.0)),
        ];
        f.accepts_and_collects(&literal(&old), &PopupBounds::new());
        let mut style = declaration(31.0, 33.0, 40.0, 30.0);
        style.display = taffy::Display::None;
        f.shadow.tree.set_style(hidden.taffy, style).unwrap();
        f.solve(r.taffy);
        assert!(f.arena.mark_layout_dirty_for_test(hidden.id));
        // Deliberately partial history: the leaf survives despite no middle entry.
        let history = previous(&[old[0], old[1], old[3]]);
        f.accepts_and_collects(
            &literal(&[old[0], (hidden.id, rect(31.0, 33.0, 40.0, 30.0)), old[3]]),
            &history,
        );
        f.accepts_and_collects(
            &literal(&[old[0], (hidden.id, rect(31.0, 33.0, 40.0, 30.0))]),
            &PopupBounds::new(),
        );
    });
}

#[test]
fn retained_hidden_viewport_anchors_fresh_detached_content() {
    on_worker(|| {
        let mut f = Fixture::new();
        let viewport = f.node(declaration(4.0, 5.0, 60.0, 40.0), &[]);
        let hidden = f.node(declaration(11.0, 13.0, 80.0, 60.0), &[viewport]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[hidden]);
        let leaf = f.node(declaration(3.0, 7.0, 11.0, 12.0), &[]);
        let content = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[leaf]);
        f.root(r);
        f.solve(content.taffy);
        f.shadow
            .scroll_content_roots
            .push((viewport.id, content.id, false));
        let old = [
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (hidden.id, rect(11.0, 13.0, 80.0, 60.0)),
            (viewport.id, rect(15.0, 18.0, 60.0, 40.0)),
            (content.id, rect(15.0, 18.0, 60.0, 90.0)),
            (leaf.id, rect(18.0, 25.0, 11.0, 12.0)),
        ];
        f.accepts_and_collects(&literal(&old), &PopupBounds::new());
        let mut style = declaration(31.0, 33.0, 80.0, 60.0);
        style.display = taffy::Display::None;
        f.shadow.tree.set_style(hidden.taffy, style).unwrap();
        f.shadow
            .tree
            .set_style(leaf.taffy, declaration(3.0, 7.0, 13.0, 17.0))
            .unwrap();
        f.solve(r.taffy);
        f.solve(content.taffy);
        assert!(f.arena.mark_layout_dirty_for_test(hidden.id));
        assert!(f.arena.mark_layout_dirty_for_test(leaf.id));
        f.accepts_and_collects(
            &literal(&[
                old[0],
                (hidden.id, rect(31.0, 33.0, 80.0, 60.0)),
                old[2],
                old[3],
                (leaf.id, rect(18.0, 25.0, 13.0, 17.0)),
            ]),
            &previous(&old),
        );
    });
}

#[test]
fn orphan_scroll_zero_anchor_fallback_is_refused_by_owned_forest() {
    on_worker(|| {
        let mut f = Fixture::new();
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[]);
        let orphan = f.node(declaration(0.0, 0.0, 100.0, 70.0), &[]);
        let nested = f.node(declaration(5.0, 7.0, 60.0, 40.0), &[]);
        let c0 = f.node(declaration(0.0, 0.0, 100.0, 160.0), &[nested]);
        let leaf = f.node(declaration(3.0, 4.0, 17.0, 19.0), &[]);
        let c1 = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[leaf]);
        f.root(r);
        for node in [orphan, c0, c1] {
            f.solve(node.taffy);
        }
        f.shadow.scroll_content_roots = vec![(orphan.id, c0.id, false), (nested.id, c1.id, false)];
        let expected = literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (c0.id, rect(0.0, 0.0, 100.0, 160.0)),
            (nested.id, rect(5.0, 7.0, 60.0, 40.0)),
            (c1.id, rect(0.0, 0.0, 60.0, 90.0)),
            (leaf.id, rect(3.0, 4.0, 17.0, 19.0)),
        ]);
        f.invalid(&expected);
        f.shadow.scroll_content_roots.reverse();
        f.invalid(&expected);
    });
}

#[test]
fn empty_geometry_accepts_only_an_empty_candidate() {
    on_worker(|| {
        let f = Fixture::new();
        f.accepts_and_collects(&HashMap::new(), &PopupBounds::new());
    });
}

#[test]
fn empty_root_does_not_silently_accept_an_extra_candidate_node() {
    on_worker(|| {
        let mut f = Fixture::new();
        let id = f.arena_id();
        f.rejects_widget(
            &literal(&[(id, rect(1.0, 2.0, 3.0, 4.0))]),
            &PopupBounds::new(),
            id,
        );
    });
}

#[test]
fn claimed_root_without_node_mapping_is_invalid_input() {
    on_worker(|| {
        let mut f = Fixture::new();
        let id = f.arena_id();
        f.shadow.root_widget = Some(id);
        f.invalid(&HashMap::new());
    });
}

#[test]
fn present_scroll_record_without_content_mapping_is_invalid_input() {
    on_worker(|| {
        let mut f = Fixture::new();
        let viewport = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[viewport]);
        f.root(r);
        let absent = f.arena_id();
        f.shadow
            .scroll_content_roots
            .push((viewport.id, absent, false));
        f.invalid(&literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (viewport.id, rect(11.0, 13.0, 100.0, 70.0)),
        ]));
    });
}

#[test]
fn attachment_cycle_is_invalid_even_when_the_candidate_matches_old_walk_order() {
    on_worker(|| {
        let mut f = Fixture::new();
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[]);
        let v1 = f.node(declaration(5.0, 7.0, 60.0, 40.0), &[]);
        let c0 = f.node(declaration(0.0, 0.0, 100.0, 160.0), &[v1]);
        let v0 = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
        let c1 = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[v0]);
        f.root(r);
        f.solve(c0.taffy);
        f.solve(c1.taffy);
        // Each Taffy tree is acyclic. The attachment relation alone is cyclic.
        // Do not invoke absolute_rects_pruned on malformed fixtures.
        f.shadow.scroll_content_roots = vec![(v0.id, c0.id, false), (v1.id, c1.id, false)];
        f.invalid(&literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (c0.id, rect(0.0, 0.0, 100.0, 160.0)),
            (v1.id, rect(5.0, 7.0, 60.0, 40.0)),
            (c1.id, rect(5.0, 7.0, 60.0, 90.0)),
            (v0.id, rect(16.0, 20.0, 100.0, 70.0)),
        ]));
    });
}

// Controls for the real automatic hook, exact history transport, and bounded
// independent validation work. No process-global environment mutation.

#[cfg(debug_assertions)]
fn force_override() -> bool {
    super::FORCE_COMMIT_GEOMETRY_CHECK.with(std::cell::Cell::get)
}

#[cfg(debug_assertions)]
fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .expect("geometry hook must panic with a textual contract diagnostic")
}

#[cfg(debug_assertions)]
fn hook_error(f: &Fixture, prev: &PopupBounds) -> String {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::with_commit_geometry_check(|| {
            if f.shadow.scroll_content_roots.is_empty() {
                let _ = f.shadow.absolute_rects_pruned(prev, &f.arena);
            } else {
                let _ = f.owned().unwrap().evaluate(&HashMap::new(), prev, true);
            }
        })
    }));
    match result {
        Ok(_) => panic!("automatic geometry checker silently accepted invalid input or output"),
        Err(payload) => panic_text(payload),
    }
}

#[cfg(debug_assertions)]
struct PoisonedHistory {
    fixture: Fixture,
    previous: PopupBounds,
    candidate: HashMap<WidgetId, Rect>,
    diagnostic: String,
}

#[cfg(debug_assertions)]
fn poisoned_history() -> PoisonedHistory {
    let (f, entries) = ordinary();
    let mut poisoned = entries.clone();
    poisoned[2].1.origin.x = 117.0;
    let prev = previous(&poisoned);
    let candidate = literal(&poisoned);
    let node = u64::from(f.shadow.nodes[&entries[2].0]);
    let parent = u64::from(f.shadow.nodes[&entries[1].0]);
    let diagnostic = format!(
        "COMMIT GEOMETRY CONTRACT VIOLATION: RectMismatch: WidgetId {} node {node}, relation ordinary parent plus local, anchor Some({parent}), field x; expected bits {:?}, actual bits {:?}",
        entries[2].0.raw().get(), independent_bits(entries[2].1), independent_bits(poisoned[2].1),
    );
    PoisonedHistory {
        fixture: f,
        previous: prev,
        candidate,
        diagnostic,
    }
}

#[cfg(debug_assertions)]
#[test]
fn automatic_hook_accepts_a_genuinely_pruned_literal_map() {
    on_worker(|| {
        let (f, entries) = ordinary();
        let expected = literal(&entries);
        let prev = previous(&entries);
        let result =
            super::with_commit_geometry_check(|| f.shadow.absolute_rects_pruned(&prev, &f.arena));
        assert_exact_map(&result.out, &expected);
        assert!(
            result.descended.is_empty(),
            "the positive control must actually prune the complete clean root"
        );
        assert!(
            !force_override(),
            "force guard leaked after a successful call"
        );
    });
}

#[cfg(debug_assertions)]
#[test]
fn automatic_hook_rejects_poisoned_previous_bounds_with_exact_diagnostic() {
    on_worker(|| {
        let PoisonedHistory {
            fixture: f,
            previous: prev,
            candidate: poisoned,
            diagnostic: expected_diagnostic,
        } = poisoned_history();
        // The collection seam proves the poison reaches the candidate; unlike
        // changing the env, it cannot suppress a real external debug flag.
        let unchecked = f.shadow.collect_absolute_rects_pruned(&prev, &f.arena);
        assert!(
            unchecked.descended.is_empty(),
            "poison premise must exercise reuse rather than fresh descent"
        );
        assert_exact_map(&unchecked.out, &poisoned);
        assert_eq!(hook_error(&f, &prev), expected_diagnostic);
        assert!(
            !force_override(),
            "force guard leaked after the checked panic"
        );
    });
}

#[cfg(debug_assertions)]
#[test]
fn force_override_restores_nested_unwinds_and_the_next_worker_job() {
    on_worker(|| {
        assert!(!force_override());
        let outer = std::panic::catch_unwind(|| {
            super::with_commit_geometry_check(|| {
                assert!(force_override());
                super::with_commit_geometry_check(|| assert!(force_override()));
                assert!(
                    force_override(),
                    "inner success must restore the outer true state"
                );
                let inner = std::panic::catch_unwind(|| {
                    super::with_commit_geometry_check(|| {
                        assert!(force_override());
                        panic!("inner guard restoration sentinel");
                    })
                });
                assert_eq!(
                    panic_text(inner.expect_err("sentinel must unwind")),
                    "inner guard restoration sentinel"
                );
                assert!(
                    force_override(),
                    "inner unwind must restore the outer true state"
                );
                panic!("outer guard restoration sentinel");
            })
        });
        assert_eq!(
            panic_text(outer.expect_err("sentinel must unwind")),
            "outer guard restoration sentinel"
        );
        assert!(
            !force_override(),
            "outer unwind must restore the original false state"
        );
    });
    // A separate dispatch on the shared worker catches leaked thread-local state.
    on_worker(|| {
        assert!(
            !force_override(),
            "the next worker job inherited a test override"
        )
    });
}

#[cfg(debug_assertions)]
#[test]
fn external_env_presence_activates_hook_with_the_test_override_false() {
    on_worker(|| {
        assert!(
            !force_override(),
            "external activation must not borrow the test override"
        );
        let PoisonedHistory {
            fixture: f,
            previous: prev,
            candidate: poisoned,
            diagnostic: expected_diagnostic,
        } = poisoned_history();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f.shadow.absolute_rects_pruned(&prev, &f.arena)
        }));
        // Root runs this named test with the variable absent, present=1 and
        // present=0. Every process executes a real assertion; none is skipped.
        if openapp_env::env_flag("OPENAPP_COMMIT_DUAL_WALK", openapp_env::Default::Off) {
            let payload = match result {
                Ok(_) => panic!("present external flag failed to activate the geometry hook"),
                Err(payload) => payload,
            };
            assert_eq!(panic_text(payload), expected_diagnostic);
        } else {
            let result = match result {
                Ok(result) => result,
                Err(payload) => panic!(
                    "absent flag unexpectedly enabled hook: {}",
                    panic_text(payload)
                ),
            };
            assert!(result.descended.is_empty());
            assert_exact_map(&result.out, &poisoned);
        }
        assert!(!force_override());
    });
}

#[cfg(debug_assertions)]
#[test]
fn automatic_hook_checks_claimed_root_before_the_collectors_early_return() {
    on_worker(|| {
        let mut f = Fixture::new();
        // Empty root is a valid positive control even while forcing the hook.
        let result = super::with_commit_geometry_check(|| {
            f.shadow
                .absolute_rects_pruned(&PopupBounds::new(), &f.arena)
        });
        assert!(result.out.is_empty() && result.descended.is_empty());
        let id = f.arena_id();
        f.shadow.root_widget = Some(id);
        assert_eq!(hook_error(&f, &PopupBounds::new()), format!(
            "COMMIT GEOMETRY CONTRACT VIOLATION: InvalidInput: claimed window root has no node mapping; WidgetId {}",
            id.raw().get(),
        ));
    });
}

#[test]
fn stale_taffy_mapping_is_a_named_invalid_input() {
    on_worker(|| {
        let mut f = Fixture::new();
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[]);
        f.root(r);
        f.shadow.tree.remove(r.taffy).unwrap();
        // Taffy getters panic on stale SlotMap keys. The checker must contain
        // precisely those read-only input failures, not leak the upstream panic.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f.shadow
                .validate_commit_geometry(&HashMap::new(), &PopupBounds::new())
        }));
        let result = result.expect("stale Taffy key escaped the named input diagnostic");
        assert_eq!(
            result.expect_err("stale mapping was accepted").to_string(),
            format!(
                "InvalidInput: invalid Taffy node: raw getter panicked; WidgetId {}; node {}",
                r.id.raw().get(),
                u64::from(r.taffy),
            )
        );
    });
}

#[cfg(debug_assertions)]
#[test]
fn automatic_hook_preflights_stale_taffy_mapping_before_collecting() {
    on_worker(|| {
        let mut f = Fixture::new();
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[]);
        f.root(r);
        f.shadow.tree.remove(r.taffy).unwrap();
        assert_eq!(hook_error(&f, &PopupBounds::new()), format!(
            "COMMIT GEOMETRY CONTRACT VIOLATION: InvalidInput: invalid Taffy node: raw getter panicked; WidgetId {}; node {}",
            r.id.raw().get(), u64::from(r.taffy),
        ));
    });
}

#[cfg(debug_assertions)]
#[test]
fn automatic_hook_preflights_attachment_cycle_before_collecting() {
    on_worker(|| {
        let mut f = Fixture::new();
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[]);
        let v1 = f.node(declaration(5.0, 7.0, 60.0, 40.0), &[]);
        let c0 = f.node(declaration(0.0, 0.0, 100.0, 160.0), &[v1]);
        let v0 = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
        let c1 = f.node(declaration(0.0, 0.0, 60.0, 90.0), &[v0]);
        f.root(r);
        f.solve(c0.taffy);
        f.solve(c1.taffy);
        f.shadow.scroll_content_roots = vec![(v0.id, c0.id, false), (v1.id, c1.id, false)];
        let forest = f.owned().unwrap();
        let facts: Vec<_> = forest
            .roots
            .iter()
            .map(|(root, anchor, tree)| {
                tree.owned_root_facts(
                    *root,
                    *anchor,
                    &PopupBounds::new(),
                    &HashSet::new(),
                    &|_| false,
                )
                .unwrap()
            })
            .collect();
        let (direct, work) = super::owned_forest::validate_owned_forest(&facts);
        assert!(direct
            .expect_err("cyclic contract accepted")
            .contains("owned root attachment cycle"));
        assert!(
            work.steps() <= 32 * (5 + 2 + 1),
            "cycle preflight exceeded deterministic bound: {work:?}"
        );
        assert!(
            work.max_queue_len <= facts.len(),
            "cycle preflight queue grew without bound: {work:?}"
        );
        let diagnostic = hook_error(&f, &PopupBounds::new());
        assert!(
            diagnostic.starts_with(
                "OWNED ROOT CONTRACT VIOLATION: InvalidInput: owned root attachment cycle"
            ),
            "wrong preflight diagnostic: {diagnostic}"
        );
        assert!(
            [c0.id, c1.id]
                .iter()
                .any(|id| diagnostic.contains(&format!("WidgetId {}", id.raw().get()))),
            "cycle diagnosis must identify an actual involved content root: {diagnostic}"
        );
    });
}

fn reverse_scroll_chain(length: usize) -> (Fixture, HashMap<WidgetId, Rect>) {
    assert!(length > 0);
    let mut f = Fixture::new();
    let first = f.node(declaration(1.25, 2.5, 32.0, 24.0), &[]);
    let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[first]);
    f.root(r);
    let mut entries = vec![
        (r.id, rect(0.0, 0.0, 200.0, 160.0)),
        (first.id, rect(1.25, 2.5, 32.0, 24.0)),
    ];
    let mut viewport = first;
    for i in 0..length {
        let terminal = i + 1 == length;
        let child = if terminal {
            f.node(declaration(0.75, 1.25, 7.0, 9.0), &[])
        } else {
            f.node(declaration(0.25, 0.5, 32.0, 24.0), &[])
        };
        let content = f.node(declaration(0.0, 0.0, 48.0, 96.0), &[child]);
        f.solve(content.taffy);
        f.shadow
            .scroll_content_roots
            .push((viewport.id, content.id, false));
        // Closed form from the repeated quarter-pixel declarations; no walk,
        // candidate output, or reference geometry supplies these expected bits.
        let x = 1.25 + i as f32 * 0.25;
        let y = 2.5 + i as f32 * 0.5;
        entries.push((content.id, rect(x, y, 48.0, 96.0)));
        entries.push((
            child.id,
            if terminal {
                rect(x + 0.75, y + 1.25, 7.0, 9.0)
            } else {
                rect(x + 0.25, y + 0.5, 32.0, 24.0)
            },
        ));
        viewport = child;
    }
    let mut before: Vec<_> = f
        .shadow
        .scroll_content_roots
        .iter()
        .map(|(owner, child, axis)| (owner.raw().get(), child.raw().get(), *axis))
        .collect();
    f.shadow.scroll_content_roots.reverse();
    let mut after: Vec<_> = f
        .shadow
        .scroll_content_roots
        .iter()
        .map(|(owner, child, axis)| (owner.raw().get(), child.raw().get(), *axis))
        .collect();
    before.sort_unstable();
    after.sort_unstable();
    assert_eq!(
        before, after,
        "only the attachment order may change after solve"
    );
    (f, literal(&entries))
}

#[test]
fn reverse_chain_checker_work_is_counted_and_linear() {
    on_worker(|| {
        let mut prior_steps = None;
        for attachments in [8usize, 32, 128] {
            let (f, expected) = reverse_scroll_chain(attachments);
            let nodes = 2 + 2 * attachments;
            assert_eq!(f.shadow.tree.total_node_count(), nodes);
            assert_eq!(expected.len(), nodes);
            let forest = f.owned().unwrap();
            assert_eq!(
                forest
                    .roots
                    .iter()
                    .map(|(_, _, tree)| tree.tree.total_node_count())
                    .sum::<usize>(),
                nodes,
                "all nodes are in distinct actual owner trees"
            );
            let (_, work, forest_work) = forest
                .evaluate(&expected, &PopupBounds::new(), false)
                .expect("reverse chain owned literal contract rejected");
            assert!(
                forest_work.steps() <= 32 * (nodes + attachments + 1),
                "root registry work is linear: {forest_work:?}"
            );
            assert!(forest_work.max_queue_len <= forest.roots.len());
            assert_eq!(
                work.steps,
                work.snapshot_visits
                    + work.edge_examinations
                    + work.stack_operations
                    + work.classification_visits
                    + work.node_checks,
                "actual loop-work counters must account for every charged step"
            );
            assert!(
                work.snapshot_visits > 0
                    && work.edge_examinations > 0
                    && work.stack_operations > 0
                    && work.classification_visits > 0
            );
            assert_eq!(
                work.node_checks,
                2 * nodes,
                "one relation check plus one candidate key check"
            );
            assert!(
                work.snapshot_visits <= 6 * nodes,
                "snapshot rescanned: {work:?}"
            );
            assert!(
                work.edge_examinations <= 8 * (nodes + attachments),
                "edges rescanned: {work:?}"
            );
            assert!(
                work.stack_operations <= 12 * (nodes + attachments),
                "stack work rescanned: {work:?}"
            );
            assert!(
                work.classification_visits <= 8 * nodes,
                "classification rescanned: {work:?}"
            );
            assert!(
                work.max_stack_len <= 4 * nodes + attachments,
                "unbounded explicit stack: {work:?}"
            );
            assert!(
                work.steps <= 32 * (nodes + attachments + 1),
                "linear operation budget exceeded: {work:?}"
            );
            if let Some(previous_steps) = prior_steps {
                assert!(
                    work.steps <= 5 * previous_steps,
                    "fourfold input caused superlinear work: {work:?}"
                );
            }
            prior_steps = Some(work.steps);
        }
    });
}

#[test]
fn literal_quarter_pixels_preserve_parent_first_f32_cancellation() {
    on_worker(|| {
        let mut f = Fixture::new();
        let c = f.node(declaration(-16_777_216.0, 0.75, 7.0, 9.0), &[]);
        let b = f.node(declaration(1.0, 0.5, 20.0, 10.0), &[c]);
        let a = f.node(declaration(16_777_216.0, 1.25, 40.0, 30.0), &[b]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[a]);
        f.root(r);
        for (node, x) in [(a, 16_777_216.0_f32), (b, 1.0_f32), (c, -16_777_216.0_f32)] {
            assert_eq!(
                f.shadow
                    .tree
                    .layout(node.taffy)
                    .unwrap()
                    .location
                    .x
                    .to_bits(),
                x.to_bits(),
                "the raw solved local must retain its declared displacement"
            );
        }
        let expected = literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (a.id, rect(16_777_216.0, 1.25, 40.0, 30.0)),
            (b.id, rect(16_777_216.0, 1.75, 20.0, 10.0)),
            (c.id, rect(0.0, 2.5, 7.0, 9.0)),
        ]);
        f.accepts_and_collects(&expected, &PopupBounds::new());
    });
}

#[test]
fn hidden_history_compares_nan_payloads_and_signed_zero_by_bits() {
    on_worker(|| {
        let mut f = Fixture::new();
        let leaf = f.node(declaration(4.0, 6.0, 7.0, 9.0), &[]);
        let hidden = f.node(declaration(11.0, 13.0, 40.0, 30.0), &[leaf]);
        let r = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[hidden]);
        f.root(r);
        let mut style = declaration(11.0, 13.0, 40.0, 30.0);
        style.display = taffy::Display::None;
        f.shadow.tree.set_style(hidden.taffy, style).unwrap();
        f.solve(r.taffy);
        // Bit-transport control only: exceptional values stay in frozen history,
        // never enter Taffy's solver or current arithmetic.
        let retained = rect(-0.0, f32::from_bits(0x7fc0_0042), 7.0, 9.0);
        let prev = previous(&[(leaf.id, retained)]);
        let expected = literal(&[
            (r.id, rect(0.0, 0.0, 200.0, 160.0)),
            (hidden.id, rect(11.0, 13.0, 40.0, 30.0)),
            (leaf.id, retained),
        ]);
        f.accepts_and_collects(&expected, &prev);
        let mut changed_zero = expected.clone();
        changed_zero.get_mut(&leaf.id).unwrap().origin.x = 0.0;
        f.rejects_widget(&changed_zero, &prev, leaf.id);
        let mut changed_payload = expected;
        changed_payload.get_mut(&leaf.id).unwrap().origin.y = f32::from_bits(0x7fc0_0043);
        f.rejects_widget(&changed_payload, &prev, leaf.id);
    });
}

#[test]
fn boundary_inside_scroll_matches_literal_production_and_contract_maps() {
    on_worker(|| {
        let mut f = Fixture::new();
        let viewport = f.node(declaration(11.0, 13.0, 100.0, 70.0), &[]);
        let root = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[viewport]);
        let boundary = f.node(declaration(5.0, 17.0, 60.0, 40.0), &[]);
        let content = f.node(declaration(0.0, 0.0, 100.0, 160.0), &[boundary]);
        let leaf = f.node(declaration(3.0, 4.0, 10.0, 12.0), &[]);
        let inner = f
            .shadow
            .tree
            .new_with_children(declaration(0.0, 0.0, 60.0, 40.0), &[leaf.taffy])
            .unwrap();
        f.root(root);
        f.solve(content.taffy);
        f.solve(inner);
        f.shadow
            .scroll_content_roots
            .push((viewport.id, content.id, false));
        f.shadow.layout_boundary_roots.push((boundary.id, inner));
        f.accepts_and_collects(
            &literal(&[
                (root.id, rect(0.0, 0.0, 200.0, 160.0)),
                (viewport.id, rect(11.0, 13.0, 100.0, 70.0)),
                (content.id, rect(11.0, 13.0, 100.0, 160.0)),
                (boundary.id, rect(16.0, 30.0, 60.0, 40.0)),
                (leaf.id, rect(19.0, 34.0, 10.0, 12.0)),
            ]),
            &PopupBounds::new(),
        );
    });
}

#[test]
fn retained_hidden_boundary_owner_anchors_fresh_interior_and_absent_owner_omits_it() {
    on_worker(|| {
        let mut f = Fixture::new();
        let boundary = f.node(declaration(4.0, 5.0, 60.0, 40.0), &[]);
        let hidden = f.node(declaration(11.0, 13.0, 80.0, 60.0), &[boundary]);
        let root = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[hidden]);
        let leaf = f.node(declaration(3.0, 7.0, 11.0, 12.0), &[]);
        let inner = f
            .shadow
            .tree
            .new_with_children(declaration(0.0, 0.0, 60.0, 40.0), &[leaf.taffy])
            .unwrap();
        f.root(root);
        f.solve(inner);
        f.shadow.layout_boundary_roots.push((boundary.id, inner));
        let old = [
            (root.id, rect(0.0, 0.0, 200.0, 160.0)),
            (hidden.id, rect(11.0, 13.0, 80.0, 60.0)),
            (boundary.id, rect(15.0, 18.0, 60.0, 40.0)),
            (leaf.id, rect(18.0, 25.0, 11.0, 12.0)),
        ];
        f.accepts_and_collects(&literal(&old), &PopupBounds::new());
        let mut style = declaration(31.0, 33.0, 80.0, 60.0);
        style.display = taffy::Display::None;
        f.shadow.tree.set_style(hidden.taffy, style).unwrap();
        f.shadow
            .tree
            .set_style(leaf.taffy, declaration(3.0, 7.0, 13.0, 17.0))
            .unwrap();
        f.solve(root.taffy);
        f.solve(inner);
        // A declared update invalidates these widgets in the live runtime.
        // Restore that premise after this fixture's solve helper clears bits.
        assert!(f.arena.mark_layout_dirty_for_test(hidden.id));
        assert!(f.arena.mark_layout_dirty_for_test(leaf.id));
        f.accepts_and_collects(
            &literal(&[
                old[0],
                (hidden.id, rect(31.0, 33.0, 80.0, 60.0)),
                old[2],
                (leaf.id, rect(18.0, 25.0, 13.0, 17.0)),
            ]),
            &previous(&old),
        );
        // No retained boundary owner means no interior; boundary attachments do
        // not inherit the scroll-root zero-fallback rule.
        f.accepts_and_collects(
            &literal(&[old[0], (hidden.id, rect(31.0, 33.0, 80.0, 60.0))]),
            &PopupBounds::new(),
        );
    });
}

#[test]
fn two_widgets_mapped_to_one_taffy_node_are_invalid_input() {
    on_worker(|| {
        let (mut f, entries) = ordinary();
        let alias = f.arena_id();
        let node = f.shadow.nodes[&entries[2].0];
        assert!(f.shadow.nodes.insert(alias, node).is_none());
        // The solved Taffy graph remains well formed; only publisher identity
        // is malformed. Never ask the production collector to interpret it.
        f.invalid(&literal(&entries));
    });
}

#[test]
fn ordinary_child_cannot_also_be_a_detached_scroll_publisher() {
    on_worker(|| {
        let (mut f, entries) = ordinary();
        f.shadow
            .scroll_content_roots
            .push((entries[0].0, entries[2].0, false));
        // This is a valid ordinary tree with conflicting attachment ownership,
        // not a physical cycle or an invalid Taffy node.
        f.invalid(&literal(&entries));
    });
}

// The old fixture's one slab is only a declaration builder. Each attachment is
// reconstructed and solved into its own real ShadowTree before observation.
// All maps here are Popup-frame raw-solve facts: local to each owned root,
// then composed into the outer fixture root's Popup frame. These fixtures do
// not impersonate the mounted Committed store or cross the native Window door.
// No layout records or expected rectangles are copied from the old collector.
struct OwnedFixture<'a> {
    source: &'a Fixture,
    roots: Vec<(WidgetId, Option<WidgetId>, ShadowTree)>,
}
impl Fixture {
    fn owned(&self) -> Result<OwnedFixture<'_>, String> {
        use std::collections::HashSet;
        let root = self
            .shadow
            .root_widget
            .ok_or("InvalidInput: missing fixture root")?;
        let mut ids = vec![(root, None)];
        let mut seen = HashSet::from([root]);
        for &(viewport, content, _) in &self.shadow.scroll_content_roots {
            if seen.insert(content) {
                ids.push((content, Some(viewport)));
            }
        }
        let reverse: HashMap<_, _> = self
            .shadow
            .nodes
            .iter()
            .map(|(&id, &node)| (node, id))
            .collect();
        let mut roots = Vec::new();
        for (id, anchor) in ids {
            let node = *self
                .shadow
                .nodes
                .get(&id)
                .ok_or("InvalidInput: missing owned content mapping")?;
            let mut pending = vec![node];
            let mut members = HashSet::new();
            while let Some(node) = pending.pop() {
                if !members.insert(node) {
                    continue;
                }
                pending.extend(
                    self.shadow
                        .tree
                        .children(node)
                        .map_err(|_| "InvalidInput: invalid raw child")?,
                );
                if let Some(widget) = reverse.get(&node) {
                    pending.extend(
                        self.shadow
                            .layout_boundary_roots
                            .iter()
                            .filter_map(|&(owner, inner)| (owner == *widget).then_some(inner)),
                    );
                }
            }
            let mut tree = ShadowTree::new();
            let mut translated = HashMap::new();
            for &old in &members {
                let style = self
                    .shadow
                    .tree
                    .style(old)
                    .map_err(|_| "InvalidInput: absent raw style")?
                    .clone();
                translated.insert(old, tree.tree.new_leaf(style).unwrap());
            }
            for &old in &members {
                let children: Vec<_> = self
                    .shadow
                    .tree
                    .children(old)
                    .unwrap()
                    .into_iter()
                    .map(|child| translated[&child])
                    .collect();
                tree.tree.set_children(translated[&old], &children).unwrap();
                if let Some(&widget) = reverse.get(&old) {
                    tree.nodes.insert(widget, translated[&old]);
                }
            }
            tree.root_widget = Some(id);
            tree.scroll_content_roots = self
                .shadow
                .scroll_content_roots
                .iter()
                .copied()
                .filter(|(viewport, _, _)| tree.nodes.contains_key(viewport))
                .collect();
            tree.layout_boundary_roots = self
                .shadow
                .layout_boundary_roots
                .iter()
                .filter(|&&(owner, _)| tree.nodes.contains_key(&owner))
                .map(|&(owner, inner)| (owner, translated[&inner]))
                .collect();
            let solve = |tree: &mut ShadowTree, node| {
                tree.tree
                    .compute_layout(
                        node,
                        taffy::Size {
                            width: taffy::AvailableSpace::Definite(240.0),
                            height: taffy::AvailableSpace::Definite(200.0),
                        },
                    )
                    .unwrap()
            };
            solve(&mut tree, translated[&node]);
            for (_, inner) in tree.layout_boundary_roots.clone() {
                solve(&mut tree, inner);
            }
            roots.push((id, anchor, tree));
        }
        // A declared orphan viewport must not disappear while partitioning.
        for &(viewport, content, horizontal) in &self.shadow.scroll_content_roots {
            if !roots
                .iter()
                .any(|(_, _, tree)| tree.nodes.contains_key(&viewport))
            {
                roots[0]
                    .2
                    .scroll_content_roots
                    .push((viewport, content, horizontal));
            }
        }
        Ok(OwnedFixture {
            source: self,
            roots,
        })
    }
}
impl OwnedFixture<'_> {
    fn local_history(
        root: WidgetId,
        previous: &PopupBounds,
        members: &crate::widget_id_map::WidgetIdMap<taffy::NodeId>,
    ) -> PopupBounds {
        let origin = previous
            .get(root)
            .map(|rect| rect.origin)
            .unwrap_or(Point::ZERO);
        let mut local = PopupBounds::new();
        for &id in members.keys() {
            if let Some(rect) = previous.get(id) {
                local.insert(id, rect.offset(-origin.x, -origin.y));
            }
        }
        local
    }
    fn evaluate(
        &self,
        candidate: &HashMap<WidgetId, Rect>,
        previous: &PopupBounds,
        collect: bool,
    ) -> Result<
        (
            HashMap<WidgetId, Rect>,
            super::commit_geometry::GeometryWork,
            super::owned_forest::ForestWork,
        ),
        String,
    > {
        let histories: Vec<_> = self
            .roots
            .iter()
            .map(|(root, _, tree)| Self::local_history(*root, previous, &tree.nodes))
            .collect();
        // Freeze each raw owner graph once. Forest preflight and candidate
        // validation consume that SAME invocation-local snapshot; counters
        // include both phases without rescanning all raw dependencies.
        let mut contracts: Vec<_> = self
            .roots
            .iter()
            .zip(&histories)
            .map(|((_, _, tree), history)| {
                tree.prepare_commit_geometry(history)
                    .map(Some)
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<_, _>>()?;
        // A retained hidden content publication requires its owner,
        // independently of the candidate/producer registry.
        let published_contents: HashSet<_> = previous.iter_pairs().map(|(id, _)| id).collect();
        let facts: Vec<_> = self
            .roots
            .iter()
            .zip(&mut contracts)
            .map(|((root, anchor, tree), contract)| {
                tree.owned_root_facts_from_contract(
                    *root,
                    *anchor,
                    contract.as_mut().unwrap(),
                    &published_contents,
                    &|_| false,
                )
            })
            .collect::<Result<_, _>>()?;
        let (order, forest_work) = super::owned_forest::validate_owned_forest(&facts);
        #[cfg(debug_assertions)]
        if super::commit_geometry_check_enabled() {
            super::owned_forest::assert_valid(order.as_ref().map(|_| ()).map_err(Clone::clone));
        }
        let order = order?;
        let mut published = HashMap::new();
        let mut total = super::commit_geometry::GeometryWork::default();
        for index in order {
            let (_, anchor, tree) = &self.roots[index];
            let origin = match anchor {
                Some(viewport) => published
                    .get(viewport)
                    .map(|rect: &Rect| rect.origin)
                    .ok_or_else(|| {
                        format!("InvalidInput: missing published viewport {:?}", viewport)
                    })?,
                None => Point::ZERO,
            };
            let local_candidate: HashMap<_, _> = candidate
                .iter()
                .filter(|(id, _)| tree.nodes.contains_key(*id))
                .map(|(&id, rect)| (id, rect.offset(-origin.x, -origin.y)))
                .collect();
            let (verdict, work) = contracts[index]
                .take()
                .expect("one validation per root")
                .finish(&local_candidate);
            verdict.map_err(|error| error.to_string())?;
            total.snapshot_visits += work.snapshot_visits;
            total.edge_examinations += work.edge_examinations;
            total.stack_operations += work.stack_operations;
            total.classification_visits += work.classification_visits;
            total.node_checks += work.node_checks;
            total.steps += work.steps;
            total.max_stack_len = total.max_stack_len.max(work.max_stack_len);
            let local = if collect {
                tree.absolute_rects_pruned(&histories[index], &self.source.arena)
                    .out
            } else {
                local_candidate
            };
            for (id, rect) in local {
                assert!(
                    published
                        .insert(id, rect.offset(origin.x, origin.y))
                        .is_none(),
                    "duplicate owner escaped preflight"
                );
            }
        }
        if candidate.len() != published.len()
            || candidate.keys().any(|id| !published.contains_key(id))
        {
            return Err("InvalidInput: candidate has nodes outside the owned forest".into());
        }
        Ok((published, total, forest_work))
    }
}

#[test]
fn owned_registry_rejects_missing_records_wrong_stamps_and_duplicate_raw_owners() {
    on_worker(|| {
        let (f, _) = scroll_chain(false);
        let mut owned = f.owned().unwrap();
        let facts = |owned: &OwnedFixture<'_>| {
            owned
                .roots
                .iter()
                .map(|(root, anchor, tree)| {
                    tree.owned_root_facts(
                        *root,
                        *anchor,
                        &PopupBounds::new(),
                        &HashSet::new(),
                        &|_| false,
                    )
                    .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let mut missing = facts(&owned);
        missing.pop();
        assert!(super::owned_forest::validate_owned_forest(&missing)
            .0
            .unwrap_err()
            .contains("missing owned content root"));
        let original = owned.roots[2].1;
        owned.roots[2].1 = Some(owned.roots[0].0);
        assert!(super::owned_forest::validate_owned_forest(&facts(&owned))
            .0
            .unwrap_err()
            .contains("not stamped by its declaring viewport"));
        owned.roots[2].1 = original;
        let duplicate_id = owned.roots[0].0;
        let extra = owned.roots[2]
            .2
            .tree
            .new_leaf(declaration(0.0, 0.0, 1.0, 1.0))
            .unwrap();
        owned.roots[2].2.nodes.insert(duplicate_id, extra);
        assert!(super::owned_forest::validate_owned_forest(&facts(&owned))
            .0
            .unwrap_err()
            .contains("duplicate owners"));
    });
}

#[test]
fn hidden_viewport_stamp_does_not_mint_a_root_but_published_content_requires_its_owner() {
    on_worker(|| {
        let mut f = Fixture::new();
        let viewport = f.node(declaration(4.0, 5.0, 60.0, 40.0), &[]);
        let mut style = declaration(11.0, 13.0, 80.0, 60.0);
        style.display = taffy::Display::None;
        let hidden = f.node(style, &[viewport]);
        let root = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[hidden]);
        f.root(root);
        let content = f.arena_id();
        f.shadow
            .scroll_content_roots
            .push((viewport.id, content, false));
        let absent = f
            .shadow
            .owned_root_facts(root.id, None, &PopupBounds::new(), &HashSet::new(), &|_| {
                false
            })
            .unwrap();
        assert!(
            absent.children.is_empty(),
            "raw hidden flow with no history publishes no viewport"
        );
        super::owned_forest::validate_owned_forest(&[absent])
            .0
            .expect("inactive child needs no solved owner");
        let history = previous(&[
            (root.id, rect(0.0, 0.0, 200.0, 160.0)),
            (hidden.id, rect(11.0, 13.0, 80.0, 60.0)),
            (viewport.id, rect(15.0, 18.0, 60.0, 40.0)),
        ]);
        let stamp_only = f
            .shadow
            .owned_root_facts(root.id, None, &history, &HashSet::new(), &|_| false)
            .unwrap();
        assert!(
            stamp_only.children.is_empty(),
            "viewport-only hidden history creates no child owner"
        );
        let published_contents = HashSet::from([content]);
        let retained = f
            .shadow
            .owned_root_facts(root.id, None, &history, &published_contents, &|_| false)
            .unwrap();
        assert_eq!(
            retained.children,
            [(viewport.id, content)],
            "canonical retained CONTENT publication requires the existing owner"
        );
        assert!(super::owned_forest::validate_owned_forest(&[retained])
            .0
            .unwrap_err()
            .contains("missing owned content root"));
    });
}

#[test]
fn initially_hidden_viewports_own_stamp_is_not_a_materialized_content_publication() {
    on_worker(|| {
        let mut f = Fixture::new();
        let mut style = declaration(11.0, 13.0, 80.0, 60.0);
        style.display = taffy::Display::None;
        let viewport = f.node(style, &[]);
        let root = f.node(declaration(0.0, 0.0, 200.0, 160.0), &[viewport]);
        f.root(root);
        let content = f.arena_id();
        f.shadow
            .scroll_content_roots
            .push((viewport.id, content, false));
        let absent = f
            .shadow
            .owned_root_facts(root.id, None, &PopupBounds::new(), &HashSet::new(), &|_| {
                false
            })
            .unwrap();
        assert!(absent.children.is_empty());
        super::owned_forest::validate_owned_forest(&[absent])
            .0
            .expect("hidden viewport-only stamp needs no content owner");
        let prior_content_publication = HashSet::from([content]);
        let retained = f
            .shadow
            .owned_root_facts(
                root.id,
                None,
                &PopupBounds::new(),
                &prior_content_publication,
                &|_| false,
            )
            .unwrap();
        assert_eq!(retained.children, [(viewport.id, content)]);
        assert!(super::owned_forest::validate_owned_forest(&[retained])
            .0
            .unwrap_err()
            .contains("missing owned content root"));
    });
}
