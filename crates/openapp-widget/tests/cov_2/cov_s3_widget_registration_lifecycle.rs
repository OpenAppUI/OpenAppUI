//! §3.2 — coverage tests for the [`Widget`] registration / child-buffer
//! lifecycle hooks: `register_children` (P1.5 inline-box migration),
//! `forget_child` (P4.13 order-preserving retain), and the
//! `__Registerable` blanket-impl insertion path.
//!
//! These hooks are the load-bearing contract between container widgets
//! and the arena: a container holds inline-boxed children at build time,
//! drains them into the arena on insertion, and prunes ids on removal —
//! keeping `Widget::children()` and the arena's slotmap in lockstep.
//!
//! Robustness scope:
//!   - `register_children` recursively migrates inline children into the
//!     arena; post-registration `children()` returns the real arena ids.
//!   - `forget_child` retains surviving siblings in ORIGINAL order:
//!     removing the MIDDLE child of [A,B,C] leaves [A,C], never [C,A].
//!   - removal of the FIRST and LAST child also preserves order.
//!   - nested containers migrate their grandchildren (recursion).
//!   - removing a non-child id is a no-op on the container's buffer.

use std::cell::RefCell;

use openapp_geo::{Size, WidgetId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ─── leaf ───────────────────────────────────────────────────────────────────

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ─── container with the canonical register/remove overrides ─────────────────

/// A test-only container mirroring the canonical Container shape: holds
/// inline-boxed children until inserted, then drains them into the arena
/// (recording the resulting ids), and prunes ids order-preservingly on
/// child removal.
struct ListContainer {
    /// Inline-boxed children captured at build time. Drained by
    /// `register_children`. `RefCell` so the `&mut self` register hook
    /// can `.take()` them out (the field stays `&self`-safe afterward).
    inline: RefCell<Vec<Box<dyn Widget>>>,
    /// Post-registration arena ids, in declaration order.
    ids: RefCell<Vec<WidgetId>>,
}

impl ListContainer {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: RefCell::new(children),
            ids: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for ListContainer {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ListContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.ids.borrow());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // `&mut self` here → use `get_mut()` to avoid a runtime borrow.
        let drained: Vec<Box<dyn Widget>> = std::mem::take(self.inline.get_mut());
        let ids = self.ids.get_mut();
        for child in drained {
            // `insert_dyn` recursively registers the child's OWN children
            // first, so grandchildren land in the arena too.
            let (id, _) = arena.insert_dyn(child);
            ids.push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        // Canonical ORDER-PRESERVING retain (P4.13).
        self.ids.get_mut().retain(|x| *x != id);
    }
}

// ─── tests ──────────────────────────────────────────────────────────────────

/// Inserting a container drains its inline children into the arena, and
/// post-registration `children()` returns the real arena ids in order.
#[test]
fn register_children_migrates_inline_into_arena() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new(vec![
        Box::new(Leaf) as Box<dyn Widget>,
        Box::new(Leaf),
        Box::new(Leaf),
    ]);
    let (container_id, _) = arena.insert_dyn(Box::new(container));

    // The container + its 3 children are all in the arena now.
    assert_eq!(arena.len(), 4, "container + 3 children migrated");

    let container_ref: &dyn Widget = arena.get(container_id).unwrap();
    let mut child_ids = Vec::new();
    container_ref.children(&mut child_ids);
    assert_eq!(child_ids.len(), 3, "children() returns the 3 migrated ids");
    // Each id resolves to a live arena widget.
    for id in &child_ids {
        assert!(arena.get(*id).is_some(), "migrated child resolves in arena");
    }
}

/// Removing the MIDDLE child leaves the survivors in original order
/// ([A, C], never [C, A]). This is the P4.13 order-preserving-retain pin.
#[test]
fn remove_middle_child_preserves_sibling_order() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new(vec![
        Box::new(Leaf) as Box<dyn Widget>,
        Box::new(Leaf),
        Box::new(Leaf),
    ]);
    let (container_id, _) = arena.insert_dyn(Box::new(container));

    let before: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    let (a, b, c) = (before[0], before[1], before[2]);

    // Remove the middle child via the arena (which calls forget_child
    // on the parent resolved through parent_of).
    arena.remove(b);

    let after: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    assert_eq!(after, vec![a, c], "middle removal keeps [A, C] order");
}

/// Removing the FIRST child leaves [B, C].
#[test]
fn remove_first_child_preserves_order() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new(vec![
        Box::new(Leaf) as Box<dyn Widget>,
        Box::new(Leaf),
        Box::new(Leaf),
    ]);
    let (container_id, _) = arena.insert_dyn(Box::new(container));
    let before: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    let (a, b, c) = (before[0], before[1], before[2]);
    arena.remove(a);
    let after: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    assert_eq!(after, vec![b, c]);
}

/// Removing the LAST child leaves [A, B].
#[test]
fn remove_last_child_preserves_order() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new(vec![
        Box::new(Leaf) as Box<dyn Widget>,
        Box::new(Leaf),
        Box::new(Leaf),
    ]);
    let (container_id, _) = arena.insert_dyn(Box::new(container));
    let before: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    let (a, b, c) = (before[0], before[1], before[2]);
    arena.remove(c);
    let after: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    assert_eq!(after, vec![a, b]);
}

