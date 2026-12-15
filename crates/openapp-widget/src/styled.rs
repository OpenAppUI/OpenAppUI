//! CARD A6 / `style-one-storage` — the per-widget STYLE-PROPERTY builders,
//! authored ONCE, over the widget's ONE style storage.
//!
//! This is the PROPERTIES axis of the three-axis style model (PROPERTIES /
//! STATES / PARTS), the direct analog of the [`Sizable`](crate::Sizable)
//! precedent. It has no storage of its own: [`Styled`] is a blanket over
//! [`Styleable`], and every property builder writes one field of the widget's
//! declared BASE slot — the same [`StyleProps`] `.style(..)` writes. So
//! between a property and `.style(..)` the LATER call wins, per field (CSS
//! same-layer order), and a widget reads every property back through the one
//! resolver ([`openapp_style::resolve_style_slots`], which states the whole
//! precedence ladder).
//!
//! # Reactive per property
//!
//! Every builder takes `impl Into<`[`MaybeSignal<T>`](crate::MaybeSignal)`>`:
//! a plain value, a `Signal`, or a [`MaybeSignal::computed`] closure. The
//! resolver reads a declared field through `MaybeSignal::get` on the paint
//! path (a `set()` repaints) and — for a layout-affecting field — on the
//! measure path (a `set()` re-measures); a paint-only field never subscribes a
//! measure ([`openapp_style::resolve_style_slots_for_layout`]).
//!
//! # Rejection
//!
//! A fixed unsupported box property is REJECTED at the builder. A capability
//! that depends on the final presentation may defer that refusal until mount
//! ([`Styleable::can_declare`] / [`StyleTarget`]), naming the widget
//! and both conflicting builders. [`Styleable::supports`] remains the final
//! paint contract; no value silently goes unpainted. Inherited typography,
//! `opacity` and `cursor` apply to every widget.
//!
//! # Read by the runtime, not the resolver
//!
//! * **OPACITY** — the declared base `opacity` is the node's GROUP layer: the
//!   runtime composites the whole subtree once at that alpha
//!   ([`crate::Widget::style_properties`], read by the group-opacity helpers
//!   below). The resolver leaves it out of the computed style.
//! * **CURSOR** is resolved over the hit-test path, not the paint/style
//!   cascade. The runtime reads the declared cursor through
//!   [`crate::Widget::style_properties`] with `MaybeSignal::get`, before the
//!   node's intrinsic `Widget::cursor_icon`. A deeper declaration or built-in
//!   replaces its ancestor; absence inherits.
//! * **INHERITED** typography and colour also flow to descendants through the
//!   structural cascade ([`cascade_node_font`]).

use crate::WidgetInternals;
use openapp_style::{
    require_style_target, Border, CursorIcon, FontStyle, FontWeight, IntoBackground,
    IntoThemeColor, Outline, StyleProps, StyleTarget, Styleable, TextAlign, TextDecoration,
    TextTransform,
};

use crate::MaybeSignal;

/// The widget's declared base slot, created empty on first write.
fn base<W: Styleable + ?Sized>(widget: &mut W) -> &mut StyleProps {
    widget
        .style_slots_mut()
        .base
        .get_or_insert_with(StyleProps::default)
}

/// Authored ONCE: the whole per-instance style-property builder vocabulary, a
/// blanket over [`Styleable`] — every styleable widget has every builder, and
/// each writes one field of the widget's declared base slot.
///
/// Between a property builder and `.style(..)` (which writes the same slot),
/// the later call wins, per field:
///
/// ```ignore
/// button("Save").background(red).style(Style::default().with_background(blue))  // blue
/// button("Save").style(Style::default().with_background(blue)).background(red)  // red
/// ```
///
/// A box property the widget does not paint panics at the builder
/// ([`Styleable::supports`]).
///
/// Sealed: the blanket below is the one implementation; a widget gets these
/// builders by implementing [`Styleable`].
pub trait Styled: Styleable + styled_sealed::Sealed {
    /// Compositor backdrop material. Paint-only and non-inherited.
    fn backdrop_material(
        mut self,
        value: impl Into<MaybeSignal<openapp_style::BackdropMaterial>>,
    ) -> Self
    where
        Self: Sized,
    {
        base(&mut self).backdrop_material = Some(value.into());
        self
    }

