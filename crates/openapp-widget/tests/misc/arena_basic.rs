//! Integration tests for [`openapp_widget::WidgetArena`].
//!
//! Per P1.3 card AC #15 + AC #17 — exercises insert / get / remove
//! semantics + the typed-handle <-> opaque-id correspondence.

use openapp_geo::Size;
use openapp_signals::SignalScope;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

/// Minimal widget stub used to exercise the arena. The body methods are
/// never called by these tests (the card AC's #15/#17 exercise insert /
/// get / remove only). Bodies are no-ops — never `unimplemented!()`,
/// which would trip the `cargo clippy --all-targets` baseline if
/// accidentally promoted to `src/`.
struct Stub;

impl Renderable for Stub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // intentionally empty — never called by these tests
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

/// AC #15 — `WidgetArena::insert` returns a non-zero [`WidgetId`] and
/// the inserted widget is reachable via `arena.get(id)`.
#[test]
fn insert_then_get_returns_widget() {
    let mut arena = WidgetArena::new();
    assert!(arena.is_empty());
    assert_eq!(arena.len(), 0);

    let (id, _handle) = arena.insert(Box::new(Stub));
    // `WidgetId::raw()` returns `NonZeroU64`, which is non-zero by
    // construction; the assertion below confirms `from_raw` produced
    // the contract-described non-zero value (rather than a zero we
    // unsafely shoved through, which would be a slotmap bug).
    assert!(id.raw().get() > 0, "WidgetId must be non-zero");
    assert_eq!(arena.len(), 1);
    assert!(!arena.is_empty());
    assert!(arena.get(id).is_some());
}

/// AC #17 — `WidgetArena::remove` returns the widget on first call,
/// `None` on subsequent calls. Idempotent on missing ids.
#[test]
fn remove_then_get_returns_none() {
    let mut arena = WidgetArena::new();
    let (id, _handle) = arena.insert(Box::new(Stub));

    let removed = arena.remove(id);
    assert!(removed.is_some(), "first remove returns the widget");

    // Second call is a no-op.
    let again = arena.remove(id);
    assert!(again.is_none(), "second remove returns None");

    // get() also returns None for the removed id.
    assert!(arena.get(id).is_none());
    assert!(arena.is_empty());
}

/// AC #15 add-on — confirm the typed handle returned by `insert` carries
/// the same `WidgetId` the call returned. Used by FocusManager (P1.6)
/// and the runtime's typed lookups.
#[test]
fn handle_id_matches_returned_id() {
    let mut arena = WidgetArena::new();
    let (id, handle) = arena.insert(Box::new(Stub));
    assert_eq!(handle.id(), id);
}

/// Inserting two widgets mints distinct ids; both are independently
/// retrievable; removing one leaves the other intact. Belt-and-braces
/// over the basic round-trip tests.
#[test]
fn two_inserts_yield_distinct_ids() {
    let mut arena = WidgetArena::new();
    let (id_a, _) = arena.insert(Box::new(Stub));
    let (id_b, _) = arena.insert(Box::new(Stub));
    assert_ne!(id_a, id_b, "ids must be distinct across insertions");
    assert_eq!(arena.len(), 2);
    arena.remove(id_a);
    assert_eq!(arena.len(), 1);
    assert!(arena.get(id_a).is_none());
    assert!(arena.get(id_b).is_some());
}

/// `WidgetArena::default()` is `WidgetArena::new()`. Belt-and-braces.
#[test]
fn default_is_empty_arena() {
    let arena: WidgetArena = WidgetArena::default();
    assert!(arena.is_empty());
    let _scope = SignalScope::new();
}
