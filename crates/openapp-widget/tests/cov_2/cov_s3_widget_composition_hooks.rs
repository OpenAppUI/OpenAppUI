//! §3.2 — coverage + edge-case tests for the [`Widget`] composition +
//! framework-metadata hooks (ARCHITECTURE.md §3.2:130–189): `children`,
//! `style`, `accessibility`, `transform`, `type_name`, the `Any` upcast, and
//! the family of `#[doc(hidden)]` lazy hooks whose DEFAULT shape is the
//! load-bearing leaf-widget contract.
//!
//! These hooks are mostly tested only INDIRECTLY (through the runtime /
//! arena). Here we exercise them DIRECTLY on a `&dyn Widget` so the
//! default impls + a representative container override are pinned for
//! breadth + mutation-resistance:
//!   - leaf-widget defaults: `children` empty, `style_properties` None,
//!     `accessibility` None, `transform` == IDENTITY, `type_name` from
//!     `std::any::type_name`, every `__`-lazy hook returns its no-op
//!     default (None / false / empty Vec).
//!   - the `Any` supertrait upcast downcasts back to the concrete type (the P2.10 bridge).
//!   - a container override of `children` enumerates child ids in
//!     declaration order.
//!   - `type_name` override returns the custom string.
//!   - `transform` non-identity is reported back faithfully.
//!
//! No signal runtime is touched, so these run inline (no worker thread).

use openapp_geo::{Affine, Size, WidgetId};
use openapp_platform::{CursorIcon, EventResult, UiEvent};
use openapp_widget::WidgetInternals;
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget, WidgetArena,
};

// ─── a minimal leaf widget that uses ALL the defaults ───────────────────────

struct LeafWidget;
impl Renderable for LeafWidget {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LeafWidget {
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

// ─── a widget that overrides the metadata hooks ─────────────────────────────

struct RichWidget {
    props: openapp_widget::StyleProps,
    children: Vec<WidgetId>,
    xform: Affine,
}
impl Renderable for RichWidget {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RichWidget {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn cursor_icon(
        &self,
        _local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.children);
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("rich".to_string())))
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_xform = self.xform;
            openapp_widget::MappingValue::computed(move |_bounds| input_xform)
        })
    }
    fn type_name(&self) -> &'static str {
        "RichWidget(custom)"
    }
}

// ─── leaf-default tests ─────────────────────────────────────────────────────

#[test]
fn leaf_children_default_is_empty() {
    let w = LeafWidget;
    let mut out = Vec::new();
    Widget::children(&w, &mut out);
    assert!(out.is_empty(), "leaf widget has no children");
}

// Re-pointed by card `container-opacity`: a node's per-node style is its
// `StyleProps` (`style_properties`); the `style_override` overlay is retired.
#[test]
fn leaf_style_default_is_none() {
    let w = LeafWidget;
    assert!(Widget::style_properties(&w).is_none());
}

#[test]
fn leaf_accessibility_default_is_none() {
    let w = LeafWidget;
    assert!(
        Widget::accessibility(&w).is_none(),
        "leaf skips the a11y tree"
    );
}

#[test]
fn leaf_transform_default_is_identity() {
    let w = LeafWidget;
    assert_eq!(
        Widget::mapping(&w)
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::<openapp_geo::space::Committed>::default()
            )
            .transform,
        Affine::IDENTITY,
        "leaf widgets paint with the identity transform"
    );
}

#[test]
fn leaf_type_name_default_uses_std_any() {
    let w = LeafWidget;
    let tn = Widget::type_name(&w);
    assert!(
        tn.ends_with("LeafWidget"),
        "default type_name comes from std::any::type_name (got {tn:?})"
    );
}

#[test]
fn interactive_cursor_icon_default_is_none() {
    let w = LeafWidget;
    assert!(
        Widget::cursor_icon(&w, openapp_geo::space::Point::new(0.0, 0.0)).is_none(),
        "default cursor_icon inherits (None)"
    );
}

#[test]
fn interactive_is_focusable_default_is_false() {
    let w = LeafWidget;
    assert!(!Widget::is_focusable(&w));
}

#[test]
fn leaf_lazy_hooks_return_noop_defaults() {
    let w = LeafWidget;
    // All the `#[doc(hidden)]` lazy hooks default to None / false on a
    // leaf. These defaults are the load-bearing contract — a container
    // that forgets to override `children` should still be inert here.
    // (`Widget::register_findable` — the first-class successor to the
    // former `__findable_id` getter — defaults to `None`; it is covered
    // through the arena insert path, not here, since it now takes a
    // `&mut dyn FindableRegistry` + the canonical id.)
    assert!(!w.activates_on_space_enter());
    assert!(w.popup_anchor_for_overlay_paint().is_none());
    assert!(w.popup_anchor_target_for_overlay_paint().is_none());
}