    /// Compositor backdrop scope. Paint-only and non-inherited.
    fn composition_isolation(
        mut self,
        value: impl Into<MaybeSignal<openapp_style::CompositionIsolation>>,
    ) -> Self
    where
        Self: Sized,
    {
        base(&mut self).composition_isolation = Some(value.into());
        self
    }
    // ---- RESET-property builders ----

    /// Background fill. RESET.
    ///
    /// Takes anything [`IntoBackground`] accepts: a [`Paint`](openapp_paint::Paint)
    /// (static or reactive) for a gradient or an image, and every shape
    /// [`IntoThemeColor`](openapp_style::IntoThemeColor) admits for a colour —
    /// including a [`ColorRole`](openapp_style::ColorRole), which then follows
    /// the theme of the node that PAINTS it.
    fn background(mut self, value: impl IntoBackground) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Background);
        base(&mut self).background = Some(value.into_background());
        self
    }

    /// Inner padding insets. RESET.
    fn padding(mut self, value: impl openapp_style::IntoSpacingInsets) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Padding);
        base(&mut self).padding = Some(value.into_spacing_insets());
        self
    }

    /// Border stroke. RESET.
    fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Border);
        base(&mut self).border = Some(value.into());
        self
    }

    /// Uniform corner radius: logical px, or a step of the theme's radius
    /// ramp ([`openapp_style::RadiusStep`]). RESET.
    fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::CornerRadius);
        base(&mut self).corner_radius = Some(value.into_radius());
        self
    }

    /// Drop shadow — a literal [`Shadow`](openapp_paint::Shadow), or a
    /// [`ShadowStyle`](openapp_style::ShadowStyle) whose colour names a theme
    /// role (anything [`IntoShadowStyle`](openapp_style::IntoShadowStyle)
    /// accepts). RESET.
    fn shadow(mut self, value: impl openapp_style::IntoShadowStyle) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Shadow);
        base(&mut self).shadow = Some(value.into_shadow_style());
        self
    }

    /// Ring outside the box at rest ([`Outline`]; the keyboard-focus ring is
    /// the `focus` slot's). RESET.
    fn outline(mut self, value: impl Into<MaybeSignal<Outline>>) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Outline);
        base(&mut self).outline = Some(value.into());
        self
    }

    /// Group opacity — the runtime composites the widget's whole subtree once
    /// at this alpha, clamped to `[0.0, 1.0]` at resolution (a raw signal value
    /// out of range is safe). A state dim (the stock disabled look, a
    /// `.hover_style` opacity) multiplies inside it. RESET.
    fn opacity(mut self, value: impl Into<MaybeSignal<f32>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).opacity = Some(value.into());
        self
    }

    /// **The STATE LAYER** — ink laid OVER this surface's fill rather than
    /// replacing it. RESET, never inherited.
    ///
    /// The difference from [`Self::background`] is the whole point, and it is
    /// the same in every slot: a background REPLACES, a wash COMPOSES. Written
    /// on a state slot it is the pointer feedback — `.hover_style(Style::default()
    /// .with_wash(..))` tints whatever is beneath, including a selected fill;
    /// written on the base it is a permanent tint of the widget's own surface.
    ///
    /// Takes any of the shapes
    /// [`IntoThemeColor`](openapp_style::IntoThemeColor) accepts, so a wash
    /// can name a [`ColorRole`](openapp_style::ColorRole) at reduced alpha and
    /// follow the painting scope's theme.
    fn wash(mut self, value: impl IntoThemeColor) -> Self
    where
        Self: Sized,
    {
        require_style_target(&self, StyleTarget::Background);
        base(&mut self).wash = Some(value.into_theme_color());
        self
    }

    // ---- INHERITED-property builders ----

    /// Foreground / text color. INHERITED.
    ///
    /// Takes any of the seven shapes in
    /// [`IntoThemeColor`](openapp_style::IntoThemeColor) — a literal, a
    /// [`ColorRole`](openapp_style::ColorRole), a wash, or a signal of any of
    /// them. A role re-resolves against the theme of whatever scope PAINTS it
    /// and is accessibility-adapted for free; a literal is neither.
    fn color(mut self, value: impl IntoThemeColor) -> Self
    where
        Self: Sized,
    {
        base(&mut self).color = Some(value.into_theme_color());
        self
    }

    /// Font family name — a `&str` coerces via `From<&str> for
    /// MaybeSignal<String>`. INHERITED.
    fn font_family(mut self, value: impl Into<MaybeSignal<String>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).font_family = Some(value.into());
        self
    }

    /// Font size in logical pixels, scaled once by the reading scale
    /// (`text_scale`) like every font size. INHERITED.
    fn font_size(mut self, value: impl openapp_style::IntoFontSize) -> Self
    where
        Self: Sized,
    {
        base(&mut self).font_size = Some(value.into_font_size());
        self
    }

    /// Logical font weight. INHERITED.
    fn font_weight(mut self, value: impl Into<MaybeSignal<FontWeight>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).font_weight = Some(value.into());
        self
    }

    /// Italic vs upright. INHERITED.
    fn font_style(mut self, value: impl Into<MaybeSignal<FontStyle>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).font_style = Some(value.into());
        self
    }

    /// Horizontal text alignment. INHERITED.
    fn text_align(mut self, value: impl Into<MaybeSignal<TextAlign>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).text_align = Some(value.into());
        self
    }

    /// Line height as a multiplier of `font_size`. INHERITED.
    ///
    /// # ⚠️ MULTIPLIER, not pixels
    ///
    /// `value` is a **multiplier** (~`0.8..=3.0` is typical), NOT a pixel size;
    /// `.line_height(20.0)` makes a ~20× line box, not a 20px one.
    ///
    /// ```text
    /// .line_height(1.5)    // ✓ 1.5× line spacing
    /// .line_height(20.0)   // ✗ NOT 20px — a ~20× line box (the common px mistake)
    /// ```
    ///
    /// A finite value `>= 8.0` emits a debug-only dev advisory (release builds
    /// are unaffected, and the value is never altered). Accepts a static value
    /// or a live signal; the builder checks the INITIAL value for the advisory,
    /// consumers sanitize every subsequent value. A local source wins over the
    /// inherited line height.
    ///
    /// This is the ONE `line_height` builder: `Text` and the four text-editor
    /// builders used to carry inherent copies that shadowed this method (so the
    /// callout and the advisory existed five times and nowhere else). Every
    /// `Styled` widget now gets both.
    fn line_height(mut self, value: impl Into<MaybeSignal<f32>>) -> Self
    where
        Self: Sized,
    {
        let source = value.into();
        debug_warn_line_height_looks_like_pixels(source.peek());
        base(&mut self).line_height = Some(source);
        self
    }

    /// Extra tracking after every glyph cluster (logical px). INHERITED.
    fn letter_spacing(mut self, value: impl Into<MaybeSignal<f32>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).letter_spacing = Some(value.into());
        self
    }

    /// Extra advance on every inter-word space (logical px). INHERITED.
    fn word_spacing(mut self, value: impl Into<MaybeSignal<f32>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).word_spacing = Some(value.into());
        self
    }

    /// Underline / strikethrough decoration. INHERITED.
    fn text_decoration(mut self, value: impl Into<MaybeSignal<TextDecoration>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).text_decoration = Some(value.into());
        self
    }

    /// Display-string case transform. INHERITED.
    fn text_transform(mut self, value: impl Into<MaybeSignal<TextTransform>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).text_transform = Some(value.into());
        self
    }

    /// Explicit cursor shown over this node, ahead of its intrinsic cursor.
    ///
    /// The mounted widget exposes this storage through `Widget::style_properties`.
    /// A deeper hit node may override the cursor; absence inherits its ancestor's
    /// choice, while `CursorIcon::Default` explicitly selects the default arrow.
    /// Reads participate in reactive tracking when called in a tracked context;
    /// cursor-only writes do not yet schedule stationary pointer refreshes.
    fn cursor(mut self, value: impl Into<MaybeSignal<CursorIcon>>) -> Self
    where
        Self: Sized,
    {
        base(&mut self).cursor = Some(value.into());
        self
    }
}

