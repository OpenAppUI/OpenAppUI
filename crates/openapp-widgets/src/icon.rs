//! [`Icon`] — the standalone vector-glyph display widget.
//!
//! It renders an [`openapp_paint::Icon`] resource (an SVG-backed glyph) at a
//! chosen logical size, in the ink the resource's color ladder picks.
//!
//! # Relation to `openapp_paint::Icon` (the resource)
//!
//! `openapp_widgets::Icon` (this widget) and `openapp_paint::Icon` (the
//! resource) are distinct types in distinct crates with the same short name,
//! as with [`ImageWidget`](crate::ImageWidget) and `openapp_paint::Image`.
//! This module names the resource `openapp_paint::Icon`, so there is no
//! in-crate collision: the widget owns a resource by value and paints it.
//!
//! # Paint
//!
//! The SVG render walker, the per-`(size, scale_factor, tint)` raster cache
//! and the color ladder all live in `openapp-paint`, next to the resource, so
//! every icon-bearing control shares them. This widget is a thin consumer:
//!
//! 1. [`Renderable::paint`] reads `ctx.scale_factor` — the device-pixel ratio
//!    the raster cache keys on — so a 2× display gets a 2× raster.
//! 2. It fits the intrinsic size, undistorted, to the solved `bounds` (see
//!    [`Icon`] "Size"), calls the resource's
//!    [`openapp_paint::Icon::rasterized_image_or_tinted`], and draws the
//!    returned [`openapp_paint::Image`] with
//!    [`openapp_paint::Painter::draw_image`].
//! 3. The ink comes from the [`Styled`](openapp_widget::Styled) properties:
//!    the widget's own `.color(..)` is the ladder's top rung, the cascade's
//!    foreground its last (see [`Icon`] "Ink"). The widget resolves neither
//!    rule itself — it hands both inks to the resource's one ladder.

#[cfg(test)]
use openapp_geo::{Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{PaintCtx, Renderable, Widget};

/// Standalone vector-glyph display widget.
///
/// Renders an [`openapp_paint::Icon`] resource at a chosen logical size. Leaf
/// widget — no children, not focusable, mirroring the `Image` widget's leaf
/// shape.
///
/// ## Accessibility
///
/// An icon built from an in-house glyph (`owned_icon(OpenIcon::Save)`) is
/// announced as an [`openapp_a11y::AxRole::Image`] named by the glyph
/// ("Save"). A raw SVG carries no name and stays silent by default, as a
/// decorative `<img alt="">` on the web; name a meaningful one with
/// `.accessibility_label("Warning")`. Silence a decorative in-house glyph with
/// `.accessibility_hidden()`.
///
/// Construct via the [`icon`] free function (mirroring `image(...)`); size it
/// with the [`Sizable`](openapp_widget::Sizable) builders and set the ink via
/// `Styled::color`.
///
/// ## Size
///
/// One API — `Sizable` (`.width(..)`, `.height(..)`, their min/max clamps) —
/// and ONE box, solved by the layout engine with the resource's intrinsic
/// aspect ratio ([`LayoutStyle::aspect_ratio`](openapp_widget::LayoutStyle)):
///
/// - unsized, the icon is its INTRINSIC size (the SVG's `width`/`height`,
///   else its viewBox, in logical px);
/// - `.width(w)` alone derives the height, `.height(h)` alone the width — a px
///   extent or a percent of the parent alike;
/// - both declared, the box is as declared and the glyph fits it, centred;
/// - a parent narrower than the icon clamps it (an implicit
///   `.max_width(Dimension::Percent(1.0))`, the CSS image convention, unless
///   you set your own `.max_width(..)`) and the height follows the ratio — an
///   icon never overflows its parent's width.
///
/// Paint fits the glyph, undistorted and centred, into the solved box. It
/// never enlarges an UNSIZED icon past its intrinsic size: a stretched cell
/// (a `column()`'s cross axis, a container's fill) leaves the glyph at its
/// intrinsic size, centred.
///
/// ## Ink
///
/// Resolved by the resource's colour ladder (`openapp_paint::Icon`, "Colour
/// ladder"), strongest first: this widget's own `.color(..)` (static or a
/// reactive `Signal<Color>`); a `Tinted` resource's tint; an `Original`
/// resource's authored colours (a parent's colour never flattens artwork);
/// otherwise — a `Template` glyph — the cascade's foreground, so a monochrome
/// glyph follows a parent `.color(..)`, the host control and a `with_theme`
/// scope with no call.
///
/// ## Resolution-independence (the behavioral observable)
///
/// `paint()` hands `ctx.scale_factor` to the resource so the C1a
/// per-`(size, scale_factor)` cache rasters at device resolution: a glyph asked
/// to paint at `scale_factor = 2.0` blits twice the device pixels of `1.0`.
pub struct Icon {
    /// The accessibility declaration (`Accessible`: hidden, name, role).
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The retained vector resource. The resource holds a parsed
    /// `usvg::Tree` plus its per-`(size, scale_factor, ink)` Skia raster
    /// cache, and carries its rendering intent (template / original / tinted).
    /// Held by value; the `&self` `Renderable::paint` body calls its `&self`
    /// rasterize entry.
    resource: openapp_paint::Icon,
    flip_in_rtl: bool,
    /// The ONE style storage. Its declared `color`
    /// is the glyph's OWN ink — the top rung of the colour ladder
    /// (`openapp_paint::Icon`, "Colour ladder"). Box properties and states are
    /// rejected (see `impl Styleable`).
    slots: StyleSlots<StyleProps>,
}

// Hand-rolled: `StyleProps` holds signal handles and is not `Debug`.
impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Icon")
            .field("resource", &self.resource)
            .field("sizing", &self.sizing)
            .finish_non_exhaustive()
    }
}