#[test]
fn leaf_structural_placement_default_is_none() {
    // Taffy model: the `structural_placement` default returns `None` (no
    // per-child placement → the runtime's connected solve places children).
    // This is the successor to the retired `__lay_out_children` "empty Vec"
    // default — a leaf that overrides nothing contributes no placement.
    let w = LeafWidget;
    assert!(
        w.structural_placement(
            openapp_geo::LayoutDirection::Ltr,
            &openapp_style::ComputedStyle::root_default(),
            Size {
                width: 10.0,
                height: 10.0,
            },
            &[],
        )
        .is_none(),
        "leaf default contributes no structural placement"
    );
}

// ─── Any-supertrait downcast bridge (P2.10) ─────────────────────────────────

#[test]
fn as_any_downcasts_back_to_concrete_type() {
    let w = LeafWidget;
    let any = &w as &dyn ::std::any::Any;
    assert!(
        any.downcast_ref::<LeafWidget>().is_some(),
        "the Any upcast must expose the concrete type for the FindableRegistry bridge"
    );
    // And it must NOT downcast to a different type.
    assert!(any.downcast_ref::<RichWidget>().is_none());
}

#[test]
fn as_any_downcast_through_dyn_widget() {
    // The canonical call site: arena stores `Box<dyn Widget>`, the bridge
    // downcasts `&dyn Widget` → concrete via the `Any` supertrait upcast.
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(LeafWidget));
    let w: &dyn Widget = arena.get(id).expect("widget present");
    let concrete = (w as &dyn ::std::any::Any).downcast_ref::<LeafWidget>();
    assert!(
        concrete.is_some(),
        "downcast through &dyn Widget must succeed"
    );
}

// ─── metadata override tests ────────────────────────────────────────────────

#[test]
fn children_enumeration_preserves_declaration_order() {
    let mut arena = WidgetArena::new();
    let (a, _) = arena.insert(Box::new(LeafWidget));
    let (b, _) = arena.insert(Box::new(LeafWidget));
    let (c, _) = arena.insert(Box::new(LeafWidget));
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![a, b, c],
        xform: Affine::IDENTITY,
    };
    let mut out = Vec::new();
    Widget::children(&rich, &mut out);
    assert_eq!(out, vec![a, b, c], "children must be enumerated in order");
}

#[test]
fn style_properties_returns_the_declared_storage() {
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: Affine::IDENTITY,
    };
    assert!(Widget::style_properties(&rich).is_some());
}

#[test]
fn accessibility_override_returns_node() {
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: Affine::IDENTITY,
    };
    let node = Widget::accessibility(&rich).expect("a11y node present");
    assert_eq!(node.role, AxRole::Button);
}

#[test]
fn transform_override_reported_faithfully() {
    let t = Affine::translate(3.0, 5.0);
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: t,
    };
    assert_eq!(
        Widget::mapping(&rich)
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::<openapp_geo::space::Committed>::default()
            )
            .transform,
        t
    );
    assert_ne!(
        Widget::mapping(&rich)
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::<openapp_geo::space::Committed>::default()
            )
            .transform,
        Affine::IDENTITY
    );
}

#[test]
fn type_name_override_returns_custom_string() {
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: Affine::IDENTITY,
    };
    assert_eq!(Widget::type_name(&rich), "RichWidget(custom)");
}

#[test]
fn interactive_overrides_reported() {
    let rich = RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: Affine::IDENTITY,
    };
    assert!(Widget::is_focusable(&rich));
    assert_eq!(
        Widget::cursor_icon(&rich, openapp_geo::space::Point::new(1.0, 1.0)),
        Some(CursorIcon::Pointer)
    );
}

/// `type_name` resolves correctly THROUGH a `&dyn Widget` trait object —
/// the devtools / dispatch-span call site. (dispatch.rs reads
/// `widget.type_name()` off the erased trait object.)
#[test]
fn type_name_through_dyn_widget() {
    let mut arena = WidgetArena::new();
    let (leaf_id, _) = arena.insert(Box::new(LeafWidget));
    let (rich_id, _) = arena.insert(Box::new(RichWidget {
        props: openapp_widget::StyleProps::default(),
        children: vec![],
        xform: Affine::IDENTITY,
    }));
    let leaf: &dyn Widget = arena.get(leaf_id).unwrap();
    let rich: &dyn Widget = arena.get(rich_id).unwrap();
    assert!(leaf.type_name().ends_with("LeafWidget"));
    assert_eq!(rich.type_name(), "RichWidget(custom)");
}