mod styled_sealed {
    /// The seal of [`super::Styled`]: every [`super::Styleable`].
    pub trait Sealed {}
    impl<T: super::Styleable + ?Sized> Sealed for T {}
}

/// The ONE `Styled` impl: every [`Styleable`] widget has the property builders.
impl<T: Styleable + ?Sized> Styled for T {}

#[cfg(test)]
mod composition_builder_tests {
    use super::*;
    use openapp_style::{BackdropMaterial, CompositionIsolation, Style, StyleSlots};
    #[derive(Default)]
    struct StyledProbe {
        slots: StyleSlots<StyleProps>,
    }
    impl Styleable for StyledProbe {
        fn style_slots(&self) -> &StyleSlots<StyleProps> {
            &self.slots
        }
        fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
            &mut self.slots
        }
        fn supports(&self, _: StyleTarget) -> bool {
            true
        }
    }
    #[test]
    fn composition_builders_share_the_existing_style_slot_and_last_write_wins() {
        openapp_test_worker::on_main(|| {
            let material = BackdropMaterial::new(
                4.,
                1.,
                openapp_paint::Color::default(),
                openapp_paint::Color::default(),
            );
            let probe = StyledProbe::default()
                .backdrop_material(material)
                .style(Style::default().with_backdrop_material(BackdropMaterial::NONE))
                .composition_isolation(CompositionIsolation::Isolate);
            let values = probe.slots.base.unwrap().get();
            assert_eq!(values.backdrop_material, Some(BackdropMaterial::NONE));
            assert_eq!(
                values.composition_isolation,
                Some(CompositionIsolation::Isolate)
            );
            let probe = StyledProbe::default()
                .style(Style::default().with_backdrop_material(BackdropMaterial::NONE))
                .backdrop_material(material);
            assert_eq!(
                probe.slots.base.unwrap().get().backdrop_material,
                Some(material)
            );
        });
    }
}