/// Free-fn constructor for the [`Icon`] display widget (mirrors the would-be
/// `image(...)` convenience).
///
/// Wraps the given [`openapp_paint::Icon`] resource unsized (its intrinsic
/// size — see [`Icon`] "Size"), in the ink its colour ladder picks.
pub fn icon(icon: impl Into<openapp_paint::Icon>) -> Icon {
    Icon {
        ax: openapp_widget::AxDecl::default(),
        sizing: openapp_widget::LayoutStyle::default(),
        resource: icon.into(),
        flip_in_rtl: false,
        slots: StyleSlots::default(),
    }
}

/// The style storage. An icon honors the inherited `color` as its glyph ink
/// (see [`Icon`] "Ink"). It paints no box of its own and no pseudo-state, so
/// every box property and every state is rejected loudly: wrap it in a
/// `container()` for a background, border, padding, radius or shadow.
impl Styleable for Icon {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: StyleTarget) -> bool {
        false
    }
}

impl Icon {
    /// Declare directional artwork that reflects horizontally in RTL.
    /// Nondirectional artwork retains its authored orientation by default.
    pub fn flip_in_rtl(mut self, flip: bool) -> Self {
        self.flip_in_rtl = flip;
        self
    }

    /// The resource's intrinsic size — what an unsized icon measures at (a
    /// non-finite or non-positive extent measures as zero).
    fn natural_size(&self) -> Size {
        let (w, h) = self.resource.intrinsic_size();
        let clean = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        Size {
            width: clean(w),
            height: clean(h),
        }
    }

    /// Whether the author gave this icon an explicit layout box
    /// (`.width(..)` / `.height(..)` through `Sizable`).
    fn declares_layout_box(&self) -> bool {
        let definite = |d: Option<openapp_style::Dimension>| {
            matches!(
                d,
                Some(openapp_style::Dimension::Px(_) | openapp_style::Dimension::Percent(_))
            )
        };
        definite(self.sizing.width) || definite(self.sizing.height)
    }

    /// The glyph's draw box inside the solved `bounds` (see [`Icon`] "Size"):
    /// the intrinsic size scaled uniformly — to fill a declared layout box,
    /// otherwise only down to fit.
    fn draw_size(&self, bounds: Size) -> Size {
        let preferred = self.natural_size();
        if preferred.width <= 0.0 || preferred.height <= 0.0 {
            return preferred;
        }
        let fit = (bounds.width / preferred.width).min(bounds.height / preferred.height);
        let scale = if !fit.is_finite() || fit < 0.0 {
            1.0
        } else if self.declares_layout_box() {
            fit
        } else {
            fit.min(1.0)
        };
        Size {
            width: preferred.width * scale,
            height: preferred.height * scale,
        }
    }
}

impl Renderable for Icon {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The draw box (see `Icon` "Size"): the intrinsic size fitted to the
        // solved bounds without distortion. CENTERED
        // within the resolved bounds: when a parent hands the widget MORE room
        // than the draw box (a Container's family `align_self: Stretch`
        // default, or the sole-child fill base), a top-left-anchored glyph
        // drifts to the corner of its cell — the Sonata transport-bar
        // misalignment class. When bounds == draw box (the normal
        // exactly-sized layout answer) the centering is a no-op.
        let draw_size = self.draw_size(bounds.size);
        if draw_size.width <= 0.0 || draw_size.height <= 0.0 {
            return;
        }
        let dest = centered_draw_box(bounds, draw_size);

        // `ctx.scale_factor` (the device-pixel ratio) is handed to the resource
        // so its per-(size, scale_factor) cache rasters at DEVICE resolution —
        // this is the resolution-independence lever the behavioral gate asserts.
        let scale = ctx.scale_factor;

        // The two inks the resource's colour ladder resolves, read exactly as
        // `Text` reads its ink: this glyph's OWN `.color(..)` as given
        // (subscribing — a bound `Signal<Color>` repaints) and the cascade's
        // foreground (a parent `.color`, the host control, a `with_theme`
        // scope). Accessibility colour adaptation is not a paint-time step: it
        // is applied once to the theme's role tokens at ingestion.
        let ink = openapp_paint::IconInk::inherited(
            // The cascade's ink, resolved against the theme THIS node paints
            // under (card `role-valued-colors`: the one read path).
            ctx.theme.ink(ctx.app_theme()),
        )
        // The DECLARED ink (not the resolved one): the ladder's top rung is
        // what this glyph says, which a resolved colour cannot tell apart
        // from an inherited one of the same value.
        .with_own(
            self.style_properties()
                .and_then(|declared| declared.color.as_ref())
                .map(|c| c.get().resolve(ctx.app_theme())),
        );

