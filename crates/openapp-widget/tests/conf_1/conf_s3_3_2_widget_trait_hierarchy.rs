//! §3.2 CONFORMANCE — the `Widget` trait hierarchy + documented defaults.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:175–303`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! pub trait Widget: Renderable + std::any::Any {
//!     fn children(&self, out: &mut Vec<WidgetId>) { let _ = out; }   // leaf: no-op
//!     fn style_properties(&self) -> Option<&StyleProps>;              // required
//!     fn accessibility(&self) -> Option<AccessibilityNode> { None }
//!     fn transform(&self) -> Affine { Affine::IDENTITY }
//!     fn type_name(&self) -> &'static str { std::any::type_name::<Self>() }
//!     ...
//! }
//! ```
//!
//! GREEN conformance tests — the code at
//! `crates/openapp-widget/src/widget.rs:91–303` matches the doc contract.
//! The supertrait bound is proven structurally (a generic fn bounded
//! `Widget` that uses `Renderable`, folded-interaction, and `Any` methods through
//! the same type). The documented defaults are pinned on a fixture that
//! overrides NONE of them.

use openapp_geo::{Affine, WidgetId};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget};

/// A bare leaf widget that overrides NONE of the `Widget` methods. The
/// `&dyn Widget -> &dyn Any` upcast is now a Rust 1.86 language feature
/// (enabled by the `Widget: Any` supertrait, ARCH §3.2:263), so no method
/// override is required. Every `Widget` method exercises the spec'd DEFAULT.
struct BareLeaf;

impl Renderable for BareLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BareLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Structural proof of the `Widget: Renderable +
/// std::any::Any` supertrait bound (ARCH §3.2:175). This fn body calls a
/// `Renderable` method, a folded-interaction method, and `Any::type_id` on the
/// same `&dyn Widget` — only possible if all three are supertraits.
fn exercise_supertraits(w: &dyn Widget) -> (bool, std::any::TypeId) {
    // Renderable supertrait — `&dyn Widget` satisfies a `Renderable` bound.
    fn renderable<R: Renderable + ?Sized>(_: &R) {}
    renderable(w);
    // Folded interaction method (former `Interactive`, now on Widget) — reachable through &dyn Widget.
    let focusable = Widget::is_focusable(w);
    // Any supertrait — `type_id` is only callable because `Widget: Any`.
    let tid = std::any::Any::type_id(w as &dyn ::std::any::Any);
    (focusable, tid)
}

/// §3.2:175 — `Widget: Renderable + std::any::Any` (interaction folded in). All three
/// trait surfaces are reachable through `&dyn Widget`.
#[test]
fn widget_extends_renderable_interactive_and_any() {
    let leaf = BareLeaf;
    let (focusable, tid) = exercise_supertraits(&leaf);
    assert!(
        !focusable,
        "folded interaction method (former Interactive) reachable through &dyn Widget"
    );
    assert_eq!(
        tid,
        std::any::TypeId::of::<BareLeaf>(),
        "ARCH §3.2:175/263 — Any supertrait language upcast resolves the \
         concrete widget type"
    );
}

/// §3.2:203 — `Widget::children` DEFAULTS to no-op (leaf widget: pushes
/// nothing onto `out`).
#[test]
fn widget_children_defaults_to_empty() {
    let leaf = BareLeaf;
    let mut out: Vec<WidgetId> = Vec::new();
    leaf.children(&mut out);
    assert!(
        out.is_empty(),
        "ARCH §3.2:203 — Widget::children default is a no-op for leaf widgets"
    );
}

/// §3.2:206 — a node's per-node style declaration is its `StyleProps`
/// ([`Widget::style_properties`], REQUIRED: every widget states whether it
/// carries instance properties). A node without instance properties declares
/// `None`. (Re-pointed by card `container-opacity`: the `style_override`
/// `Style` overlay this arm pinned as "defaults to `None`" is retired.)
#[test]
fn widget_style_defaults_to_none() {
    let leaf = BareLeaf;
    let s: Option<&openapp_widget::StyleProps> = leaf.style_properties();
    assert!(
        s.is_none(),
        "ARCH §3.2:206 — a widget without instance style properties declares None"
    );
}

/// §3.2:215 — `Widget::accessibility` DEFAULTS to `None`.
#[test]
fn widget_accessibility_defaults_to_none() {
    let leaf = BareLeaf;
    let node: Option<AccessibilityNode> = leaf.accessibility();
    assert!(
        node.is_none(),
        "ARCH §3.2:215 — Widget::accessibility default returns None \
         (skip in the AX tree)"
    );
}

/// §3.2:220 — `Widget::transform` DEFAULTS to `Affine::IDENTITY`.
#[test]
fn widget_transform_defaults_to_identity() {
    let leaf = BareLeaf;
    let t: Affine = leaf
        .mapping()
        .resolve(
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::space::Rect::default(),
        )
        .transform;
    assert_eq!(
        t,
        Affine::IDENTITY,
        "ARCH §3.2:220 — Widget::transform default is Affine::IDENTITY"
    );
    assert!(
        t.is_identity(),
        "ARCH §3.2:220 — the default transform is the identity matrix"
    );
}

/// §3.2:223 — `Widget::type_name` DEFAULTS to `std::any::type_name::<Self>()`.
#[test]
fn widget_type_name_defaults_to_std_type_name() {
    let leaf = BareLeaf;
    let name = leaf.type_name();
    assert_eq!(
        name,
        std::any::type_name::<BareLeaf>(),
        "ARCH §3.2:223 — Widget::type_name default = std::any::type_name::<Self>()"
    );
    assert!(
        name.contains("BareLeaf"),
        "ARCH §3.2:223 — the default type_name names the concrete widget type"
    );
}
