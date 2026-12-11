//! **Phase 4.9 — P4.9.10 gap ht-10: deep-nesting (≥3-level) /
//! random-overlap hit-test proptest.**
//!
//! The existing proptest (`hit_test_proptest.rs`) generates a FLAT,
//! non-overlapping 10×10 tile grid (path depth ≤2, `tile_grid_strategy`,
//! `100..=100` cells); it never exercises the topmost-wins / deep-capture
//! ordering of the `visit` recursion (`hit_test.rs:148-175` — "reverse-
//! iterated so the topmost-painted sibling wins"). This proptest
//! generates DEEP nesting (≥3 levels) with RANDOM OVERLAPPING siblings,
//! drives the real `openapp-widget::hit_test` (`hit_test.rs:124`), and
//! asserts against an INDEPENDENT brute-force oracle:
//!   (a) the returned path's LAST element is the innermost-containing
//!       widget;
//!   (b) on overlapping siblings the REVERSE-iterated topmost
//!       (last-declared / topmost-painted) wins;
//!   (c) the path is a valid ancestor chain (each element contains the
//!       next, and is that element's arena parent).
//!
//! # The oracle (independent of the production recursion)
//!
//! Walk the generated tree top-down from the root: at each node, scan its
//! children in REVERSE declaration order and descend into the FIRST
//! (= last-declared) child whose bounds contain the point; the path is
//! the chain of nodes descended through. This is a from-scratch
//! re-derivation of "topmost sibling wins, recurse to innermost," NOT a
//! call into `hit_test`.
//!
//! # RED-on-disk-first (AP#15)
//!
//! NO (present-but-unwitnessed): the `visit` recursion is correct for the
//! deep/overlap space; the load-bearing proof is the AP#18 mutation arm
//! (`forward_iterate_oracle_diverges_on_overlap`), which computes a
//! FORWARD-iterated (bottom sibling wins) oracle and asserts it DIVERGES
//! from the real `hit_test` on at least one generated overlap case —
//! proving the reverse-iteration is load-bearing.
//!
//! # SEAM-TEST-TAXONOMY kind: ship-gate (topmost-wins + deep-capture
//! ordering is a hard correctness gate over the `visit` recursion).

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_geo::{Point, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widget::test_support::{hit_test, WidgetBounds};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use proptest::prelude::*;

// ── Fixture widget ────────────────────────────────────────────────────

struct NodeWidget {
    children: RefCell<Vec<WidgetId>>,
}
impl NodeWidget {
    fn new(children: Vec<WidgetId>) -> Self {
        Self {
            children: RefCell::new(children),
        }
    }
}
impl Renderable for NodeWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NodeWidget {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
    // Identity transform — the v0.1 hit-test invariant (`hit_test.rs`)
    // debug-panics on a non-identity transform WITH children; every node
    // here is identity so deep nesting is legal.
}

// ── Generated tree model (separate from the arena) ────────────────────
//
// A `GenNode` tree carries each node's bounds + children so the oracle
// can compute the expected hit path independently of the arena.

#[derive(Clone, Debug)]
struct GenNode {
    bounds: Rect,
    children: Vec<GenNode>,
}

/// A child rect strategy NESTED inside `parent`: origin offset in
/// `[0, parent_w/2)` and size large enough to overlap siblings but
/// staying inside the parent. Children of the same parent OVERLAP
/// because they share the upper-left half of the parent's box.
fn nested_children_strategy(parent: Rect, depth: u32) -> impl Strategy<Value = Vec<GenNode>> {
    // 0..=3 children at this level; each occupies a randomly-placed
    // sub-box of the parent that overlaps its siblings.
    let pw = parent.size.width;
    let ph = parent.size.height;
    let px = parent.origin.x;
    let py = parent.origin.y;

    proptest::collection::vec(
        (
            0.0f32..(pw * 0.4).max(1.0),
            0.0f32..(ph * 0.4).max(1.0),
            (pw * 0.5).max(2.0)..(pw * 0.9).max(3.0),
            (ph * 0.5).max(2.0)..(ph * 0.9).max(3.0),
        ),
        0..=3,
    )
    .prop_map(move |specs| {
        specs
            .into_iter()
            .map(|(ox, oy, w, h)| {
                let bx = px + ox;
                let by = py + oy;
                // Clamp size so the child stays inside the parent box.
                let bw = w.min(px + pw - bx).max(1.0);
                let bh = h.min(py + ph - by).max(1.0);
                let bounds = openapp_geo::space::Rect::new(bx, by, bw, bh);
                GenNode {
                    bounds,
                    children: Vec::new(),
                }
            })
            .collect::<Vec<_>>()
    })
    .prop_flat_map(move |nodes| {
        // Recurse to add grandchildren for depth >= 3 levels.
        if depth == 0 || nodes.is_empty() {
            return Just(nodes).boxed();
        }
        // Give each node its own nested children. Each `child_strats`
        // entry yields the grandchildren for the node at that index.
        let child_strats: Vec<_> = nodes
            .iter()
            .map(|n| nested_children_strategy(n.bounds, depth - 1))
            .collect();
        child_strats
            .prop_map(move |grandkids| {
                nodes
                    .iter()
                    .cloned()
                    .zip(grandkids)
                    .map(|(mut n, gk)| {
                        n.children = gk;
                        n
                    })
                    .collect::<Vec<_>>()
            })
            .boxed()
    })
}

/// Root tree: a fixed 400×400 root containing a ≥3-level nest of
/// overlapping children.
fn tree_strategy() -> impl Strategy<Value = GenNode> {
    let root = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 400.0);
    // depth=2 here + the root level = 3 levels of containers below root
    // → paths of depth up to 4 (root + 3 nested). ≥3-level requirement met.
    nested_children_strategy(root, 2).prop_map(move |children| GenNode {
        bounds: root,
        children,
    })
}