        // Rasterize at the resolved (logical size, scale_factor) through the
        // C1a per-(size, scale_factor, tint) cache, then blit the returned
        // painter handle via the EXISTING Painter::draw_image (no new
        // primitive). A `None` (degenerate raster, zero device extent) is a
        // no-op paint, matching `Image`'s decode-failure no-op.
        if let Some(image) =
            self.resource
                .rasterized_image_or_tinted(draw_size.width, draw_size.height, scale, ink)
        {
            openapp_paint::draw_image_maybe_mirrored(
                ctx.painter,
                &image,
                dest,
                self.flip_in_rtl && ctx.direction.is_rtl(),
            );
        }
    }
}

impl openapp_widget::Sizable for Icon {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_label`,
/// `accessibility_role`, `accessibility_hidden`); see [`Icon`]
/// "Accessibility".
impl openapp_widget::Accessible for Icon {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Icon {
    fn style_properties(&self) -> Option<&StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// An [`openapp_a11y::AxRole::Image`] named by an in-house glyph's
    /// baked-in name, or by the declaration; a raw SVG with nothing declared
    /// publishes no node (see [`Icon`] "Accessibility").
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let glyph_name = self.resource.semantic_name().map(str::to_owned);
        if !self.ax.opted_in() && glyph_name.is_none() {
            return None;
        }
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Image)
                .with_name(glyph_name),
        )
    }

    /// The declared `Sizable` box plus what the engine needs to solve it as ONE
    /// box (see [`Icon`] "Size"): the intrinsic aspect ratio, so a single
    /// declared axis — or a clamp — derives the other; and a `max_width` of
    /// 100% (unless the author set one), so a narrower parent clamps the icon
    /// instead of being overflowed. A degenerate intrinsic size contributes
    /// neither.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        let intrinsic = self.natural_size();
        if intrinsic.width > 0.0 && intrinsic.height > 0.0 {
            style.aspect_ratio = Some(intrinsic.width / intrinsic.height);
            style
                .max_width
                .get_or_insert(openapp_style::Dimension::Percent(1.0));
        }
        style
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — no children.
    }

    fn type_name(&self) -> &'static str {
        "Icon"
    }

    /// The connected intrinsic-size channel: the resource's intrinsic size,
    /// independent of the proposed width. The ONE measure path — a declared
    /// or clamped axis is derived by the engine from `layout_style`'s aspect
    /// ratio, never here.
    // U5-17: a width-independent leaf declares only the constant shorthand.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.natural_size().into())
    }
}

/// The icon's draw box CENTERED within its resolved bounds. When bounds match
/// the declared size (the exactly-sized layout answer, the normal case) this
/// is the identity; when a parent hands MORE room (a `Container`'s family
/// `align_self: Stretch` default, the sole-child fill base), the glyph centers
/// instead of drifting to the cell's top-left corner (the Sonata transport-bar
/// misalignment class). Never offsets negatively: bounds SMALLER than the
/// declared box keep the origin (the overflow is the caller's clip problem,
/// unchanged from the top-left-anchor era).
fn centered_draw_box<S>(
    bounds: openapp_geo::space::Rect<S>,
    draw_size: Size,
) -> openapp_geo::space::Rect<S> {
    let offset = openapp_geo::Alignment::Center.resolve_clamped(bounds.size, draw_size);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x + offset.x,
            bounds.origin.y + offset.y,
        ),
        size: draw_size,
    }
}

#[cfg(test)]
mod centered_draw_box_tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(x, y),
            size: Size {
                width: w,
                height: h,
            },
        }
    }

    /// Exactly-sized bounds (the normal layout answer) — identity, byte-
    /// identical to the old top-left anchor.
    #[test]
    fn exact_bounds_are_identity() {
        let b = rect(10.0, 20.0, 16.0, 16.0);
        let d = centered_draw_box(
            b,
            Size {
                width: 16.0,
                height: 16.0,
            },
        );
        assert_eq!(d, b);
    }

    /// Oversized bounds (stretched cell) — the declared box centers. A
    /// 16x16 glyph in a 40x40 cell sits at +12/+12, not the corner.
    #[test]
    fn oversized_bounds_center_the_declared_box() {
        let d = centered_draw_box(
            rect(100.0, 700.0, 40.0, 40.0),
            Size {
                width: 16.0,
                height: 16.0,
            },
        );
        assert_eq!(d, rect(112.0, 712.0, 16.0, 16.0));
    }

    /// Undersized bounds never offset negatively — the origin holds.
    #[test]
    fn undersized_bounds_keep_the_origin() {
        let d = centered_draw_box(
            rect(5.0, 5.0, 8.0, 8.0),
            Size {
                width: 16.0,
                height: 16.0,
            },
        );
        assert_eq!(d, rect(5.0, 5.0, 16.0, 16.0));
    }
}