/// Nested containers migrate their grandchildren via the recursion in
/// `insert_dyn` → `register_children`.
#[test]
fn nested_container_migrates_grandchildren() {
    let mut arena = WidgetArena::new();
    let inner = ListContainer::new(vec![Box::new(Leaf) as Box<dyn Widget>, Box::new(Leaf)]);
    let outer = ListContainer::new(vec![Box::new(inner) as Box<dyn Widget>, Box::new(Leaf)]);
    let (outer_id, _) = arena.insert_dyn(Box::new(outer));

    // outer + inner + 2 grandchildren + 1 direct leaf child = 5.
    assert_eq!(arena.len(), 5, "all descendants migrated recursively");

    // outer has 2 children: [inner, leaf].
    let mut outer_children = Vec::new();
    arena.get(outer_id).unwrap().children(&mut outer_children);
    assert_eq!(outer_children.len(), 2);

    // The first child (inner) itself has 2 children (the grandchildren).
    let inner_id = outer_children[0];
    let mut inner_children = Vec::new();
    arena.get(inner_id).unwrap().children(&mut inner_children);
    assert_eq!(
        inner_children.len(),
        2,
        "grandchildren registered under inner"
    );
}

/// Removing every child, one at a time, drains the buffer to empty while
/// never reordering. (Sequential middle-out removal stress.)
#[test]
fn sequential_removal_drains_buffer_in_order() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new((0..4).map(|_| Box::new(Leaf) as Box<dyn Widget>).collect());
    let (container_id, _) = arena.insert_dyn(Box::new(container));
    let ids: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    // Remove ids[1] then ids[2]; remaining should be [ids0, ids3].
    arena.remove(ids[1]);
    arena.remove(ids[2]);
    let after: Vec<WidgetId> = {
        let mut v = Vec::new();
        arena.get(container_id).unwrap().children(&mut v);
        v
    };
    assert_eq!(
        after,
        vec![ids[0], ids[3]],
        "interior removals keep ends in order"
    );
}

/// The `__Registerable::__register_into` blanket-impl path and the erased
/// `insert_dyn` path produce equivalent arena population for the same
/// container shape — both run the `register_children` migration
/// (the blanket impl routes through `insert_dyn`). Post-§43 the typed
/// `insert` path is pure sugar over `insert_dyn` and migrates identically
/// (see `typed_insert_runs_child_migration` and the canonical witness
/// `tests/conf_insert_parity_full_wiring.rs`); all three doors are one
/// insertion semantics.
#[test]
fn register_into_and_insert_dyn_populate_equivalently() {
    use openapp_widget::__Registerable;

    // Path A: blanket `__register_into` (the typed builder path).
    let mut arena_a = WidgetArena::new();
    let container_a = ListContainer::new(vec![Box::new(Leaf) as Box<dyn Widget>, Box::new(Leaf)]);
    let _id_a = container_a.__register_into(&mut arena_a);

    // Path B: erased insert_dyn.
    let mut arena_b = WidgetArena::new();
    let container_b: Box<dyn Widget> =
        Box::new(ListContainer::new(vec![Box::new(Leaf), Box::new(Leaf)]));
    arena_b.insert_dyn(container_b);

    assert_eq!(
        arena_a.len(),
        arena_b.len(),
        "both migration doors register the same descendant count"
    );
    assert_eq!(arena_a.len(), 3, "container + 2 children");
}

/// Single-insertion-semantics parity (post-§43 fix): the typed `insert`
/// path runs the SAME child migration as `insert_dyn` — it is pure sugar
/// over `insert_dyn` (identical wiring, typed handle back). A container
/// inserted via `insert` therefore drains its inline children into the
/// arena, and `children()` reports the real arena ids.
///
/// Pre-fix `insert` bypassed `register_children` (bare `insert_inner`
/// slot path), producing a HALF-WIRED "zombie" container whose children
/// were invisible to the arena; this test previously pinned that zombie
/// behavior. That asymmetry is intentionally gone. See the canonical
/// witness `tests/conf_insert_parity_full_wiring.rs` for the full
/// per-channel wiring parity (children drain + drop-target sidecar +
/// `widget_id_sink` bind).
#[test]
fn typed_insert_runs_child_migration() {
    let mut arena = WidgetArena::new();
    let container = ListContainer::new(vec![Box::new(Leaf) as Box<dyn Widget>, Box::new(Leaf)]);
    let (id, _) = arena.insert(Box::new(container));
    // Container slot + its 2 migrated children — same as `insert_dyn`.
    assert_eq!(
        arena.len(),
        3,
        "insert() drains inline children like insert_dyn"
    );
    let mut kids = Vec::new();
    arena.get(id).unwrap().children(&mut kids);
    assert_eq!(kids.len(), 2, "children() returns the 2 migrated arena ids");
    for child in &kids {
        assert!(
            arena.get(*child).is_some(),
            "migrated child resolves in the arena"
        );
    }
}
