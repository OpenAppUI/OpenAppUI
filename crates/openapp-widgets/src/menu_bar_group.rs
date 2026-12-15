//! [`MenuBarGroup`] — enrols several menu triggers in one menu-bar tracking
//! session, so moving the pointer across them switches the open menu.
//!
//! One wrapper call declares its whole subtree ONE menu-bar tracking session.
//! Wrap a header band of mixed popup triggers in [`menu_bar_group`] (the free
//! fn) or [`MenuBarGroup::new`] and every enrolled trigger — a [`MenuButton`],
//! a [`FontPicker`], a [`Dropdown`], a [`ColorWell`], a [`SplitButton`], a
//! [`Combobox`] — participates in ONE NSMenu-bar tracking session: while any
//! one trigger's menu/popup is open, a PRESS on another enrolled trigger
//! switches the open popup in the same click, and a HOVER onto another enrolled
//! trigger slides the open popup to it.
//!
//! # Why a scope, not a widget-type test
//!
//! Sibling [`MenuButton`]s had the one-click switch + hover-slide, but their
//! membership had two tests a real header band fails: the runtime's
//! `is_menu_bar_trigger()` predicate (only `MenuButton` overrides it, so a
//! `FontPicker` / `ColorWell` — framework types an app cannot implement a trait
//! method for — are excluded) AND a shared `parent_of` (so even a real
//! `MenuButton` in a DIFFERENT layout cluster is excluded). A band's triggers
//! are clustered for LAYOUT (parity-tuned gaps), so bending the widget tree to
//! satisfy an arena-shape test is exactly the app-side workaround the owner's
//! policy forbids. `menu_bar_group` is the enrolment seam: the band declares
//! ONE group once, and the runtime's session owner reads the GROUP, not the
//! type — a band whose triggers are nested for layout is still one bar for
//! tracking.
//!
//! # Relationship to the runtime mechanism
//!
//! `MenuBarGroup` carries NO tracking logic of its own — it is a transparent,
//! child-sized pass-through box (paints nothing, hit-tests through to the child)
//! whose sole contribution is the first-class
//! [`openapp_widget::WidgetInternals::is_menu_bar_group`] declaration returning `true`.
//! The whole switch/slide/takeover mechanism lives in the runtime
//! (`openapp_widget::runtime` — `menu_bar_group_of` / `is_menu_bar_member` /
//! `menu_bar_switch_target` / `dismiss_other_menu_bar_chains`) and keys ENTIRELY
//! off that reader plus each trigger's
//! [`openapp_widget::WidgetInternals::opens_popup_on_press`] capability. So
//! `menu_bar_group(band)` is fully wired the moment this wrapper exists: the
//! runtime resolves any enrolled popup trigger's group by walking `parent_of`
//! to this node.
//!
//! # House pattern (transparent-box + first-class hook)
//!
//! This is the single-child transparent-FILL-wrapper shape (verbatim
//! [`crate::Sticky`] / the `openapp_widget` `Dynamic` / `ReactiveBranch`
//! post-registration idiom): the arena owns the child by [`WidgetId`]; the
//! runtime's `paint_subtree` / hit-test / layout recursions descend into it via
//! [`openapp_widget::Widget::children`]. The wrapper is layout-TRANSPARENT
//! (`pass_through: true` — the child's own fill intent passes through), so the
//! band's parity-tuned layout is byte-identical to the un-wrapped band.
//!
//! [`MenuButton`]: crate::MenuButton
//! [`FontPicker`]: crate::FontPicker
//! [`Dropdown`]: crate::Dropdown
//! [`ColorWell`]: crate::ColorWell
//! [`SplitButton`]: crate::SplitButton
//! [`Combobox`]: crate::Combobox

use openapp_geo::WidgetId;
use openapp_widget::{ChildSlot, LayoutStyle, PaintCtx, Renderable, Sizable, Widget, WidgetArena};

/// A transparent single-child wrapper that declares its subtree ONE menu-bar
/// tracking session — the ergonomic consumer surface for the group-scoped
/// switch/slide runtime mechanism.
///
/// Construct via [`menu_bar_group`] (the free fn) or [`MenuBarGroup::new`]. See
/// the module-level docs for the mechanism and the layout-transparency
/// contract.
pub struct MenuBarGroup {
    /// Declarative sizing overrides (`.width()`/`.height()`/`.fill()` …) folded
    /// into this node's `LayoutStyle` via the `Sizable` trait.
    sizing: LayoutStyle,
    /// Child ownership and mounted reference (the shared
    /// [`openapp_widget::ChildSlot`] single-child idiom `Sticky` / `Container`
    /// use): held pending until this node is inserted into a [`WidgetArena`],
    /// then realized; post-registration `id()` carries the canonical reference.
    child: ChildSlot,
}

impl MenuBarGroup {
    /// Wrap `child` (a header band of popup triggers) so every enrolled trigger
    /// participates in ONE menu-bar tracking session. See the module-level
    /// docs.
    ///
    /// The child routes through [`openapp_widget::ChildSlot::new`]:
    /// with a live ambient build cx it is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION and only its arena id is stored in the slot;
    /// otherwise (the value-box fallback) it is held inline until this
    /// `MenuBarGroup` is itself inserted into a [`WidgetArena`], where the
    /// retained [`Widget::register_children`] compat drain inserts it. Verbatim
    /// the [`crate::Sticky`] single-slot shape.
    pub fn new(child: impl Widget + 'static) -> Self {
        let child = ChildSlot::new(child);
        Self {
            sizing: LayoutStyle::default(),
            child,
        }
    }
}

/// Shorthand free fn — equivalent to [`MenuBarGroup::new`]. Wrap a header band
/// of mixed popup triggers so they form ONE menu-bar tracking session.
pub fn menu_bar_group(child: impl Widget + 'static) -> MenuBarGroup {
    MenuBarGroup::new(child)
}

impl Renderable for MenuBarGroup {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the child is painted by `paint_subtree`'s recursion. A
        // transparent box draws nothing itself.
    }
}

impl Sizable for MenuBarGroup {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for MenuBarGroup {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MenuBarGroup"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// Single-child TRANSPARENT FILL contribution (the `Dynamic` /
    /// `ReactiveBranch` pass-through shape): the child fills this node's box with
    /// zero padding, and `pass_through: true` derives the wrapper's fill intent
    /// from the built child — a hug band hugs, a fill band fills — so the band's
    /// parity-tuned layout is byte-identical to the un-wrapped band.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                // Transparent geometry pass-through with a logical leading anchor.
                // Keep the anchored sizing regime: RTL moves only the child origin,
                // while LTR and the child's existing fill/extent remain unchanged.
                .with_anchor(openapp_geo::Alignment::StartTop)
                // sizing-ssot-01 (S1): a TRANSPARENT reactive wrapper — its fill
                // intent derives from its built child, never an unconditional grow.
                .with_pass_through(true),
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Realize the pending child into the arena as the single child (the
        // `Sticky`/`Container` shared-ownership idiom).
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Drop the mounted reference when the arena drops its slot, so a
        // post-remove `children()` readback no longer emits the stale id.
        self.child.forget(id);
    }
}

impl openapp_widget::__private::WidgetProbes for MenuBarGroup {
    /// **the whole point of this wrapper.** Declares this subtree ONE
    /// menu-bar tracking session so the runtime resolves any enrolled popup
    /// trigger's group by walking `parent_of` to this node
    /// (`openapp_widget::runtime::menu_bar_group_of`). Every non-`MenuBarGroup`
    /// widget returns the trait default `false`.
    fn is_menu_bar_group(&self) -> bool {
        true
    }
}