/// Structural font propagation is scale-neutral; text consumers apply accessibility.
/// Keep this shared by connected layout, prepared geometry and both paint paths.
/// Resolve every inherited property from the same source in all three paths.
pub(crate) fn cascade_node_font(
    widget: &dyn crate::Widget,
    parent: &openapp_style::ComputedStyle,
    read: StyleRead,
    typographic_root: bool,
) -> openapp_style::ComputedStyle {
    // w5-82 — a TYPOGRAPHIC ROOT (the node's mount declaration,
    // `MountCtx::typographic_root`, read by the caller off the arena) starts
    // from the body of the theme in scope: the cascade carries that theme's
    // ramp, so only the inherited SIZE resets to its body step (finitized as
    // the cascade root is); the family, the weight, the ink and the ramp
    // itself still flow. Every style walk cascades through here, so they all
    // agree. A detached widget owns no node, so it declares nothing.
    let reset;
    let parent = if typographic_root {
        let mut root = parent.clone();
        let body = parent.type_scale.body;
        root.font_size = if body.is_finite() && body > 0.0 {
            body
        } else {
            openapp_style::ComputedStyle::root_default().font_size
        };
        reset = root;
        &reset
    } else {
        parent
    };
    match widget.style_properties() {
        // The overlay itself is `StyleProps::overlay_inherited` — the ONE
        // inherited-cascade step (badge-chip-styled), shared with the inline
        // parts that have no arena node of their own. It is read for THIS
        // walk: a MEASURE walk subscribes the layout-affecting declarations
        // and PEEKS the paint-only ones, so a colour write repaints the
        // subtree without re-measuring it (card `style-one-storage`); a PAINT
        // walk subscribes them all.
        Some(props) => props.overlay_inherited(parent, matches!(read, StyleRead::Layout)),
        None => parent.clone(),
    }
}

