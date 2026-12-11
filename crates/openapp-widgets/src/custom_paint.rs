//! `CustomPaint` — the closure-painting leaf widget (the COMPOSITION half of
//! the path builder).
//!
//! The geometry primitive (`PathBuilder` / `PathSegment`) lives in
//! `openapp-paint`; this widget lets app code draw anything into a
//! fixed-size box via a `|painter, size|` paint body, composing the
//! ALREADY-WIRED `Painter::fill_path` / `stroke_path` / `fill_rect` ops. This is
//! the consumer-facing leaf for the custom-drawing case `docs/ARCHITECTURE.md`
//! describes (a custom `Renderable::paint` that computes a path and calls
//! `ctx.painter.stroke_path(..., &openapp_paint::Stroke::default())`).
//!
//! ## Storage idiom
//!
//! The draw body is stored as a `Box<dyn Fn(&mut LocalPaintScope<'_>, Size)>` — the same
//! boxed-closure idiom the framework uses for a stored handler. A `Box<dyn Fn>`
//! (NOT a fixed path) is what makes data-driven / animated geometry expressible.
//!
//! ## Reactive-by-design
//!
//! The stored closure is a per-frame PAINT BODY, not an `on_*(handler)` callback
//! / `*Event` surface — so this widget is reactive-by-design compliant. The
//! interaction handling is inert (`handle` → [`EventResult::Ignored`], as for
//! every paint-only leaf).
//!
//! ## Sizing — the EXISTING `Widget::layout_style()` hook (constraint a)
//!
//! The requested logical size routes through the already-shipped
//! [`Widget::layout_style`] hook as a
//! FIXED clamp (`min_* == max_* == Dimension::Px(size)`) over the EXISTING
//! [`LayoutStyle`] `min_*`/`max_*` fields — so the connected-tree reconciler
//! resolves the box to exactly the requested size WITHOUT a new
//! runtime-dispatched trait method. This
//! is why it needs neither the `LayoutStyle` width/height fields nor `Sizable`.
//!
//! **AIRTIGHT SWEEP-03 — the intrinsic clamp is per-axis OVERRIDABLE.** The
//! `self.size` fixed clamp is only the DEFAULT: a `Sizable` builder declared on
//! an axis (`.width()`/`.height()` OR an explicit `.min_*()/.max_*()`) opts that
//! axis OUT of the intrinsic ceiling, so a declared preferred size resolves
//! instead of being silently re-ceilinged to `self.size`. With no size builder
//! the box still resolves to `self.size`. See [`CustomPaint::layout_style`].

use openapp_geo::{Size, WidgetId};
use openapp_paint::LocalPaintScope;
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Widget};

/// The boxed draw body. It receives the
/// live `&mut LocalPaintScope<'_>` (the owner-scoped local draw surface —
/// `fill_path`/`stroke_path`/`fill_rect`/…) and the resolved logical [`Size`],
/// and paints in the box's LOCAL coordinate space (origin = ZERO; the checked
/// [`PaintCtx::with_local`] entry installs the canonical widget origin once).
type DrawFn = Box<dyn Fn(&mut LocalPaintScope<'_>, Size)>;

/// A leaf widget that draws an arbitrary path/shape into a fixed-size box via a
/// user-supplied paint closure.
///
/// The closure receives the live `&mut LocalPaintScope<'_>` (the owner-scoped local draw surface
/// — `fill_path`/`stroke_path`/`fill_rect`/…) and the resolved logical [`Size`],
/// and paints in the box's LOCAL coordinate space (origin = ZERO; the checked
/// [`PaintCtx::with_local`] entry installs the canonical widget origin once).
///
/// The closure is a PAINT BODY, not an `on_*` callback — reactive-by-design
/// compliant (a closure observed each frame, not an event handler).
///
/// **Scale doctrine (characterization, pinned by the env-churn
/// witness):** the closure paints in LOGICAL coordinates and is RE-INVOKED on
/// every paint — a device-scale change therefore re-runs it and the painter
/// applies the new scale underneath; the closure itself has no direct scale
/// access and needs none. Do not cache device-pixel geometry across frames.
///
/// ```no_run
/// use openapp_widgets::CustomPaint;
/// use openapp_geo::Size;
/// use openapp_geo::space::{Local, Rect};
/// use openapp_paint::{Color, Paint};
///
/// let w = CustomPaint::new(Size { width: 50.0, height: 30.0 }, |painter, size| {
///     painter.fill_rect(
///         Rect::<Local>::new(0.0, 0.0, size.width, size.height),
///         &Paint::Solid(Color::rgba(0x20, 0x80, 0xF0, 0xFF)),
///     );
/// });
/// ```
pub struct CustomPaint {
    /// The accessibility declaration (`Accessible`): a custom-painted figure
    /// publishes only what the app declares.
    ax: openapp_widget::AxDecl,
    geometry_bounds: openapp_widget::GeometryBounds,
    sizing: openapp_widget::LayoutStyle,
    /// The requested logical size. Routed through [`Widget::layout_style`] as a
    /// FIXED clamp (`min_* == max_* == Dimension::Px(size)`) so the connected-tree
    /// reconciler resolves the box to exactly this — WITHOUT a new trait method.
    size: Size,
    /// The user paint body, stored as a boxed closure. Receives the
    /// live `&mut LocalPaintScope<'_>` + the resolved [`Size`].
    draw: DrawFn,
}

impl CustomPaint {
    /// Inherent ctor: the requested logical size + the draw closure. The closure
    /// is boxed into the `DrawFn` field; `size` flows through
    /// [`Widget::layout_style`] as a fixed clamp.
    /// Local callbacks cannot clear a runtime-owned clip or access native canvases.
    /// ```compile_fail
    /// use openapp_widgets::CustomPaint;
    /// use openapp_geo::Size;
    /// let _ = CustomPaint::new(Size { width: 20.0, height: 20.0 }, |p, _| {
    ///     p.clear_active_clip();
    /// });
    /// ```
    pub fn new(size: Size, draw: impl Fn(&mut LocalPaintScope<'_>, Size) + 'static) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            size,
            draw: Box::new(draw),
        }
    }
}