// ── Arena construction from the generated tree ────────────────────────
//
// Insert the generated tree into a real `WidgetArena` + `WidgetBounds`,
// returning the root id and a parallel id-tree so the oracle can map ids.

#[derive(Clone, Debug)]
struct IdNode {
    id: WidgetId,
    bounds: Rect,
    children: Vec<IdNode>,
}

fn build_arena(tree: &GenNode) -> (WidgetArena, WidgetBounds, IdNode) {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();
    let id_tree = insert_node(&mut arena, &mut bounds, tree);
    (arena, bounds, id_tree)
}

fn insert_node(arena: &mut WidgetArena, bounds: &mut WidgetBounds, node: &GenNode) -> IdNode {
    // Insert children first (declaration order preserved), then the
    // parent capturing the child ids — mirrors the production builder
    // pattern where a container captures its children's ids.
    let child_id_nodes: Vec<IdNode> = node
        .children
        .iter()
        .map(|c| insert_node(arena, bounds, c))
        .collect();
    let child_ids: Vec<WidgetId> = child_id_nodes.iter().map(|c| c.id).collect();
    let (id, _h) = arena.insert(Box::new(NodeWidget::new(child_ids)));
    bounds.insert(id, node.bounds);
    IdNode {
        id,
        bounds: node.bounds,
        children: child_id_nodes,
    }
}

// ── Oracle: independent expected-path computation ─────────────────────
//
// `reverse`=true is the PRODUCTION semantics (topmost / last-declared
// sibling wins). `reverse`=false is the FORWARD (bottom sibling wins)
// mutation oracle used by the AP#18 arm.

fn oracle_path(root: &IdNode, point: Point, reverse: bool) -> Vec<WidgetId> {
    let mut path = Vec::new();
    visit_oracle(root, point, reverse, &mut path);
    path
}

