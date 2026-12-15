//! [`Column`] — vertical flex layout.
//!
//! A flex container in the connected solve (`FlexDirection::Column`).
//! Children stack along the
//! main axis (vertical); cross-axis alignment is configurable via
//! [`Column::align`].
//!
//! # Children-storage
//!
//! Column's children are
//! owned by the runtime [`openapp_widget::WidgetArena`] and referenced
//! by [`openapp_widget::WidgetId`]. The builder retains an inline-boxed
//! [`openapp_widget::ChildList`] buffer at construction time (since no arena
//! exists yet); when the Column itself is inserted into an arena via
//! [`openapp_widget::WidgetArena::insert_dyn`], the runtime's
//! `register_children` hook drains the buffer recursively (children-
//! first / post-order) and stores the resulting `Vec<WidgetId>`. After
//! registration the inline buffer is empty and
//! [`openapp_widget::Widget::children`] populates `out` with the
//! registered ids.
//!
//! # Focus
//!
//! - The column itself is not focusable (`is_focusable() -> false`).

use openapp_geo::WidgetId;
use openapp_layout::{AlignItems, FlexDirection, JustifyContent};
use openapp_platform::{MouseButton, UiEvent};
use openapp_style::{Spacing, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{EventCtx, EventResult, WidgetHandle};
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Sizable, Widget, WidgetArena};

use openapp_widget::ChildList;

/// Vertical flex layout. Children stack top-to-bottom.
///
/// All builder methods return `Self` by value. Configure via
/// [`Column::child`] (single child) or [`Column::children`] (iterator);
/// chain [`Column::gap`] / [`Column::align`] / [`Column::justify`] /
/// [`Column::padding`](openapp_widget::Styled::padding) for layout fine-tuning.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{column, container};
/// use openapp_layout::AlignItems;
///
/// let _col = column()
///     .child(container())
///     .child(container())
///     .gap(8.0)
///     .align(AlignItems::Center);
/// ```
pub struct Column {
    flex: crate::flex_config::FlexConfig,
    disabled: Option<openapp_widget::MaybeSignal<bool>>,
    ax: openapp_widget::AxDecl,
    children: ChildList,
    pub(crate) focus_click_target: Option<WidgetId>,
    pub(crate) pending_form: Option<crate::labeled::FormAssociation>,
    form_target: Option<(WidgetId, openapp_widget::IdPublication)>,
}

impl Column {
    pub(crate) fn resolve_form_association(&mut self, arena: &mut WidgetArena) {
        let Some(spec) = self.pending_form.take() else {
            return;
        };
        let ids = self.children.ids();
        if ids.len() <= spec.control || ids.len() <= spec.label {
            self.pending_form = Some(spec);
            return;
        }
        let control = ids[spec.control];
        let default = openapp_widget::FocusManager::focus_stops_in(arena, control)
            .first()
            .copied()
            .or(Some(control));
        let focus = spec
            .validation
            .as_ref()
            .map_or(default, |v| v.resolve_target(arena, control, default));
        // Use the same association doors, but choose the composite's actual stop
        // before wiring: no erroneous relation is installed on its first sibling.
        arena.set_accessibility_labelled_by(control, ids[spec.label]);
        if let Some(help) = spec.help.and_then(|i| ids.get(i).copied()) {
            arena.set_accessibility_described_by(control, help);
        }
        if let Some(error) = spec.error.and_then(|i| ids.get(i).copied()) {
            arena.set_accessibility_error_message(control, error);
        }
        self.focus_click_target = focus;
        if let Some(focus) = focus {
            arena.set_accessibility_labelled_by(focus, ids[spec.label]);
            if let Some(help) = spec.help.and_then(|i| ids.get(i).copied()) {
                arena.set_accessibility_described_by(focus, help);
            }
            if let Some(error) = spec.error.and_then(|i| ids.get(i).copied()) {
                arena.set_accessibility_error_message(focus, error);
            }
        }
        if let Some(validation) = spec.validation {
            let invalid = validation.invalid_signal();
            crate::labeled::associate_validation(arena, control, focus, invalid);
            if let Some(focus) = focus {
                if let Some(target) = validation.target {
                    self.form_target = Some((focus, target.publication));
                }
            }
        }
    }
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