/// Whether `widget`'s cascaded style IS its parent's: it opens no theme scope,
/// is no typographic root and declares no inherited property, so
/// [`cascade_step`] would return a copy of the parent's style and read no
/// signal. A walk may then hand the parent's style on without copying it.
pub(crate) fn hands_on_parent_style(widget: &dyn crate::Widget, typographic_root: bool) -> bool {
    !typographic_root
        && widget.theme_scope().is_none()
        && widget
            .style_properties()
            .is_none_or(|props| !props.declares_inherited())
}

/// Which walk is cascading: a PAINT walk subscribes every declared inherited
/// field, a LAYOUT / measure walk only the layout-affecting ones (see
/// [`openapp_style::StyleProps::inherited`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleRead {
    /// The paint walk (and geometry preparation): subscribe everything.
    Paint,
    /// The measure / reconcile walk: subscribe only what moves the box.
    Layout,
}

/// **The ONE per-node cascade step** every style walk shares — the connected
/// paint walk, geometry preparation, the layout reconcile, and the overlay
/// cascade resolver that climbs a declaring node's ancestors. A theme-scope
/// node re-roots BOTH channels (its scoped cascade root + resolved `Theme`);
/// then the node's own inherited declarations cascade onto that parent.
pub(crate) fn cascade_step(
    widget: &dyn crate::Widget,
    parent: &openapp_style::ComputedStyle,
    app_theme: &std::rc::Rc<openapp_style::Theme>,
    read: StyleRead,
    typographic_root: bool,
) -> (
    openapp_style::ComputedStyle,
    std::rc::Rc<openapp_style::Theme>,
) {
    match widget.theme_scope() {
        Some(scope) => {
            if matches!(read, StyleRead::Paint) {
                let _ = widget.theme_scope_paint_rev();
            }
            (
                cascade_node_font(widget, &scope.root, read, typographic_root),
                std::rc::Rc::clone(&scope.theme),
            )
        }
        None => (
            cascade_node_font(widget, parent, read, typographic_root),
            std::rc::Rc::clone(app_theme),
        ),
    }
}

/// **Group opacity — the ONE resolution.** The alpha at which the runtime
/// composites `widget`'s whole subtree as ONE layer: the node's OWN
/// [`StyleProps::opacity`] (the [`Styled::opacity`] property). Opacity is a
/// RESET property, so an ancestor's value never reaches it — nested groups
/// multiply by nesting their layers. Unset or non-finite ⇒ `1.0` (no layer);
/// otherwise clamped to `[0.0, 1.0]`.
///
/// A SUBSCRIBING read (`MaybeSignal::get`): the paint walk calls it inside the
/// node's `PaintOnly` tracking scope, so a bound `Signal<f32>` repaints the
/// group without a relayout. Reads outside a tracking scope (damage) use
/// [`node_group_opacity_untracked`].
pub(crate) fn node_group_opacity(widget: &dyn crate::Widget) -> f32 {
    resolve_group_opacity(
        widget
            .style_properties()
            .and_then(|p| p.opacity.as_ref())
            .map(MaybeSignal::get),
    )
}

