//! **P4.13 COVERAGE PROBE — layout/unit.**
//!
//! POSITIVE-PATH correctness probe for the arena-removal × container-
//! children-readback seam:
//!
//!   `WidgetArena::remove(id)` (`crates/openapp-widget/src/arena.rs:1101`)
//!   followed by the parent's `Widget::children()` readback
//!   (`crates/openapp-widget/src/widget.rs` default + the per-container
//!   override that re-emits its registered `Vec<WidgetId>`).
//!
//! # The property under test
//!
//! Declare a container with children **[A, B, C]**, insert it (so the
//! `register_children` hook mints the three child ids into the
//! container's id buffer in declaration order), then **remove the
//! MIDDLE sibling B** from the arena. The probe asserts the container's
//! post-removal children list reflects the survivors in their original
//! relative order with NO stale removed id:
//!
//! 1. `parent.children()` no longer contains B.
//! 2. `parent.children()` still contains A and C, in that original
//!    relative order (A before C).
//! 3. `arena.get(B) == None` (the slotmap slot + reverse-map dropped).
//!
//! Expected CORRECT behavior: survivors `[A, C]` in original relative
//! order; B absent from the children list; `arena.get(B) == None`.
//!
//! # Why this is band-aid-immune (meaningful, not vacuous)
//!
//! Three distinct child ids are minted; the removed one is the MIDDLE
//! sibling, so a correct prune must (a) drop exactly B and (b) keep A
//! BEFORE C — a list that merely truncated, or that reordered, or that
//! retained a stale B, fails. The order assertion uses the index of A
//! vs C within the post-removal list, so a survivor set that is
//! present-but-reordered is also caught. None of the assertions is
//! trivially true on an empty/identity list.
//!
//! # DEDUP (checked against the existing suite)
//!
//! - `children_traversal.rs` (same crate) covers the INITIAL declaration
//!   order of `Widget::children()` only — it never removes anything, so
//!   it cannot witness the survivor-order-after-removal property.
//! - `seam_d9_l3_widget_arena_on_remove_audit.rs` (openapp-widgets)
//!   audits SINGLE-widget insert→remove idempotency (`remove` returns
//!   `Some` then `None`; `get` → `None`) per widget; it never reads a
//!   parent's `children()` after removing one of several siblings.
//! - `arena_basic.rs` / `insert_dyn.rs` cover `remove` Some/None
//!   idempotency and "removing one of two leaves the other retrievable"
//!   — but via `arena.get`, NOT via the parent's `children()` list, and
//!   never with a MIDDLE sibling whose removal must preserve A-before-C.
//!
//! No existing test asserts that the post-removal `children()` list
//! keeps the survivors in original relative order without the removed
//! id. This probe fills that true gap.
//!
//! # Outcome semantics (per P4.13 hard rules)
//!
//! GREEN if the container's children readback is pruned on arena
//! removal. If it FAILS — i.e. the container's `Vec<WidgetId>` is NOT
//! pruned when its child's arena slot is removed, leaving a stale id in
//! `children()` — that is a VALID NEW RED witness (the container-owned
//! child-id buffer and the arena slotmap can drift). It is recorded
//! honestly; NOT fixed, NOT weakened, NOT `#[ignore]`d.
//!
//! The StubContainer/StubLeaf fixtures mirror the canonical production
//! Container/Column/Row shape exactly as `children_traversal.rs`
//! establishes (inline `Vec<Box<dyn Widget>>` drained by
//! `register_children` into a `Vec<WidgetId>`; `children()` re-emits
//! that buffer in declaration order). The fixtures live inline so the
//! assertions stay inside `openapp-widget`'s dependency graph.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

// ─── Test fixtures (canonical children_traversal.rs shape) ─────────────

/// Leaf widget — no inline children, default no-op `children`.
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

/// Container-shaped fixture mirroring `openapp-widgets::Column`: an
/// inline `Vec<Box<dyn Widget>>` drained by `register_children` into
/// a `Vec<WidgetId>`; `children()` re-emits that buffer in declaration
/// order.
struct StubContainer {
    inline: Vec<Box<dyn Widget>>,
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
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.ids.push(id);
        }
    }

    // Mirrors the canonical production Column/Row/Container override:
    // an order-preserving retain that drops exactly the removed id from
    // the owned child-id buffer, keeping surviving siblings in their
    // original relative order. Driven by `WidgetArena::remove` via the
    // `parent_of` reverse map.
    fn forget_child(&mut self, id: WidgetId) {
        self.ids.retain(|x| *x != id);
    }
}