    /// Empty column. Default gap 0, alignment `Stretch` (flexbox parity —
    /// stretch-responsive children fill the column's cross-axis content box;
    /// explicit [`Column::align`]`(AlignItems::Start)`, a child
    /// `.align_self(Start)`, or a declared cross extent opt back out),
    /// justification `Start`.
    pub fn new() -> Self {
        Self {
            flex: Default::default(),
            disabled: None,
            ax: Default::default(),
            children: ChildList::new(),
            focus_click_target: None,
            pending_form: None,
            form_target: None,
        }
    }

    /// Append a single child.
    ///
    /// **Dual-mode adoption.** With a
    /// live ambient build cx the child is inserted through the `insert_dyn`
    /// funnel AT CONSTRUCTION and its arena id appended to `child_ids`;
    /// otherwise (the value-box fallback) it is held
    /// inline as a boxed trait-object until this Column is itself inserted
    /// into a [`WidgetArena`], at which point the retained
    /// [`Widget::register_children`] compat drain inserts it and stores the
    /// resulting [`WidgetId`]s in `child_ids`. Mode-stable ordering: once a
    /// PENDING value-box exists, later children stay pending too (the drain
    /// appends their ids after the cx-adopted ones, preserving declaration
    /// order). The user-facing API surface is unchanged.
    pub fn child(mut self, child: impl Widget + 'static) -> Self {
        self.children.push(child);
        self
    }

    /// Append a pre-boxed child. Equivalent to [`Self::child`] but
    /// accepts the `Box<dyn Widget>` directly — the canonical use
    /// case is composing a column whose children come from a
    /// closure-returned `Box<dyn Widget>` (e.g.
    /// `crate::Toolbar::open_overflow_popup` iterating over its
    /// per-child popup builders). Mirrors the same dual-mode adoption
    /// as [`Self::child`] via the boxed twin — the box is handed to the
    /// funnel AS-IS, never re-wrapped; only the boxing convention
    /// differs.
    pub fn child_boxed(mut self, child: Box<dyn Widget>) -> Self {
        self.children.push(child);
        self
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

    /// Set the vertical gap between children: logical pixels (`.gap(8.0)`) or
    /// a spacing token (`.gap(SpacingStep::Md)`, `.gap(SpacingStep::Lg.half())`).
    /// A token follows the covering cascade's spacing ramp — the theme's, or a
    /// `with_theme` scope's — at layout; a px gap stays a px gap and does NOT
    /// scale with the ramp. The last call wins. A non-finite or negative px gap
    /// resolves to `0.0` ([`Spacing::resolve`]).
    pub fn gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.flex.set_gap(gap.into());
        self
    }

    /// Set cross-axis (horizontal) alignment.
    pub fn align(mut self, align: AlignItems) -> Self {
        self.flex.align = align;
        self
    }

    /// Set main-axis (vertical) distribution.
    pub fn justify(mut self, justify: JustifyContent) -> Self {
        self.flex.justify = justify;
        self
    }

    // CARD A8 — the inherent `padding(Insets)` builder is REPLACED by the
    // `Styled::padding` trait default (`impl Into<MaybeSignal<Insets>>`): a
    // plain `Insets` still coerces in (source-compatible), and a
    // `Signal<Insets>` is newly accepted (reactive padding). See the
    // `impl Styleable for Column` below.