/// [`node_group_opacity`] without subscribing (`MaybeSignal::peek`) — for the
/// damage walks, which run outside any widget's tracking scope.
pub(crate) fn node_group_opacity_untracked(widget: &dyn crate::Widget) -> f32 {
    resolve_group_opacity(
        widget
            .style_properties()
            .and_then(|p| p.opacity.as_ref())
            .map(MaybeSignal::peek),
    )
}

/// **The STATE layer — the ONE resolution**. The alpha at
/// which the runtime composites `widget`'s whole subtree for its live
/// pseudo-state `bits`, under the node's (scoped) `theme`:
///
/// - a DISABLED subtree ROOT (`DISABLED && !DISABLED_INHERITED`): its disabled
///   opacity — [`crate::Widget::state_opacity`], else the theme's
///   `defaults::disabled_opacity` (a container, plain content);
/// - a node INSIDE a disabled subtree: `1.0` — the root's layer already dims
///   it, and nothing inside has a pointer state;
/// - otherwise: its hover / focus / active / selected rung opacity, else `1.0`.
///
/// Non-finite ⇒ `1.0`; otherwise clamped to `[0, 1]`. Multiplied with
/// [`node_group_opacity`] into ONE `push_layer` by `paint_subtree`.
pub(crate) fn node_state_opacity(
    widget: &dyn crate::Widget,
    theme: &openapp_style::Theme,
    bits: crate::PseudoBits,
) -> f32 {
    use crate::arena::pseudo::{DISABLED, DISABLED_INHERITED};
    let declared = if bits & DISABLED != 0 {
        if bits & DISABLED_INHERITED != 0 {
            return 1.0;
        }
        Some(
            widget
                .state_opacity(theme, crate::PseudoStateRead::decode(bits))
                .unwrap_or_else(|| openapp_style::defaults::disabled_opacity(theme)),
        )
    } else {
        widget.state_opacity(theme, crate::PseudoStateRead::decode(bits))
    };
    resolve_group_opacity(declared)
}

/// **The ONE layer opacity the runtime composites a node in**:
/// its group opacity ([`crate::Styled::opacity`]) × its state-rung
/// opacity for the live pseudo-state `bits` under its (scoped) `theme` — a
/// disabled subtree's dim at its root, a declared hover / focus / active rung
/// at the node ([`crate::Widget::state_opacity`]). `paint_subtree` pushes
/// exactly this; a detached fixture that stands in for the runtime pushes it
/// too, so a fixture can never paint a disabled widget undimmed.
pub fn node_layer_opacity(
    widget: &dyn crate::Widget,
    theme: &openapp_style::Theme,
    bits: crate::PseudoBits,
) -> f32 {
    node_group_opacity(widget) * node_state_opacity(widget, theme, bits)
}

fn resolve_group_opacity(declared: Option<f32>) -> f32 {
    match declared {
        Some(alpha) if alpha.is_finite() => alpha.clamp(0.0, 1.0),
        _ => 1.0,
    }
}

