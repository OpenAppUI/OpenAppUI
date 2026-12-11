//! [`Row`] — horizontal flex layout.
//!
//! A flex container in the connected solve (`FlexDirection::Row`).
//! Children pack along the
//! main axis (horizontal); cross-axis alignment is configurable via
//! [`Row::align`].
//!
//! # Children storage
//!
//! Mirrors [`crate::Column`]: children are owned by the runtime
//! [`openapp_widget::WidgetArena`] and referenced by
//! [`openapp_widget::WidgetId`]. The builder retains an inline-boxed
//! [`openapp_widget::ChildList`] buffer at construction; when the Row itself
//! is inserted into an arena via
//! [`openapp_widget::WidgetArena::insert_dyn`], the runtime's
//! `register_children` hook drains the buffer and stores the
//! resulting `Vec<WidgetId>`. After registration the inline buffer is
//! empty and [`openapp_widget::Widget::children`] populates `out` with
//! the registered ids.

use openapp_geo::WidgetId;
use openapp_layout::{AlignItems, FlexDirection, JustifyContent};
use openapp_style::{Spacing, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Sizable, Widget, WidgetArena};

use openapp_widget::ChildList;

/// Horizontal flex layout. Children pack left-to-right.
///
/// All builder methods return `Self` by value. Configure via
/// [`Row::child`] (single child) or [`Row::children`] (iterator);
/// chain [`Row::gap`] / [`Row::align`] / [`Row::justify`] /
/// [`Row::padding`](openapp_widget::Styled::padding) for layout fine-tuning.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{row, container};
/// use openapp_layout::AlignItems;
///
/// let _row = row()
///     .child(container())
///     .child(container())
///     .gap(8.0)
///     .align(AlignItems::Center);
/// ```
pub struct Row {
    flex: crate::flex_config::FlexConfig,
    disabled: Option<openapp_widget::MaybeSignal<bool>>,
    ax: openapp_widget::AxDecl,
    children: ChildList,
}

impl Row {
    /// Disable this container's whole SUBTREE: every
    /// descendant leaves the Tab ring and gives up focus, stops receiving
    /// activation input (clicks, keys, IME — wheel and pointer motion still
    /// pass, so a parent scrolls and a tooltip still explains why), shows the
    /// default cursor, reports `disabled` to assistive technology, and paints
    /// its disabled look. The same shape as every control's `.disabled(..)`;
    /// a bound signal re-enables the subtree when it flips back.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.disabled = Some(disabled.into());
        self
    }

    /// Empty row. Default gap 0, alignment `Stretch` (flexbox parity —
    /// stretch-responsive children fill the row's cross-axis content box;
    /// explicit [`Row::align`]`(AlignItems::Start)`, a child
    /// `.align_self(Start)`, or a declared cross extent opt back out),
    /// justification `Start`.
    pub fn new() -> Self {
        Self {
            flex: Default::default(),
            disabled: None,
            ax: Default::default(),
            children: ChildList::new(),
        }
    }

    /// Append a single child.
    ///
    /// **Dual-mode adoption (coexistence).** With a
    /// live ambient build cx the child is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION and its arena id appended to `child_ids`;
    /// otherwise (the value-box fallback) it is held
    /// inline as `Box<dyn Widget>` until this Row is inserted into a
    /// [`WidgetArena`] and the retained `register_children` drain realizes
    /// it. Mode-stable ordering: once a PENDING value-box exists, later
    /// children stay pending too (the drain appends their ids after the
    /// cx-adopted ones, preserving declaration order). Mirrors
    /// `Column::child`.
    pub fn child(mut self, child: impl Widget + 'static) -> Self {
        self.children.push(child);
        self
    }

    /// Append a boxed child, preserving the same adoption order as `child`.
    pub fn child_boxed(mut self, child: Box<dyn Widget>) -> Self {
        self.children.push(child);
        self
    }

    /// Discard a never-mounted row's children through the
    /// arena's deferred drop (a replacing door's displaced row, e.g.
    /// `Dialog::set_actions`), so no adopted child outlives it parentless.
    pub(crate) fn discard_children(mut self) {
        self.children.discard();
    }

    /// Append every child from an iterator, in declaration order (each
    /// routed through the same dual-mode adoption as [`Self::child`]).
    pub fn children<I, W>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = W>,
        W: Widget + 'static,
    {
        for child in children {
            self = self.child(child);
        }
        self
    }

    /// Set the inter-child gap on the main axis (horizontal): logical pixels
    /// (`.gap(8.0)`) or a spacing token (`.gap(SpacingStep::Md)`,
    /// `.gap(SpacingStep::Lg.half())`). A token follows the covering cascade's
    /// spacing ramp — the theme's, or a `with_theme` scope's — at layout; a px
    /// gap stays a px gap and does NOT scale with the ramp. The last call wins.
    /// A non-finite or negative px gap (e.g. a `NaN`/`+Inf` computed value)
    /// resolves to a finite `0.0` ([`Spacing::resolve`]) so it can never leak a
    /// non-finite position into the flex solve / committed bounds.
    pub fn gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.flex.set_gap(gap.into());
        self
    }

    /// Set cross-axis (vertical) alignment.
    pub fn align(mut self, align: AlignItems) -> Self {
        self.flex.align = align;
        self
    }

    /// Set main-axis (horizontal) distribution.
    pub fn justify(mut self, justify: JustifyContent) -> Self {
        self.flex.justify = justify;
        self
    }

    // CARD A8 — the inherent `padding(Insets)` builder is REPLACED by the
    // `Styled::padding` trait default (`impl Into<MaybeSignal<Insets>>`): a
    // plain `Insets` still coerces in (source-compatible), and a
    // `Signal<Insets>` is newly accepted (reactive padding). See the
    // `impl Styleable for Row` below.

    /// Set this Row's outer margin: a [`SpacingInsets`](openapp_style::SpacingInsets)
    /// — four physical edges, each in pixels or a spacing token resolved
    /// against the cascade's spacing ramp (a plain [`Insets`](openapp_geo::Insets) converts in).
    /// Surfaced to the layout tree via [`Widget::layout_style`].
    ///
    /// The size builders (`.width()`, `.height()`, their min / max clamps)
    /// come from the [`Sizable`] trait; `margin` stays inherent because
    /// `Sizable` has none.
    pub fn margin(mut self, m: impl Into<openapp_style::SpacingInsets>) -> Self {
        self.flex.sizing.margin = Some(m.into());
        self
    }
}

