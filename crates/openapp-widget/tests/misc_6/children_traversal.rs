//! Integration tests for the P1.5.5 children-arena migration
//! (Q39 Path B / Staff Adj 7).
//!
//! Per the card AC #7, this binary asserts the canonical post-migration
//! shape exclusively against `openapp-widget`'s primitives:
//!
//! - `Widget::children(out)` populates `out` with the registered arena
//!   ids after `WidgetArena::insert_dyn` runs the
//!   `register_children` migration on a parent that owns inline
//!   children.
//! - Three-level nesting produces correctly-linked parent/child id
//!   relationships in the arena.
//! - Leaf widgets' `Widget::children` returns an empty vec
//!   post-insert (the no-op default impl is correct for any widget
//!   that owns no children).
//!
//! The test fixtures live inline so the assertions stay inside the
//! `openapp-widget` crate's dependency graph (the upstream Container/
//! Column/Row impls live in `openapp-widgets`, which depends on this
//! crate — putting the tests there would invert the dep direction).
//! `StubContainer` mirrors the production Container/Column/Row's
//! inline-buffer + child-id pair shape; the inline buffer drains
//! through `register_children` exactly as the production widgets do.

use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

// ─── Test fixtures ────────────────────────────────────────────────────

/// Leaf widget — no inline children, no children-id storage. Its
/// `Widget::children` falls through to the default no-op impl, which
/// is the canonical leaf shape post-P1.5.5.
struct StubLeaf;

impl Renderable for StubLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubLeaf {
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

/// Container-shaped fixture that mirrors the production
/// `openapp-widgets::Column` shape: an inline `Vec<Box<dyn Widget>>`
/// drained by the `register_children` hook into a `Vec<WidgetId>`.
/// `Widget::children` populates `out` from the post-registration ids
/// in declaration order.
struct StubContainer {
    /// Inline buffer; populated at construction by `.child(c)` and
    /// drained by `register_children` on insert.
    inline: Vec<Box<dyn Widget>>,
    /// Post-registration arena ids in declaration order.
    ids: Vec<WidgetId>,
}

impl StubContainer {
    fn new() -> Self {
        Self {
            inline: Vec::new(),
            ids: Vec::new(),
        }
    }

    fn child(mut self, c: impl Widget + 'static) -> Self {
        self.inline.push(Box::new(c));
        self
    }
}

impl Renderable for StubContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Mirror the canonical production shape from
        // `openapp-widgets::Column::register_children`: drain in
        // declaration order; recursion is structural — each child's
        // own `register_children` runs first via
        // `arena.insert_dyn`'s hook.
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.ids.push(id);
        }
    }
}

// ─── Tests ────────────────────────────────────────────────────────────

/// Container with two leaf children. After `arena.insert_dyn`, the
/// container reports both children's ids in declaration order, and
/// every id resolves in the arena.
#[test]
fn widget_children_returns_inserted_ids_for_column() {
    let mut arena = WidgetArena::new();

    // Pre-registration: container holds children inline; its
    // `Widget::children` returns empty (`ids` is empty).
    let pre = StubContainer::new().child(StubLeaf).child(StubLeaf);
    let mut pre_children: Vec<WidgetId> = Vec::new();
    pre.children(&mut pre_children);
    assert!(
        pre_children.is_empty(),
        "pre-registration container reports no child ids (the inline buffer is the source-of-truth until insert_dyn)"
    );

    // Insert. `insert_dyn` calls `register_children` BEFORE
    // allocating the parent's slot, so the children-first /
    // post-order arena population is the canonical behavior.
    let (parent_id, _h) = arena.insert_dyn(Box::new(pre));

    // Post-registration: container reports two ids in declaration
    // order; both ids resolve in the arena.
    let mut children: Vec<WidgetId> = Vec::new();
    arena
        .get(parent_id)
        .expect("parent id resolves immediately after insert")
        .children(&mut children);
    assert_eq!(
        children.len(),
        2,
        "parent.children contains both registered child ids (got {})",
        children.len()
    );
    for (i, child_id) in children.iter().enumerate() {
        assert!(
            arena.get(*child_id).is_some(),
            "child {i} (id={child_id:?}) resolves in the arena post-register"
        );
        assert_ne!(
            *child_id, parent_id,
            "child {i} (id={child_id:?}) does not collide with the parent id"
        );
    }
    assert_ne!(
        children[0], children[1],
        "the two children must have distinct ids"
    );

    // Stability: `Widget::children` is `&self` — repeat calls yield
    // the same ids.
    let mut children2: Vec<WidgetId> = Vec::new();
    arena
        .get(parent_id)
        .expect("parent still resolvable")
        .children(&mut children2);
    assert_eq!(
        children, children2,
        "Widget::children is read-only and yields the same ids on repeat call"
    );

    // Total arena: parent + 2 children = 3 widgets.
    assert_eq!(arena.len(), 3, "arena holds parent + two children");
}

/// Three-level nesting: outer `StubContainer` owns one inner
/// `StubContainer`, which owns one `StubLeaf`. Post-insert each level
/// reports the canonical parent → child link.
#[test]
fn widget_children_three_level_nesting_resolves_correctly() {
    let mut arena = WidgetArena::new();

    let outer = StubContainer::new().child(StubContainer::new().child(StubLeaf));

    let (outer_id, _h) = arena.insert_dyn(Box::new(outer));

    let mut outer_children: Vec<WidgetId> = Vec::new();
    arena
        .get(outer_id)
        .expect("outer id resolves")
        .children(&mut outer_children);
    assert_eq!(
        outer_children.len(),
        1,
        "outer container has exactly one child (the inner container)"
    );
    let inner_id = outer_children[0];

    let mut inner_children: Vec<WidgetId> = Vec::new();
    arena
        .get(inner_id)
        .expect("inner id resolves")
        .children(&mut inner_children);
    assert_eq!(
        inner_children.len(),
        1,
        "inner container has exactly one child (the leaf)"
    );
    let leaf_id = inner_children[0];

    let mut leaf_children: Vec<WidgetId> = Vec::new();
    arena
        .get(leaf_id)
        .expect("leaf id resolves")
        .children(&mut leaf_children);
    assert!(
        leaf_children.is_empty(),
        "leaf has no children (got {})",
        leaf_children.len()
    );

    assert_ne!(outer_id, inner_id);
    assert_ne!(inner_id, leaf_id);
    assert_ne!(outer_id, leaf_id);

    assert_eq!(arena.len(), 3, "three-level nesting populates three slots");
}

/// Leaf widget alone: `Widget::children` returns empty (default
/// trait impl). The leaf's `register_children` is a no-op; the
/// arena ends up holding just the leaf.
#[test]
fn widget_children_for_leaf_widget_is_empty() {
    let mut arena = WidgetArena::new();

    let (leaf_id, _h) = arena.insert_dyn(Box::new(StubLeaf));

    let mut children: Vec<WidgetId> = Vec::new();
    arena
        .get(leaf_id)
        .expect("leaf id resolves")
        .children(&mut children);
    assert!(
        children.is_empty(),
        "leaf widget reports zero children (got {})",
        children.len()
    );
    assert_eq!(arena.len(), 1, "single leaf insert yields a single slot");
}