#[cfg(test)]
mod typography_overlay_tests {
    use super::*;
    struct Probe {
        props: StyleProps,
    }
    impl crate::Renderable for Probe {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for Probe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn type_name(&self) -> &'static str {
            "TypographyProbe"
        }
        fn style_properties(&self) -> Option<&StyleProps> {
            Some(&self.props)
        }
    }
    /// Inherited text properties overlay the node's already-resolved style
    /// without resetting its box fields. The `style_override` overlay does
    /// not exist, so the already-resolved style a node starts from is its
    /// parent's.
    #[test]
    fn inherited_text_properties_preserve_resolved_box_style() {
        // `background` rides the cascade UNRESOLVED and is crate-private to
        // openapp-style, so the parent is seeded through a `Style` overlay.
        let mut parent = openapp_style::cascade(
            &openapp_style::ComputedStyle::root_default(),
            &openapp_style::Style::default().with_background(openapp_paint::Color::rgb(30, 30, 30)),
        );
        parent.padding = openapp_geo::Insets::uniform(9.0);
        parent.corner_radius = 12.0;
        parent.opacity = 0.4;
        let probe = Probe {
            props: StyleProps::default()
                .with_font_size(openapp_style::FontSize::Px(27.0))
                .with_letter_spacing(3.0),
        };
        let expected = parent.clone();
        let actual = cascade_node_font(&probe, &parent, StyleRead::Paint, false);
        assert_eq!(actual.font_size, 27.0);
        assert_eq!(actual.letter_spacing, 3.0);
        let t = openapp_style::Theme::light();
        assert!(
            matches!((actual.fill(&t), expected.fill(&t)), (openapp_paint::Paint::Solid(a), openapp_paint::Paint::Solid(b)) if a == b)
        );
        assert_eq!(actual.padding, expected.padding);
        assert_eq!(actual.corner_radius, expected.corner_radius);
        assert_eq!(actual.opacity, expected.opacity);
        assert_eq!(actual.declared_border(), expected.declared_border());
        assert_eq!(actual.declared_shadow(), expected.declared_shadow());
    }
}

// ─── the `line_height` multiplier-vs-pixels dev advisory (Card D / G3(b)) ───

/// A finite `line_height` multiplier at or above this value is almost certainly
/// a pixel size mistaken for a multiplier. See the module docs for the
/// `0.8..=3.0` legit range and why `3.0..8.0` is deliberately left alone.
#[cfg(debug_assertions)]
pub(crate) const IMPLAUSIBLE_LINE_HEIGHT_MULTIPLIER: f32 = 8.0;

/// Debug-only advisory: if `h` is a *finite* multiplier `>= 8.0` — the
/// px-mistake tell — emit ONE `warn` trace event named
/// `"widgets::line_height_looks_like_pixels"` (the string the behavioral
/// witness keys on via `TestSubscriber::count_events_named`; the `event!` macro
/// requires a string literal, so it is spelled inline). Non-finite /
/// non-positive values are the finiteness SSOT's job (they resolve to "no
/// override") and are intentionally NOT flagged here, so this fires exactly on
/// the "you passed pixels" case (e.g. `20.0`). Callers pass the RAW builder
/// argument, before sanitizing. Never panics; never mutates. In release this
/// inlines to nothing.
#[inline]
pub(crate) fn debug_warn_line_height_looks_like_pixels(h: f32) {
    #[cfg(debug_assertions)]
    if h.is_finite() && h >= IMPLAUSIBLE_LINE_HEIGHT_MULTIPLIER {
        openapp_trace::event!(
            "widgets::line_height_looks_like_pixels",
            "level" => "warn",
            "value" => h,
            "hint" => "line_height is a MULTIPLIER (CSS line-height), not pixels: \
                       ~0.8..=3.0 is typical. .line_height(20.0) makes a ~20x line box, \
                       NOT a 20px one. For a fixed pixel line box set font_size(px) + a \
                       small multiplier.",
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = h;
}

#[cfg(test)]
mod line_height_hint_tests {
    use super::*;
    use std::panic::catch_unwind;

    /// The advisory is NON-BRITTLE: it must never panic, for ANY input — that is
    /// the whole reason it is a trace warn and not a `debug_assert!`. Covers the
    /// px-mistake value, the BUG #18 pathological `1e30`, the grey zone, and the
    /// non-finite domain.
    #[test]
    fn advisory_never_panics_for_any_input() {
        for h in [
            0.0_f32,
            0.8,
            1.5,
            3.0,
            7.9,
            8.0,
            20.0,
            1e30,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ] {
            let r = catch_unwind(|| debug_warn_line_height_looks_like_pixels(h));
            assert!(r.is_ok(), "advisory must never panic (got a panic for {h})");
        }
    }
}
