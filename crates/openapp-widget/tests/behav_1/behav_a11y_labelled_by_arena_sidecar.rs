//! **The label-association edge lives in the arena** (card `w5-08`; it
//! replaced a11y-default-names Card H's `Popup` forward).
//!
//! The edge (the web's `<label for=…>`) used to be stored IN the widget
//! through a hook pair. A wrapper (`Popup<W>` re-publishing its pre-drain
//! content under its own id) had to forward the pair, a widget that did not
//! override it silently dropped the edge, and nothing pruned it when its
//! label was removed. The arena's labelled_by sidecar holds it now for ANY
//! widget, and `remove` prunes it both ways.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widget::{AccessibilityNode, PaintCtx, Popup, Renderable, Widget, WidgetArena};

/// A widget with NO relation storage of its own.
struct Bare;

impl Renderable for Bare {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Bare {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(openapp_a11y::AxRole::TextField).with_value(Some(String::new())),
        )
    }
}

/// Any widget, a `Popup` wrapper included, carries the edge: the arena holds
/// it, with no forward and no per-widget field.
#[test]
fn any_widget_carries_the_label_edge_in_the_arena() {
    let mut arena = WidgetArena::new();
    let (popup, _) = arena.insert_dyn(Box::new(Popup::new(Bare)));
    let (bare, _) = arena.insert_dyn(Box::new(Bare));
    let (label, _) = arena.insert_dyn(Box::new(Bare));
    assert_eq!(
        arena.accessibility_labelled_by_of(popup),
        None,
        "no edge before wiring"
    );
    arena.set_accessibility_labelled_by(popup, label);
    arena.set_accessibility_labelled_by(bare, label);
    assert_eq!(arena.accessibility_labelled_by_of(popup), Some(label));
    assert_eq!(
        arena.accessibility_labelled_by_of(bare),
        Some(label),
        "a widget with no relation storage of its own still carries the edge"
    );
}

/// **The edge is pruned both ways on remove** (W2). Removing the LABEL drops
/// every edge that names it; removing the TARGET drops its own edge. No
/// dangling id stays in the sidecar (the widget-stored edge survived its
/// label forever).
///
/// RED before w5-08's pruning: the sidecar kept the edge to the removed label.
#[test]
fn removing_the_label_or_the_target_prunes_the_edge() {
    let mut arena = WidgetArena::new();
    let (a, _) = arena.insert_dyn(Box::new(Bare));
    let (b, _) = arena.insert_dyn(Box::new(Bare));
    let (label, _) = arena.insert_dyn(Box::new(Bare));
    arena.set_accessibility_labelled_by(a, label);
    arena.set_accessibility_labelled_by(b, label);
    let _ = arena.remove(label);
    assert_eq!(
        (
            arena.accessibility_labelled_by_of(a),
            arena.accessibility_labelled_by_of(b)
        ),
        (None, None),
        "removing the label must drop every edge that names it"
    );
    let (label2, _) = arena.insert_dyn(Box::new(Bare));
    arena.set_accessibility_labelled_by(a, label2);
    let _ = arena.remove(a);
    assert_eq!(
        arena.accessibility_labelled_by_of(a),
        None,
        "removing the target must drop its own edge"
    );
}