    /// Set this Column's outer margin: a [`SpacingInsets`](openapp_style::SpacingInsets)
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

impl Default for Column {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Column::new`].
pub fn column() -> Column {
    Column::new()
}

impl Renderable for Column {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

/// The two required [`Sizable`] accessors over Column's
/// single `sizing` field. The 6 size builders + the `into_layout_style` read
/// point are the trait DEFAULTS (inherited, NOT re-declared inherently).
impl Sizable for Column {
    fn sizing(&self) -> &LayoutStyle {
        &self.flex.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.flex.sizing
    }
}

/// **CARD A8 / `style-one-storage`** — Column's one style storage; the
/// property builders (`openapp_widget::Styled`) come with it. Only `padding`
/// is meaningful for a pure layout container; it is read through
/// the shared flex padding resolver.
impl Styleable for Column {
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

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Column {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Column {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some((target, publication)) = &self.form_target {
            mount.publish_descendant_id(*target, publication);
        }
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

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// An OPT-IN named group landmark: a Column publishes only
    /// when it declared a name or role (`Accessible` — the runtime
    /// folds them in); plain layout Columns publish nothing.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if !self.ax.opted_in() {
            return None;
        }
        Some(openapp_widget::AccessibilityNode::new(
            openapp_a11y::AxRole::Generic,
        ))
    }

    /// A click on the column focuses its `focus_click_target`. Only fires on
    /// the bubble path (the control's own `Handled` clicks never reach
    /// here): a click on the label or on a gap focuses the control, and a
    /// click on the control itself keeps the control's own caret behavior.
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let Some(target) = self.focus_click_target {
            if let UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } = event
            {
                ctx.request_focus(WidgetHandle::<dyn openapp_widget::Widget>::from_id(target));
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B (post-P1.5.5): populate `out` with the registered
        // arena ids in declaration order. Pre-registration this is
        // empty (children are still inline in `self.children`); the
        // runtime's traversal sees an empty children list. Pending children
        // contribute intrinsic measurement; painting requires registered nodes.
        out.extend(self.children.ids().iter().copied());
    }

    fn type_name(&self) -> &'static str {
        "Column"
    }

    /// Symmetric to `Row::taffy_style_contribution` with
    /// `flex_direction: Column`. Contributes both-axes `gap` + `padding` +
    /// `align_items` + `justify_content` to the persistent shadow node; the
    /// node's SIZE is governed by the reconciler's size-unpin rule.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(self.flex.contribution(FlexDirection::Column))
    }

    /// Contribute this Column's
    /// [`openapp_widget::LayoutStyle`] by DELEGATING through
    /// [`Sizable::into_layout_style`] (`*self.sizing()`). Re-uses the EXISTING
    /// [`Widget::layout_style`] hook — zero new runtime-dispatched trait methods.
    /// A default `LayoutStyle` contributes nothing → byte-identical to pre-adopt.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Resolves a spacing-token [`Spacing`] against the covering cascade's ramp
    /// and the reconcile reads this before the taffy
    /// contribution that stamps the resolved gap.
    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        self.flex.resolve_style(cascade)
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
        self.resolve_form_association(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.children.forget(id);
    }

    // P4.15.14-a — `Column::__lay_out_children` (the SA32 production hook
    // the deleted old per-container driver called) is RETIRED. Under the
    // connected per-window tree the reconcile reads this Column's children
    // via `children()` + its `FlexContainer` `taffy_style_contribution`, and the single
    // solve places them — no per-container star-solve / pre-measure-cache /
    // SA32 stamp pass. The intrinsic-content measure stays in
    // `Renderable::layout`'s Path A above.
}

/// __test-support helpers. Gated behind the crate's
/// `__test-support` feature so integration tests can ask the column for
/// its children's resolved bounding rects. The production `paint` /
/// `layout` impls do not surface this — child rects flow through this
/// helper into the proptest harness.
#[cfg(any(test, feature = "__test-support"))]
impl Column {
    /// Number of children (__test-support).
    #[doc(hidden)]
    pub fn child_count_for_test(&self) -> usize {
        self.children.pending().len()
    }
}
