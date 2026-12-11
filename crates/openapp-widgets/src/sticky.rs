//! [`Sticky`] — the ergonomic consumer surface for STICKY-ON-SCROLL (v1).
//!
//! One wrapper call ≈ CSS `position: sticky; top: 0`. Wrap any child in
//! [`sticky`] (the free fn) or [`Sticky::new`] and, inside the nearest
//! enclosing scroll viewport (a [`crate::ScrollArea`]), the wrapped subtree
//! scrolls with the content until its top reaches the viewport top, then PINS
//! there while the content continues to scroll under it — clamped to its
//! parent's bounds (containing-block push-out: an arriving next section pushes
//! the pinned header out with it).
//!
//! # Relationship to the runtime mechanism
//!
//! `Sticky` carries NO pin logic of its own — it is a transparent, child-sized
//! pass-through box (paints nothing, hit-tests through to the child) whose sole
//! contribution is the first-class [`openapp_widget::Widget::mapping`]
//! declaration returning `Some(StickyEdge::Top)`. The whole pin/z-order/
//! hit-test/damage mechanism lives in the runtime paint-walk
//! (`openapp_widget::runtime`, `hit_test`, damage-map — the sticky-on-scroll v1
//! commit) and keys ENTIRELY off that `sticky_edge()` reader. So `sticky(child)`
//! inside a `ScrollArea` is fully wired the moment this wrapper exists: the
//! runtime defers + pins any node whose `sticky_edge()` is `Some`.
//!
//! # v1 surface (deliberately minimal)
//!
//! - [`sticky`] free fn + [`Sticky::new`] — no edge parameter. v1 pins the TOP
//!   edge only; [`openapp_widget::StickyEdge`] is `#[non_exhaustive]`, so a
//!   future `sticky_bottom(...)` / an edge-taking constructor can be added
//!   without a breaking change.
//! - No scroll ancestor ⇒ NO-OP: the wrapped child paints/hit-tests
//!   byte-identically to a plain child (CSS `position: sticky` outside a scroll
//!   container degrades to static). See the `sticky_edge()` rustdoc.
//!
//! # House pattern (transparent-box + first-class hook)
//!
//! This is the single-child transparent-FILL-wrapper shape
//! (`openapp_widget::reactive::ReactiveBranch` / `Dynamic` / `Container`
//! post-registration): the arena owns the child by [`WidgetId`]; the runtime's
//! `paint_subtree` / hit-test / layout recursions descend into it via
//! [`openapp_widget::Widget::children`]. `Sticky` does NOT forward every
//! `Widget` method — only the child-plumbing (`children` /
//! `register_children` / `forget_child`) plus the `sticky_edge()` hook.

use openapp_geo::WidgetId;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Sizable, StickyEdge, Widget, WidgetArena};

use openapp_widget::ChildSlot;

/// A transparent single-child wrapper that declares its subtree STICKY (top
/// edge) inside the nearest enclosing scroll viewport — the ergonomic
/// consumer surface for the sticky-on-scroll v1 runtime mechanism.
///
/// Construct via [`sticky`] (the free fn) or [`Sticky::new`]. See the
/// module-level docs for the mechanism, the no-scroll-ancestor no-op, and the
/// v1 top-edge-only restriction.
pub struct Sticky {
    /// Declarative sizing overrides (`.width()`/`.height()`/`.fill()` …)
    /// folded into this node's `LayoutStyle` via the `Sizable` trait.
    sizing: LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
}

impl Sticky {
    /// Wrap `child` so its subtree pins to the viewport top when scrolled past
    /// inside a [`crate::ScrollArea`]. See the module-level docs.
    ///
    /// **Dual-mode adoption (coexistence).** The child
    /// routes through [`openapp_widget::ChildSlot::new`]: with a live
    /// ambient build cx it is inserted through the `insert_dyn` funnel AT
    /// CONSTRUCTION and only its arena id is stored (`child_id`); otherwise (the
    /// value-box fallback) it is held inline until this `Sticky` is itself
    /// inserted into a [`WidgetArena`], where the RETAINED
    /// [`Widget::register_children`] compat drain inserts it and stores the
    /// resulting [`WidgetId`] in `child_id`. Verbatim the `Container::child`
    /// single-slot shape; `children()` / `register_children` / `forget_child` /
    /// the pending-slot-gated paint+layout stay byte-identical.
    pub fn new(child: impl Widget + 'static) -> Self {
        let child = ChildSlot::new(child);
        Self {
            sizing: LayoutStyle::default(),
            child,
        }
    }
}

/// Shorthand free fn — equivalent to [`Sticky::new`]. One call ≈ CSS
/// `position: sticky; top: 0` for the wrapped `child` inside the nearest
/// enclosing [`crate::ScrollArea`].
pub fn sticky(child: impl Widget + 'static) -> Sticky {
    Sticky::new(child)
}

impl Renderable for Sticky {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the child is painted by `paint_subtree`'s recursion
        // (deferred + pinned when this node's `sticky_edge()` is `Some` under a
        // scroll viewport). A transparent box draws nothing itself.
    }
}

impl Sizable for Sticky {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Sticky {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Sticky"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// Single-child transparent FILL contribution (the
    /// `ReactiveBranch`/`Dynamic` pass-through shape): the child fills this
    /// node's box with zero padding — a transparent geometry pass-through so
    /// the pinned subtree has the same bounds it would in flow (the pin is a
    /// paint-walk translate, not a layout change).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                // sizing-ssot-22: classified ANCHORED (`Some(TopLeft)`), not
                // fill(`None`) — the flip was empirically INERT in the
                // representative pinned-header-in-scroll scene (card -22 dump
                // evidence `s22_sticky_{before,after}.png`, byte-identical), and
                // this wrapper's documented contract is a TRANSPARENT geometry
                // pass-through (the child keeps the bounds it would have in
                // flow); a `None`-regime stretch would break that transparency
                // for a hug child whenever the sticky slot holds free space.
                // Revisit only with a scene that needs full-bleed pinned content.
                // w5-105b (ruling a): the LOGICAL top start — the top-left in a
                // left-to-right window, the top-right in a right-to-left one.
                // Under Ltr byte-identical.
                .with_anchor(openapp_geo::Alignment::StartTop), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                                // reactive wrapper - grows unconditionally.
        )
    }

    /// **STICKY-ON-SCROLL (v1) — the whole point of this wrapper.** Declares
    /// this subtree sticky (top edge) so the runtime's `paint_subtree` defers +
    /// pins it inside the nearest enclosing scroll viewport, and `hit_test.rs`
    /// mirrors with the `−pin_y` point map. Every non-`Sticky` widget returns
    /// the trait default `None`. v1 supports [`StickyEdge::Top`] only.
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().sticky(Some(StickyEdge::Top))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}