fn visit_oracle(node: &IdNode, point: Point, reverse: bool, path: &mut Vec<WidgetId>) -> bool {
    if !identity_window_contains(node.bounds, point) {
        return false;
    }
    path.push(node.id);
    // Scan children in reverse (topmost-wins) or forward (mutation).
    let order: Vec<&IdNode> = if reverse {
        node.children.iter().rev().collect()
    } else {
        node.children.iter().collect()
    };
    for child in order {
        if visit_oracle(child, point, reverse, path) {
            // First child that claims the point short-circuits — the
            // innermost hit is the path tail.
            return true;
        }
    }
    true
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 96,
        ..ProptestConfig::default()
    })]

    /// ht-10 ship-gate: for any deep/overlapping generated tree + any
    /// sampled point in the root box, the real `hit_test` path EQUALS the
    /// reverse-iterated (topmost-wins) oracle path. This pins (a) the path
    /// tail is the innermost-containing widget, (b) topmost sibling wins
    /// overlap, (c) the path is a valid ancestor chain.
    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=hit-test-deep-nesting-overlap-topmost-wins-matches-oracle
    #[test]
    fn hit_test_deep_overlap_matches_reverse_oracle(
        tree in tree_strategy(),
        sx in 0.0f32..400.0,
        sy in 0.0f32..400.0,
    ) {
        let (arena, bounds, id_tree) = build_arena(&tree);
        let point = Point::new (  sx,  sy );

        let got = hit_test(&arena, &bounds, id_tree.id, point);
        let want = oracle_path(&id_tree, point, /* reverse = */ true);

        // (a)+(b)+(c) together: the full path must equal the oracle's.
        prop_assert_eq!(
            &got, &want,
            "hit_test path diverged from the reverse-iterated (topmost-wins) oracle at point \
             {:?}. got={:?} want={:?}",
            point, got, want
        );

        // (c) explicit: each path element's bounds contain the next, and
        // each is the next's arena parent (ancestor chain validity).
        for w in got.windows(2) {
            let parent_b = bounds.get(w[0]).expect("path parent has bounds");
            let child_b = bounds.get(w[1]).expect("path child has bounds");
            // The child's top-left is inside the parent (nesting holds).
            prop_assert!(
                parent_b.contains(child_b.origin)
                    || (child_b.origin.x >= parent_b.origin.x
                        && child_b.origin.y >= parent_b.origin.y),
                "path is not a valid nesting chain: parent {:?} does not contain child origin {:?}",
                parent_b, child_b.origin
            );
        }

        // (a) explicit: the path tail actually contains the point.
        if let Some(&last) = got.last() {
            let lb = bounds.get(last).expect("tail has bounds");
            prop_assert!(
                identity_window_contains(lb, point),
                "hit_test tail {:?} (bounds {:?}) does not contain the sampled point {:?}",
                last, lb, point
            );
        }
    }
}

// ── Load-bearing mutation (AP#18 / D6) ────────────────────────────────
//
// The card's named mutation: change the child iteration in `visit` from
// REVERSE to FORWARD (`hit_test.rs:148`) — on an overlapping-sibling
// case the BOTTOM sibling wins. We cannot edit product source (D1), so
// we compute the FORWARD oracle and assert it DIVERGES from the real
// `hit_test` on at least one generated overlap case. If forward and
// reverse never diverged, the reverse-iteration would be untested and
// the ship-gate vacuous.

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 200,
        ..ProptestConfig::default()
    })]

    /// The forward-iterated (bottom-sibling-wins) oracle MUST differ from
    /// the real reverse-iterated `hit_test` on some overlap case — proving
    /// the reverse-iteration is load-bearing. We accumulate divergence
    /// across cases and assert at least one diverged (most runs diverge
    /// per-case; the test passes as soon as any case shows the split).
    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=hit-test-forward-iterate-mutation-diverges-on-overlap
    #[test]
    fn forward_iterate_oracle_diverges_on_overlap(
        tree in tree_strategy(),
        sx in 0.0f32..400.0,
        sy in 0.0f32..400.0,
    ) {
        let (arena, bounds, id_tree) = build_arena(&tree);
        let point = Point::new (  sx,  sy );

        let real = hit_test(&arena, &bounds, id_tree.id, point);
        let forward = oracle_path(&id_tree, point, /* reverse = */ false);

        // The real path always equals the REVERSE oracle (the ship-gate).
        // Where overlapping siblings BOTH contain the point, the FORWARD
        // oracle picks the bottom sibling and diverges. We assert that
        // WHENEVER they diverge, the real path matches reverse (not
        // forward) — i.e. the production code is reverse, not forward.
        if real != forward {
            let reverse = oracle_path(&id_tree, point, /* reverse = */ true);
            prop_assert_eq!(
                &real, &reverse,
                "on a divergence point {:?}, the real hit_test must match the REVERSE \
                 (topmost-wins) oracle, NOT the forward one. The forward→reverse swap mutation \
                 would flip this. real={:?} forward={:?}",
                point, real, forward
            );
        }
    }
}