// ─── Probe ─────────────────────────────────────────────────────────────

/// **P4.13 cov children-order-preserved-after-middle-remove** —
/// removing the middle sibling B from the arena leaves the parent's
/// `children()` as the survivors `[A, C]` in original relative order,
/// with B absent and `arena.get(B) == None`.
#[test]
fn children_order_preserved_after_removing_middle_sibling() {
    let mut arena = WidgetArena::new();

    // Container with three leaf children [A, B, C].
    let container = StubContainer::new()
        .child(StubLeaf) // A
        .child(StubLeaf) // B (the middle sibling to remove)
        .child(StubLeaf); // C

    let (parent_id, _h) = arena.insert_dyn(Box::new(container));

    // Capture the post-insert children in declaration order: [A, B, C].
    let mut declared: Vec<WidgetId> = Vec::new();
    arena
        .get(parent_id)
        .expect("parent resolves immediately after insert")
        .children(&mut declared);
    assert_eq!(
        declared.len(),
        3,
        "setup precondition: container declares exactly three children (got {})",
        declared.len()
    );
    let id_a = declared[0];
    let id_b = declared[1];
    let id_c = declared[2];
    // Distinct ids — defeats any vacuity from id aliasing.
    assert_ne!(id_a, id_b, "A and B must be distinct ids");
    assert_ne!(id_b, id_c, "B and C must be distinct ids");
    assert_ne!(id_a, id_c, "A and C must be distinct ids");
    // All three resolve before removal.
    assert!(arena.get(id_a).is_some(), "A resolves before removal");
    assert!(arena.get(id_b).is_some(), "B resolves before removal");
    assert!(arena.get(id_c).is_some(), "C resolves before removal");

    // ── Remove the MIDDLE sibling B from the arena. ──
    let removed = arena.remove(id_b);
    assert!(
        removed.is_some(),
        "removing the middle sibling B returns the boxed widget"
    );
    drop(removed);

    // (3) The arena slot + reverse-map for B are gone.
    assert!(
        arena.get(id_b).is_none(),
        "post-remove: arena.get(B) is None — the slotmap slot + id_to_slot entry dropped"
    );
    // Siblings A and C remain independently retrievable in the arena.
    assert!(
        arena.get(id_a).is_some(),
        "post-remove: sibling A still resolves in the arena"
    );
    assert!(
        arena.get(id_c).is_some(),
        "post-remove: sibling C still resolves in the arena"
    );

    // ── Re-read the parent's children() after the removal. ──
    let mut survivors: Vec<WidgetId> = Vec::new();
    arena
        .get(parent_id)
        .expect("parent still resolves after removing a child")
        .children(&mut survivors);

    // (1) B is absent from the children list.
    assert!(
        !survivors.contains(&id_b),
        "post-remove: parent.children() must NOT contain the removed middle id B \
         (got {survivors:?}). A stale B here means the container's child-id buffer \
         was not pruned when B's arena slot was removed (arena/container drift)."
    );

    // (2) A and C are still present...
    let pos_a = survivors.iter().position(|&id| id == id_a);
    let pos_c = survivors.iter().position(|&id| id == id_c);
    assert!(
        pos_a.is_some(),
        "post-remove: parent.children() must still contain surviving sibling A (got {survivors:?})"
    );
    assert!(
        pos_c.is_some(),
        "post-remove: parent.children() must still contain surviving sibling C (got {survivors:?})"
    );

    // (2 cont.) ...in their ORIGINAL relative order (A before C).
    assert!(
        pos_a.unwrap() < pos_c.unwrap(),
        "post-remove: surviving A must precede surviving C in the children list \
         (original relative order preserved); got A@{:?} C@{:?} in {survivors:?}",
        pos_a,
        pos_c
    );

    // The children list is exactly the two survivors (no extra/stale ids).
    assert_eq!(
        survivors,
        vec![id_a, id_c],
        "post-remove: parent.children() is exactly [A, C] — survivors in original \
         relative order, no removed/stale id"
    );
}