/// Free-fn constructor (the catalog idiom; mirrors `pub fn chip(...)` /
/// `pub fn segmented_control(...)`). Convenience over [`CustomPaint::new`].
pub fn custom_paint(
    size: Size,
    draw: impl Fn(&mut LocalPaintScope<'_>, Size) + 'static,
) -> CustomPaint {
    CustomPaint::new(size, draw)
}

impl Renderable for CustomPaint {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if self.geometry_bounds.is_bound() {
            ctx.with_local(&self.geometry_bounds, |painter| {
                (self.draw)(painter, bounds.size)
            });
        } else {
            ctx.with_detached_local(|painter| (self.draw)(painter, bounds.size));
        }
    }
}

impl openapp_widget::Sizable for CustomPaint {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders. A custom-painted figure publishes
/// nothing by default (the closure's pixels carry no meaning the framework can
/// read); a plot or a meaningful glyph declares what it is:
/// `custom_paint(..).accessibility_role(AxRole::Image).accessibility_label("Sales by month")`.
/// A declared name alone publishes an [`openapp_a11y::AxRole::Image`].
impl openapp_widget::Accessible for CustomPaint {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for CustomPaint {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// Published only when the app declared a role or a name; the default
    /// role is [`openapp_a11y::AxRole::Image`] (a declared role replaces it).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.ax
            .opted_in()
            .then(|| openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Image))
    }

    // Heat 3 / U5-1 c — the requested size is its one size door.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Self-managing leaf — no children.
    }

    fn type_name(&self) -> &'static str {
        "CustomPaint"
    }

    /// Route the requested size through the EXISTING `Widget::layout_style()`
    /// hook as a FIXED clamp (`min_* == max_* == Dimension::Px(size)`) over the
    /// already-existing [`LayoutStyle`] `min_*`/`max_*` fields — ZERO new
    /// runtime-dispatched trait methods.
    ///
    /// CustomPaint layers its intrinsic
    /// FIXED clamp (`min_* == max_* == Dimension::Px(self.size)`) UNDER the
    /// [`Sizable`](openapp_widget::Sizable)-declared `sizing` overlay, but the intrinsic clamp on each
    /// axis applies ONLY when the user pinned NOTHING on that axis — neither the
    /// preferred size (`.width()`/`.height()`) NOR an explicit min/max.
    ///
    /// The footgun this gate closes: Taffy clamps the PREFERRED size by `max_*`,
    /// so an UNCONDITIONAL `max_* == self.size` fallback re-ceilinged a declared
    /// `.width(120)` back down to the intrinsic `self.size.width` — silently
    /// nullifying `.width()`/`.height()` while `.min_width()/.max_width()`
    /// (which OVERWRITE the fallback) WERE honored: the same widget, sibling
    /// builders, OPPOSITE outcome. Gating the per-axis intrinsic min/max on the
    /// corresponding declared width/height being UNSET makes a user `.width()`
    /// suppress the intrinsic ceiling on that axis (so `120` resolves), at parity
    /// with `.min/.max`, while a CustomPaint with NO size builder still resolves
    /// to its intrinsic `self.size` (the default "size IS the contract").
    fn layout_style(&self) -> LayoutStyle {
        let declared = openapp_widget::Sizable::into_layout_style(self);
        // The intrinsic clamp on an axis applies ONLY when the user declared
        // neither a preferred size NOR an explicit min/max on that axis — a
        // declared `.width()`/`.height()` opts the axis out of the intrinsic
        // ceiling so Taffy does not re-clamp the declared preferred size.
        let intrinsic_w = declared.width.is_none();
        let intrinsic_h = declared.height.is_none();
        let mut style = declared;
        style.min_width = declared
            .min_width
            .or_else(|| intrinsic_w.then_some(Dimension::Px(self.size.width)));
        style.max_width = declared
            .max_width
            .or_else(|| intrinsic_w.then_some(Dimension::Px(self.size.width)));
        style.min_height = declared
            .min_height
            .or_else(|| intrinsic_h.then_some(Dimension::Px(self.size.height)));
        style.max_height = declared
            .max_height
            .or_else(|| intrinsic_h.then_some(Dimension::Px(self.size.height)));
        style
    }
}