impl Default for Row {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Row::new`].
pub fn row() -> Row {
    Row::new()
}

impl Renderable for Row {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

/// The two required [`Sizable`] accessors over Row's single
/// `sizing` field. The 6 size builders + the `into_layout_style` read point are
/// the trait DEFAULTS (inherited, NOT re-declared inherently).
impl Sizable for Row {
    fn sizing(&self) -> &LayoutStyle {
        &self.flex.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.flex.sizing
    }
}

/// **CARD A8 / `style-one-storage`** — Row's one style storage; the property
/// builders (`openapp_widget::Styled`) come with it. Only `padding` is
/// meaningful for a pure layout container; it is read through
/// the shared flex padding resolver.
impl Styleable for Row {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.flex.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.flex.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // A pure layout container: padding only — it paints no box and
        // resolves no pseudo-state.
        matches!(target, StyleTarget::Padding)
    }
}

impl openapp_widget::Accessible for Row {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Row {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.ax
            .opted_in()
            .then(|| openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Generic))
    }

    // Card `w3-05`: the subtree-disable input, for the runtime producer.
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.disabled.clone()
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.flex.length_context.capture(ctx.theme);
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.flex.slots.base.as_ref()
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B (post-P1.5.5): populate `out` with the registered
        // arena ids in declaration order. See `Column::children` for
        // the rationale.
        out.extend(self.children.ids().iter().copied());
    }

    fn type_name(&self) -> &'static str {
        "Row"
    }

    /// Contribute this Row's flex style to its
    /// PERSISTENT shadow node: `flex_direction: Row` + both-axes `gap` +
    /// `padding` + `align_items` + `justify_content` (the SAME fields read
    /// into `FlexParams` at layout time). The node's SIZE is governed by
    /// the connected reconciler's size-unpin rule, not by this
    /// contribution.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(self.flex.contribution(FlexDirection::Row))
    }

    /// Contribute this Row's
    /// [`openapp_widget::LayoutStyle`] by DELEGATING through
    /// [`Sizable::into_layout_style`] (`*self.sizing()`). Re-uses the EXISTING
    /// [`Widget::layout_style`] hook — zero new runtime-dispatched trait methods.
    /// A default `LayoutStyle` contributes nothing → byte-identical to pre-adopt.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Resolves a spacing-token [`Spacing`] against the covering cascade's ramp;
    /// the reconcile reads this before the taffy
    /// contribution that stamps the resolved gap.
    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        self.flex.resolve_style(cascade)
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.children.forget(id);
    }

    // P4.15.14-a — `Row::__lay_out_children` (SA32 production hook) is
    // RETIRED with the old per-container driver; the connected tree reads
    // this Row's `children()` + its `FlexContainer` `taffy_style_contribution` and the
    // single solve places them. See `Column` for the canonical note. The
    // intrinsic-content measure stays in `Renderable::layout`'s Path A above.
}

/// `__test-support` helpers. Mirrors the equivalent block on
/// `Column`. Gated behind the crate's `__test-support` feature.
#[cfg(any(test, feature = "__test-support"))]
impl Row {
    /// Number of children (__test-support).
    #[doc(hidden)]
    pub fn child_count_for_test(&self) -> usize {
        self.children.pending().len()
    }
}