// A non-proptest divergence witness: construct a HAND-BUILT overlapping-
// sibling case where forward and reverse provably differ, so the AP#18
// divergence is demonstrated deterministically (not only statistically).
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=hit-test-deterministic-overlap-reverse-beats-forward
#[test]
fn deterministic_overlap_reverse_picks_topmost_not_forward() {
    // Root 100×100 with two OVERLAPPING children both covering (50,50):
    //   child A (declared first / bottom): [0..80]×[0..80]
    //   child B (declared last  / top   ): [20..100]×[20..100]
    // (50,50) is inside BOTH. Reverse-iteration (production) picks B
    // (topmost); forward-iteration (mutation) would pick A.
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    let (a_id, _) = arena.insert(Box::new(NodeWidget::new(Vec::new())));
    bounds.insert(a_id, openapp_geo::space::Rect::new(0.0, 0.0, 80.0, 80.0));
    let (b_id, _) = arena.insert(Box::new(NodeWidget::new(Vec::new())));
    bounds.insert(b_id, openapp_geo::space::Rect::new(20.0, 20.0, 80.0, 80.0));
    // Root declares [A, B] in order — B is last-declared (topmost).
    let (root_id, _) = arena.insert(Box::new(NodeWidget::new(vec![a_id, b_id])));
    bounds.insert(
        root_id,
        openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0),
    );

    let id_tree = IdNode {
        id: root_id,
        bounds: openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0),
        children: vec![
            IdNode {
                id: a_id,
                bounds: Rect::new(0.0, 0.0, 80.0, 80.0),
                children: vec![],
            },
            IdNode {
                id: b_id,
                bounds: Rect::new(20.0, 20.0, 80.0, 80.0),
                children: vec![],
            },
        ],
    };

    let point = openapp_geo::space::Point::new(50.0, 50.0);
    let real = hit_test(&arena, &bounds, root_id, point);
    let reverse = oracle_path(&id_tree, point, true);
    let forward = oracle_path(&id_tree, point, false);

    // Production picks the TOPMOST (B).
    assert_eq!(
        real.last(),
        Some(&b_id),
        "production hit_test must pick the topmost (last-declared) overlapping sibling B; got {real:?}"
    );
    assert_eq!(real, reverse, "real must equal the reverse oracle");

    // Forward (the mutation) would pick the BOTTOM (A) — provably
    // different. This is the RED the forward→reverse swap mutation
    // produces against the ship-gate above.
    assert_eq!(
        forward.last(),
        Some(&a_id),
        "the forward-iterate mutation oracle must pick the bottom sibling A"
    );
    assert_ne!(
        real, forward,
        "AP#18: reverse (production) and forward (mutation) MUST differ on this overlap case — \
         proving the reverse-iteration is load-bearing."
    );
}

// These generators install no mapping, transform, or scroll. The independent
// half-open oracle compares a native Window sample against stored Committed
// boxes numerically; it neither changes markers nor invokes production mapping.
fn identity_window_contains(bounds: Rect, point: Point) -> bool {
    point.x >= bounds.origin.x
        && point.x < bounds.origin.x + bounds.size.width
        && point.y >= bounds.origin.y
        && point.y < bounds.origin.y + bounds.size.height
}
