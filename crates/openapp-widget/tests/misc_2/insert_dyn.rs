//! Integration tests for [`openapp_widget::WidgetArena::insert_dyn`]
//! (P1.5.4 — the object-safe insertion path that accepts a
//! `Box<dyn Widget>` and returns a `WidgetHandle<dyn Widget>`).
//!
//! Per the card AC #5 + #6, this binary asserts:
//!
//! - `insert_dyn` accepts a boxed trait-object widget and the resulting
//!   `WidgetId` resolves via `arena.get(id).is_some()` and the handle's
//!   `id()` matches.
//! - Behavior parity with the typed [`WidgetArena::insert<W: Widget>`]
//!   path: ids minted by either method are interchangeable, removable,
//!   and reachable through `arena.get(id)`.

use openapp_geo::Size;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

/// Minimal leaf widget mirroring `tests/arena_basic.rs`'s `Stub`. Used
/// to exercise the arena insertion path; the rendering / event bodies
/// are no-ops because these tests don't drive the runtime — they
/// exercise the arena's `insert_dyn` contract directly.
struct Stub;

impl Renderable for Stub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // intentionally empty
    }
}

impl Widget for Stub {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// AC #5 first bullet — `insert_dyn` accepts a `Box<dyn Widget>`,
/// returns a non-zero [`WidgetId`] reachable via `arena.get(id)`, and
/// the typed handle's `id()` matches the returned id. The dispatch
/// path uses the erased id as its key, so handle-to-id parity is the
/// load-bearing invariant.
#[test]
fn insert_dyn_accepts_a_boxed_trait_object() {
    let mut arena = WidgetArena::new();
    assert!(arena.is_empty());

    // Build the boxed trait object via an explicit `as Box<dyn Widget>`
    // upcast — confirms `insert_dyn`'s parameter type really is the
    // erased `Box<dyn Widget>` (not a generic / typed shape).
    let boxed: Box<dyn Widget> = Box::new(Stub);
    let (id, handle) = arena.insert_dyn(boxed);

    assert!(id.raw().get() > 0, "minted WidgetId must be non-zero");
    assert_eq!(arena.len(), 1);
    assert!(
        arena.get(id).is_some(),
        "inserted widget reachable via arena.get(id)"
    );
    assert_eq!(
        handle.id(),
        id,
        "WidgetHandle<dyn Widget>::id() matches the returned WidgetId"
    );

    // Removal round-trips through the same id-to-slot reverse map as
    // the typed `insert` path.
    let removed = arena.remove(id);
    assert!(removed.is_some(), "remove returns the boxed widget");
    assert!(arena.is_empty());
    assert!(arena.get(id).is_none(), "removed id no longer resolves");
}

/// `insert_dyn` and the typed `insert<W: Widget>` mint ids from the
/// same monotonic counter and store widgets in the same slotmap — so
/// ids minted by either path are mutually distinct and behave the same
/// under removal. Post-§43 parity fix, `insert` is pure sugar over
/// `insert_dyn` (ONE insertion semantics — the full wiring sequence;
/// see `conf_insert_parity_full_wiring.rs`), so the shared counter /
/// slotmap this test witnesses is a corollary of the delegation rather
/// than of a shared bare `insert_inner` helper.
#[test]
fn insert_and_insert_dyn_share_id_namespace() {
    let mut arena = WidgetArena::new();

    // Mint via the typed path.
    let (id_typed, handle_typed) = arena.insert(Box::new(Stub));

    // Mint via the erased path.
    let (id_dyn, handle_dyn) = arena.insert_dyn(Box::new(Stub));

    // Distinct ids (the shared monotonic counter advanced).
    assert_ne!(
        id_typed, id_dyn,
        "typed and dyn insertions mint distinct ids from the shared counter"
    );
    assert_eq!(arena.len(), 2);

    // Both handles round-trip to their original ids.
    assert_eq!(handle_typed.id(), id_typed);
    assert_eq!(handle_dyn.id(), id_dyn);

    // Both ids resolve to live widgets.
    assert!(arena.get(id_typed).is_some());
    assert!(arena.get(id_dyn).is_some());

    // Removing one leaves the other intact, regardless of insertion path.
    arena.remove(id_typed);
    assert_eq!(arena.len(), 1);
    assert!(arena.get(id_typed).is_none());
    assert!(arena.get(id_dyn).is_some());

    arena.remove(id_dyn);
    assert!(arena.is_empty());
}
