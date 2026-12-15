//! Shared box styling, effect history and allocation diagnostics.
use crate::{PaintCtx, SurfaceStyle};
use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{finitize_length, BoxInsets, Insets, Size, WidgetId};
type Rect = SpaceRect<Committed>;
use openapp_paint::{Paint, Path, Shadow};
use openapp_style::{Border, ResolvedBorder, ResolvedOutline, ShadowStyle};
use std::cell::Cell;

/// Effect history and debug allocation diagnostics without a duplicate style carrier.
/// Widgets that already own StyleProps use this state and pass their resolved
/// values; surface parts use SurfaceChrome to pair it with SurfaceStyle.
/// No rectangle or content layout is retained here.
///
/// ```
/// use openapp_widget::SurfacePaintState;
/// use openapp_style::ShadowStyle;
/// use openapp_geo::Insets;
/// assert_eq!(SurfacePaintState::default().shadow_reach(&ShadowStyle::NONE), Insets::ZERO);
/// ```
pub struct SurfacePaintState {
    painted_shadow: Cell<Shadow>,
    prepared_shadow: Cell<Shadow>,
    /// Union of the ARMED outline reach (every ring this widget can paint in
    /// any state) and the reach of the ring painted last frame. Read by the
    /// widget's `paint_overflow` BEFORE the next paint, so partial repaint both
    /// draws a ring that appears (focus gained) and erases one that goes
    /// (focus lost) — the outline twin of the prepared / painted shadow pair.
    outline_reach: Cell<Insets>,
    /// The reach of the ring painted LAST frame alone — the ink outside the
    /// bounds right now (`Widget::ink_overflow`).
    painted_outline: Cell<Insets>,
    /// The ARMED outline reach under THIS frame's theme, recorded by
    /// the widget's geometry preparation ([`Self::prepare_outline`]) — before
    /// the frame's paint, so a popup anchored to the widget clears the ring
    /// it is armed with NOW ([`Self::armed_reach`]). `None` until prepared.
    prepared_armed: Cell<Option<Insets>>,
    #[cfg(debug_assertions)]
    allocation_warning: std::rc::Rc<Cell<Option<(Size, BoxInsets)>>>,
}
impl Default for SurfacePaintState {
    fn default() -> Self {
        Self {
            painted_shadow: Cell::new(Shadow::NONE),
            prepared_shadow: Cell::new(Shadow::NONE),
            outline_reach: Cell::new(Insets::ZERO),
            painted_outline: Cell::new(Insets::ZERO),
            prepared_armed: Cell::new(None),
            #[cfg(debug_assertions)]
            allocation_warning: std::rc::Rc::new(Cell::new(None)),
        }
    }
}
impl SurfacePaintState {
    /// Prepare effect reach and diagnose an already committed visible allocation.
    /// Call from the widget's existing geometry preparation; no layout or flush
    /// is performed here. Zero-sized/collapsed allocations are quiet.
    pub fn prepare_box(
        &self,
        ctx: &crate::GeometryCtx<'_>,
        bounds: Rect,
        insets: BoxInsets,
        default_shadow: Shadow,
    ) {
        self.prepared_shadow.set(default_shadow);
        #[cfg(debug_assertions)]
        {
            if ctx.committed_bounds.is_none() {
                self.allocation_warning.set(None);
                return;
            }
            let insufficient = insets.shortfall(bounds.size) != Size::default()
                && bounds.size.width > 0.0
                && bounds.size.height > 0.0;
            ctx.arena.capabilities.set_allocation_diagnostic(
                ctx.widget_id(),
                std::rc::Rc::downgrade(&self.allocation_warning),
                insufficient.then_some((bounds, insets)),
            );
            if !insufficient {
                self.allocation_warning.set(None);
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = (ctx, bounds, insets);
    }

    /// Publish a debug warning when border plus padding cannot fit an allocation.
    /// Returns whether a new warning was emitted. Repeated identical conditions
    /// are suppressed; valid or collapsed allocations clear the diagnostic.
    /// This diagnostic-only state never controls geometry or painting. Release
    /// builds return false without retaining warning state.
    pub fn check_allocation(
        &self,
        widget_id: WidgetId,
        widget_type: &str,
        allocated: Size,
        insets: BoxInsets,
    ) -> bool {
        #[cfg(debug_assertions)]
        {
            check_allocation_state(
                &self.allocation_warning,
                widget_id,
                widget_type,
                allocated,
                insets,
            )
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = (widget_id, widget_type, allocated, insets);
            false
        }
    }
    /// Paint the current silhouette shadow and retain its previous ink reach.
    pub fn paint_shadow(&self, ctx: &mut PaintCtx<'_>, bounds: Rect, radius: f32, default: Shadow) {
        if let Some(shadow) = self.record_shadow(default) {
            ctx.painter
                .draw_shadow(&Path::rounded_rect(bounds, radius), &shadow);
        }
    }

    /// Sanitize `shadow`, retain it as this part's last-painted footprint
    /// (`shadow_reach` unions it), and return it when it INKS. The retained
    /// half of the shared box sequence — see
    /// [`crate::parts::paint_box_sequence`].
    fn record_shadow(&self, default: Shadow) -> Option<Shadow> {
        let mut shadow = default;
        shadow.blur = finitize_length(shadow.blur);
        shadow.spread = openapp_geo::finite_or(shadow.spread, 0.0);
        shadow.offset.x = openapp_geo::finite_or(shadow.offset.x, 0.0);
        shadow.offset.y = openapp_geo::finite_or(shadow.offset.y, 0.0);
        self.painted_shadow.set(shadow);
        (shadow.color.a() != 0).then_some(shadow)
    }
    /// Paint the shared resolved-surface sequence and retain its shadow footprint.
    /// This keeps styled primary surfaces on the same fill/wash/border path while
    /// damage includes both the current shadow and the shadow painted last frame.
    pub fn paint_styled_surface(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        radius: f32,
        surface: &crate::ResolvedSurface,
    ) {
        let _ = self.record_shadow(surface.shadow);
        crate::paint_resolved_surface(ctx, bounds, radius, surface);
    }

    /// Paint a border with its requested width and pattern. Takes the
    /// RESOLVED border: whether a colour inks is not answerable before it has
    /// met a theme.
    pub fn paint_border(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        radius: f32,
        border: ResolvedBorder,
    ) {
        if border.color.a() != 0 {
            openapp_paint::paint_box_border(
                ctx.painter,
                bounds,
                radius,
                &Paint::Solid(border.color),
                &border.stroke(),
            );
        }
    }
    /// Paint `outline` as a ring around `target` (whose own corner radius is
    /// `corner_radius`) through THE outline painter ([`paint_outline_ring`]),
    /// and retain the reach the NEXT frame's damage must cover: `armed` (the
    /// widest ring this widget can paint in any state — pass it every frame,
    /// focused or not) unioned with the ring painted now.
    ///
    /// Takes the RESOLVED ring (`ComputedStyle::outline(theme)`): whether a
    /// ring inks, and so how far it reaches, is not answerable before its
    /// colour has met a theme. `armed` is theme-free and conservative
    /// ([`openapp_style::armed_outline_reach`]).
    ///
    /// `target` is widget geometry (the box, the thumb, the track, the pill),
    /// assumed inside the widget's bounds; the reach is measured from it.
    pub fn paint_outline(
        &self,
        ctx: &mut PaintCtx<'_>,
        target: Rect,
        corner_radius: f32,
        outline: ResolvedOutline,
        armed: Insets,
    ) {
        paint_outline_ring(ctx, target, corner_radius, outline);
        self.outline_reach
            .set(union_overflow(armed, outline.reach()));
        self.painted_outline.set(outline.reach());
    }

    /// The outline reach the widget's `paint_overflow` unions in — the damage
    /// CONTRIBUTION: armed + last-painted ring (see [`Self::paint_outline`]),
    /// and the armed reach prepared for THIS frame ([`Self::prepare_outline`]),
    /// so a ring a theme change widens is damaged in the frame it first paints.
    /// Zero until the first paint or preparation.
    pub fn outline_reach(&self) -> Insets {
        union_overflow(
            self.outline_reach.get(),
            self.prepared_armed.get().unwrap_or(Insets::ZERO),
        )
    }

    /// Record the ARMED outline reach under the frame's theme (the
    /// widest ring any state of the widget can paint, as its paint computes
    /// `armed`). Call from the widget's geometry preparation, which runs
    /// before popups anchor and before the frame's paint.
    pub fn prepare_outline(&self, armed: Insets) {
        self.prepared_armed.set(Some(armed));
    }

    /// The ring reach a popup anchored to this widget clears:
    /// the ARMED reach prepared under THIS frame's theme. Unlike
    /// [`Self::outline_reach`] (the damage union) it holds no last-painted
    /// term, so it moves in exactly the frame the theme moves it, both ways.
    /// Before the first preparation it answers the damage union.
    pub fn armed_reach(&self) -> Insets {
        self.prepared_armed
            .get()
            .unwrap_or_else(|| self.outline_reach.get())
    }

    /// The reach of the ring painted last frame ALONE — the ink outside the
    /// bounds right now, what the widget's `ink_overflow` unions in (the skip
    /// side; `⊆` [`Self::outline_reach`]).
    pub fn painted_outline_reach(&self) -> Insets {
        self.painted_outline.get()
    }

    /// The reach of the shadow painted last frame ALONE — the shadow's ink
    /// outside the bounds right now (`⊆` [`Self::shadow_reach`], which also
    /// covers the live and prepared shadow about to be drawn).
    pub fn painted_shadow_reach(&self) -> Insets {
        shadow_overflow(self.painted_shadow.get())
    }

    /// All ink this state has outside the bounds right now: the painted shadow
    /// and the painted ring. A widget's `ink_overflow` reads this where its
    /// `paint_overflow` reads the armed / prepared unions.
    pub fn ink_reach(&self) -> Insets {
        union_overflow(self.painted_shadow_reach(), self.painted_outline_reach())
    }

    /// Current and previous shadow reach without adding a blanket widget margin.
    ///
    /// `declared` is the shadow about to be drawn, as DECLARED: this is damage
    /// arithmetic, which has no theme, so its reach is the conservative
    /// [`declared_shadow_overflow`]. The prepared and painted shadows were
    /// resolved when they were recorded and answer exactly.
    pub fn shadow_reach(&self, declared: &ShadowStyle) -> Insets {
        union_overflow(
            declared_shadow_overflow(declared),
            union_overflow(
                shadow_overflow(self.prepared_shadow.get()),
                shadow_overflow(self.painted_shadow.get()),
            ),
        )
    }
}

/// Reactive surface-part overrides paired with shared effect history.
/// Layout, preparation and painting read the same property sources. Widget
/// authors retain ownership of their control-specific content regions.
///
/// ```
/// use openapp_widget::SurfaceChrome;
/// use openapp_geo::{Insets, Size};
/// use openapp_style::Border;
/// let surface = SurfaceChrome::default();
/// let bands = surface.box_insets(Insets::uniform(8.0), Border::NONE, &openapp_style::SpacingScale::baseline());
/// assert_eq!(bands.expand(Size::default()), Size { width: 16.0, height: 16.0 });
/// ```
#[derive(Default)]
pub struct SurfaceChrome {
    /// Per-instance surface overrides; absent fields use caller defaults.
    pub style: SurfaceStyle,
    state: SurfacePaintState,
}
impl SurfaceChrome {
    /// Construct surface overrides for a part from a caller's [`SurfaceStyle`].
    ///
    /// Every field the type offers is accepted — including `padding`, which
    /// [`Self::box_insets`] resolves over the part's stock padding
    /// ([`SurfaceStyle::resolve_padding`]). A set `padding` never aborts:
    /// `Dialog::card_style(SurfaceStyle::new().padding(..))` is a legal value
    /// of a public type, reachable from ~17 public part builders.
    pub fn new(style: SurfaceStyle) -> Self {
        Self {
            style,
            ..Self::default()
        }
    }
    /// Resolve layout bands using the same surface overrides as painting.
    /// A transparent border still reserves its width.
    pub fn box_insets(
        &self,
        default_padding: Insets,
        default_border: Border,
        spacing: &openapp_style::SpacingScale,
    ) -> BoxInsets {
        BoxInsets::new(
            self.border(default_border).insets(),
            self.style.resolve_padding(default_padding, spacing),
        )
    }
    /// Resolve the rounded inner border edge for content paint and picking.
    pub fn content_clip(
        &self,
        bounds: Rect,
        default_radius: f32,
        default_border: Border,
        ramp: &openapp_style::RadiusScale,
    ) -> crate::ChildClip {
        inner_border_clip(
            bounds,
            self.radius(default_radius, ramp),
            &self.border(default_border),
        )
    }

    /// Resolve the same inner-border clip in an owner's local geometry.
    /// Popup viewport derivations retain this local band, then lower it through
    /// their actual GeometryBounds for paint and the shared ChildClip hit test.
    pub fn local_content_clip(
        &self,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        default_radius: f32,
        default_border: Border,
        ramp: &openapp_style::RadiusScale,
    ) -> (openapp_geo::space::Rect<openapp_geo::space::Local>, f32) {
        inner_border_geometry(
            bounds,
            self.radius(default_radius, ramp),
            &self.border(default_border),
        )
    }

    /// Whether any visual surface property is explicitly supplied.
    pub fn is_explicit(&self) -> bool {
        self.style.backdrop_material.is_some()
            || self.style.background.is_some()
            || self.style.border.is_some()
            || self.style.corner_radius.is_some()
            || self.style.shadow.is_some()
    }
    /// Paint shadow, fill and border using the supplied theme defaults.
    pub fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect, defaults: openapp_style::Style) {
        let radius = self.radius(
            defaults
                .corner_radius
                .map_or(0.0, |radius| radius.resolve(&ctx.theme.radius)),
            &ctx.theme.radius,
        );
        let material = self.style.backdrop_material.as_ref().map_or(
            defaults
                .backdrop_material
                .unwrap_or(openapp_paint::BackdropMaterial::NONE),
            |value| value.get(),
        );
        let has_material = material.is_enabled();
        // The fallback stays a `Background`, so a stock pack that names a ROLE
        // keeps it all the way to the resolve instead of being flattened here.
        let background = self.background(
            if has_material {
                openapp_style::Background::TRANSPARENT
            } else {
                defaults
                    .background
                    .unwrap_or(openapp_style::Background::TRANSPARENT)
            },
            ctx.app_theme(),
        );
        let border = self.border(defaults.border.unwrap_or(Border::NONE));
        // ONE box sequence (shadow, fill, wash, border) with the stateless
        // part painter; the retained half is the recorded shadow reach.
        let shadow = self.state.record_shadow(self.style.resolve_shadow(
            defaults.shadow.unwrap_or(ShadowStyle::NONE),
            ctx.app_theme(),
        ));
        if has_material {
            self.paint_shadow(
                ctx,
                bounds,
                radius,
                shadow.unwrap_or(openapp_paint::Shadow::NONE),
            );
            crate::__private::paint_surface_material(self, ctx, bounds, radius, material);
        }
        crate::parts::paint_box_sequence(
            ctx,
            bounds,
            radius,
            &background,
            // A retained PART resolves no pointer state of its own — its
            // widget hands it a fill that already carries any wash.
            crate::ResolvedSurface::NO_WASH,
            if has_material { None } else { shadow },
            Some(border.resolve(ctx.app_theme())).filter(ResolvedBorder::is_visible),
        );
    }
    /// Resolve and sanitize an unallocated radius against `ramp`, the covering
    /// cascade's radius ramp; the painter bounds it.
    pub fn radius(&self, default: f32, ramp: &openapp_style::RadiusScale) -> f32 {
        finitize_length(self.style.resolve_corner_radius(default, ramp))
    }
    /// Resolve a background override with the existing subscription behavior.
    pub fn background(
        &self,
        default: impl Into<openapp_style::Background>,
        theme: &openapp_style::Theme,
    ) -> Paint {
        self.style.resolve_background(default, theme)
    }
    /// Resolve border parameters, preserving width even for transparent colors.
    pub fn border(&self, default: Border) -> Border {
        self.style.resolve_border(default)
    }
    /// The border override RESOLVED against `theme` — what a painter takes.
    ///
    /// [`Self::border`] deliberately stays the declaration: its `insets()` is
    /// colour-free and runs on LAYOUT paths, which have no theme and must not
    /// grow one.
    pub fn resolved_border(&self, default: Border, theme: &openapp_style::Theme) -> ResolvedBorder {
        self.border(default).resolve(theme)
    }

    /// Prepare resolved effects and diagnostics at the existing geometry boundary.
    pub fn prepare_box(
        &self,
        ctx: &crate::GeometryCtx<'_>,
        bounds: Rect,
        insets: BoxInsets,
        default_shadow: impl Into<ShadowStyle>,
    ) {
        self.state.prepare_box(
            ctx,
            bounds,
            insets,
            self.style.resolve_shadow(default_shadow, ctx.app_theme),
        );
    }
    /// Check a committed allocation; repeated warnings are suppressed by shared state.
    pub fn check_allocation(
        &self,
        id: WidgetId,
        name: &str,
        allocated: Size,
        insets: BoxInsets,
    ) -> bool {
        self.state.check_allocation(id, name, allocated, insets)
    }
    /// Paint a resolved shadow and retain its previous footprint for clearing.
    pub fn paint_shadow(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        radius: f32,
        default: impl Into<ShadowStyle>,
    ) {
        let shadow = self.style.resolve_shadow(default, ctx.app_theme());
        self.state.paint_shadow(ctx, bounds, radius, shadow);
    }
    /// Paint the border inside the outer silhouette using its requested pattern.
    pub fn paint_border(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        radius: f32,
        border: ResolvedBorder,
    ) {
        self.state.paint_border(ctx, bounds, radius, border);
    }
    /// Union the declared live, prepared and last-painted shadow footprints.
    /// Theme-free (a damage read), so the live one is the conservative
    /// declared reach, read with a non-subscribing `peek`.
    pub fn shadow_reach(&self, default: impl Into<ShadowStyle>) -> Insets {
        let declared = self
            .style
            .shadow
            .as_ref()
            .map_or_else(|| default.into(), |s| s.peek());
        self.state.shadow_reach(&declared)
    }
    /// Paint an outline ring around `target` and retain its reach (see
    /// [`SurfacePaintState::paint_outline`]); [`Self::overflow`] includes it.
    pub fn paint_outline(
        &self,
        ctx: &mut PaintCtx<'_>,
        target: Rect,
        corner_radius: f32,
        outline: ResolvedOutline,
        armed: Insets,
    ) {
        self.state
            .paint_outline(ctx, target, corner_radius, outline, armed);
    }
    /// Union current and previous effect reach (shadow and outline ring),
    /// including a conservative AA margin — the damage CONTRIBUTION
    /// (`Widget::paint_overflow`).
    pub fn overflow(&self, default_shadow: impl Into<ShadowStyle>) -> Insets {
        union_overflow(
            union_overflow(
                self.shadow_reach(default_shadow),
                self.state.outline_reach(),
            ),
            Insets::uniform(2.0),
        )
    }
    /// The ink outside the bounds right now — the painted shadow and ring plus
    /// the same AA margin (`Widget::ink_overflow`; `⊆` [`Self::overflow`]).
    pub fn ink_overflow(&self) -> Insets {
        union_overflow(self.state.ink_reach(), Insets::uniform(2.0))
    }
}

/// Rounded inner border edge used to clip a uniform box's content overflow.
/// Padding remains inside this clip; the border and shadow are painted outside
/// its scope. The supplied radius describes the outer box.
fn inner_border_geometry<S>(
    bounds: openapp_geo::space::Rect<S>,
    radius: f32,
    border: &Border,
) -> (openapp_geo::space::Rect<S>, f32) {
    let insets = BoxInsets::new(border.insets(), Insets::ZERO);
    (
        insets.padding_rect(bounds),
        (bounds.normalized_corner_radius(radius) - border.insets().left).max(0.0),
    )
}

/// Rounded committed inner-border clip; padding remains inside, while border
/// and shadow remain outside. `radius` describes the outer box.
pub fn inner_border_clip(bounds: Rect, radius: f32, border: &Border) -> crate::ChildClip {
    let (band, radius) = inner_border_geometry(bounds, radius, border);
    crate::ChildClip::rounded(band, radius)
}

/// Conservative Gaussian footprint, including spread, offset and antialiasing.
pub fn shadow_overflow(shadow: Shadow) -> Insets {
    if shadow.color.a() == 0 {
        return Insets::ZERO;
    }
    shadow_halo(shadow.offset, shadow.blur, shadow.spread)
}

/// The reach of a shadow DECLARATION, answered without a theme: exact for a
/// literal colour (a transparent literal reaches nothing), and for a colour
/// that names a role — whose alpha belongs to a theme
/// this caller has not got — the halo ASSUMING it inks. Over-reporting only
/// widens damage; under-reporting would leave a shadow's edge unerased.
pub fn declared_shadow_overflow(shadow: &ShadowStyle) -> Insets {
    if shadow.color.is_provably_transparent() {
        return Insets::ZERO;
    }
    shadow_halo(shadow.offset, shadow.blur, shadow.spread)
}

/// The colour-free half of a shadow's reach: its blur/spread halo, shifted by
/// its offset, plus one pixel of antialiasing. Hostile values are finitized.
fn shadow_halo(offset: openapp_geo::Point, blur: f32, spread: f32) -> Insets {
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    let halo = (3.0 * finite(blur).max(0.0) + finite(spread).max(0.0)).ceil() + 1.0;
    let x = finite(offset.x);
    let y = finite(offset.y);
    Insets {
        top: (halo - y).max(0.0),
        right: (halo + x).max(0.0),
        bottom: (halo + y).max(0.0),
        left: (halo - x).max(0.0),
    }
}

/// **THE outline painter** — stroke `outline` as a ring around `target`
/// whose own corner radius is `corner_radius`, at the geometry
/// [`ResolvedOutline::ring_rect`] defines (concentric, `offset` outside the box, pill
/// stays pill). The stroke centre line snaps to the device grid for the ring's
/// width. An invisible outline (no width, transparent) paints nothing. Every
/// focus ring and every `Style.outline` in the framework is drawn here.
pub fn paint_outline_ring(
    ctx: &mut PaintCtx<'_>,
    target: Rect,
    corner_radius: f32,
    outline: ResolvedOutline,
) {
    if !outline.is_visible() {
        return;
    }
    let width = outline.stroke_width();
    let (ring, radius) = outline.ring_rect(target, corner_radius);
    let mut snapped = openapp_paint::snap_stroke_rect(ring, ctx.scale_factor, width);
    if ctx.direction.is_rtl() && ctx.scale_factor.is_finite() && ctx.scale_factor > 0.0 {
        // Resolve grid ties toward logical trailing in either direction. An
        // LTR half-pixel rounded upward reflects to an RTL tie rounded down;
        // rounding both upward grows one reflected ring by a whole pixel.
        let scale = ctx.scale_factor;
        let odd = ((width * scale).round().max(1.0) as i64) % 2 == 1;
        let snap_x = |x: f32| {
            if !x.is_finite() {
                return x;
            }
            if odd {
                ((x * scale).ceil() - 0.5) / scale
            } else {
                (x * scale - 0.5).ceil() / scale
            }
        };
        snapped.origin.x = snap_x(ring.origin.x);
        snapped.size.width = snap_x(ring.origin.x + ring.size.width) - snapped.origin.x;
    }
    let ring = snapped;
    ctx.painter.stroke_rrect(
        ring,
        radius,
        &Paint::Solid(outline.color),
        &openapp_paint::Stroke::default().with_width(width),
    );
}

/// Per-edge union of two outward paint reaches.
pub fn union_overflow(a: Insets, b: Insets) -> Insets {
    Insets {
        top: a.top.max(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
        left: a.left.max(b.left),
    }
}

/// Clip content only when the requested border and padding cannot fit.
/// The bounded empty content box prevents a child with its own explicit size
/// from painting into the reserved border. Ordinary content overflow is unchanged.
pub fn box_overflow_clip(bounds: Rect, insets: BoxInsets) -> Option<crate::ChildClip> {
    (insets.shortfall(bounds.size) != Size::default())
        .then(|| crate::ChildClip::square(insets.content_rect(bounds)))
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn allocation_warning_deduplicates_and_recovers_without_compressing_padding() {
        let chrome = SurfaceChrome::default();
        struct Probe;
        impl crate::Renderable for Probe {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl crate::Widget for Probe {
            fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
                Some(crate::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&crate::StyleProps> {
                None
            }
        }
        let mut arena = crate::WidgetArena::new();
        let (id, _) = arena.insert(Box::new(Probe));
        let insets = BoxInsets::new(Insets::uniform(2.0), Insets::uniform(10.0));
        let tight = Size {
            width: 18.0,
            height: 40.0,
        };
        assert!(chrome.check_allocation(id, "Probe", tight, insets));
        assert!(!chrome.check_allocation(id, "Probe", tight, insets));
        assert!(chrome.check_allocation(
            id,
            "Probe",
            Size {
                width: 17.0,
                ..tight
            },
            insets
        ));
        assert!(!chrome.check_allocation(
            id,
            "Probe",
            Size {
                width: 100.0,
                height: 100.0
            },
            insets
        ));
        assert!(chrome.check_allocation(id, "Probe", tight, insets));
        assert!(!chrome.check_allocation(id, "Probe", Size::default(), insets));
        assert_eq!(insets.padding().edges(), Insets::uniform(10.0));
    }
}

#[cfg(all(test, debug_assertions))]
mod diagnostic_cost_tests {
    use super::*;
    use crate::{GeometryCtx, Renderable, Widget, WidgetArena, WidgetBounds};
    struct Leaf;
    impl Renderable for Leaf {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Leaf {
        fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
            Some(crate::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    #[test]
    fn preparation_records_shortfalls_without_evaluating_visibility() {
        let mut arena = WidgetArena::new();
        arena.set_owning_window_raw(72);
        let mut bounds = WidgetBounds::new();
        let rect = Rect::new(0.0, 0.0, 18.0, 18.0);
        let mut parent = None;
        for _ in 0..32 {
            let (id, _) = arena.insert(Box::new(Leaf));
            if let Some(parent) = parent {
                arena.record_parent_link(id, parent);
            }
            bounds.insert(id, rect);
            parent = Some(id);
        }
        let mut leaves = Vec::new();
        for _ in 0..64 {
            let (id, _) = arena.insert(Box::new(Leaf));
            arena.record_parent_link(id, parent.unwrap());
            bounds.insert(id, rect);
            leaves.push(id);
        }
        let theme = openapp_style::ComputedStyle::root_default();
        let app_theme = openapp_style::Theme::light();
        let state = SurfacePaintState::default();
        arena.mappings.publish(&arena, &bounds);
        let visits = || arena.mappings.evaluations.get();
        for id in &leaves {
            let ctx = GeometryCtx {
                detached_allocation: None,
                inherited_frame: None,
                committed_bounds: Some(
                    crate::Frame::for_geometry(&arena, &bounds, *id)
                        .expect("mounted diagnostic fixture"),
                ),
                viewport: openapp_geo::Rect::new(0.0, 0.0, 18.0, 18.0),
                theme: &theme,
                app_theme: &app_theme,
                arena: &arena,
                widget_id: *id,
                scale_factor: 1.0,
                direction: openapp_geo::LayoutDirection::Ltr,
            };
            state.prepare_box(&ctx, rect, BoxInsets::default(), Shadow::NONE);
        }
        assert_eq!(
            visits(),
            0,
            "ordinary allocations must not pay for a visibility walk"
        );
        for id in &leaves {
            let ctx = GeometryCtx {
                detached_allocation: None,
                inherited_frame: None,
                committed_bounds: Some(
                    crate::Frame::for_geometry(&arena, &bounds, *id)
                        .expect("mounted diagnostic fixture"),
                ),
                viewport: openapp_geo::Rect::new(0.0, 0.0, 18.0, 18.0),
                theme: &theme,
                app_theme: &app_theme,
                arena: &arena,
                widget_id: *id,
                scale_factor: 1.0,
                direction: openapp_geo::LayoutDirection::Ltr,
            };
            state.prepare_box(
                &ctx,
                rect,
                BoxInsets::new(Insets::uniform(10.0), Insets::ZERO),
                Shadow::NONE,
            );
        }
        assert_eq!(
            visits(),
            0,
            "visibility is decided only after mapping publication"
        );
    }
}

#[cfg(debug_assertions)]
#[derive(Clone)]
pub(crate) struct AllocationDiagnostic {
    pub state: std::rc::Weak<Cell<Option<(Size, BoxInsets)>>>,
    pub bounds: Rect,
    pub insets: BoxInsets,
}
#[cfg(debug_assertions)]
fn check_allocation_state(
    state: &Cell<Option<(Size, BoxInsets)>>,
    widget_id: WidgetId,
    widget_type: &str,
    allocated: Size,
    insets: BoxInsets,
) -> bool {
    let shortfall = insets.shortfall(allocated);
    if !allocated.width.is_finite()
        || !allocated.height.is_finite()
        || allocated.width <= 0.0
        || allocated.height <= 0.0
        || (shortfall.width == 0.0 && shortfall.height == 0.0)
    {
        state.set(None);
        return false;
    }
    let required = insets.expand(Size::default());
    let key = (allocated, insets);
    if state.replace(Some(key)) == Some(key) {
        return false;
    }
    let border = insets.border().edges();
    let padding = insets.padding().edges();
    openapp_trace::event!("layout::insufficient_box_space",
                "level" => "warn", "widget_id" => widget_id.raw().get(),
                "widget_type" => widget_type,
                "allocated" => &allocated as &dyn std::fmt::Debug,
                "border" => &border as &dyn std::fmt::Debug,
                "padding" => &padding as &dyn std::fmt::Debug,
                "required" => &required as &dyn std::fmt::Debug,
                "shortfall" => &shortfall as &dyn std::fmt::Debug);
    true
}

#[cfg(debug_assertions)]
pub(crate) fn publish_allocation_diagnostics(
    arena: &crate::WidgetArena,
    bounds: &crate::hit_test::WidgetBounds,
) {
    for (id, check) in arena.capabilities.allocation_diagnostics() {
        let Some(state) = check.state.upgrade() else {
            continue;
        };
        if !allocation_visible(arena, bounds, id, check.bounds) {
            state.set(None);
            continue;
        }
        if let Some(widget) = arena.get(id) {
            check_allocation_state(
                &state,
                id,
                widget.type_name(),
                check.bounds.size,
                check.insets,
            );
        }
    }
}

/// Diagnostic-only visibility from the existing mapping publication. No source
/// evaluation, observer, layout, or preparation is performed here.
#[cfg(debug_assertions)]
fn allocation_visible(
    arena: &crate::WidgetArena,
    bounds: &crate::hit_test::WidgetBounds,
    id: WidgetId,
    rect: Rect,
) -> bool {
    use crate::hit_test::{child_clip_contains, recipient_mapping_from_published};
    let Some(map) = recipient_mapping_from_published(arena, bounds, id) else {
        return false;
    };
    let mut visible_rect = map.map_rect_to_window(rect);
    if visible_rect.size.width <= 0.0 || visible_rect.size.height <= 0.0 {
        return false;
    }
    let mut current = Some(id);
    while let Some(node) = current {
        let Some(node_rect) = bounds.get(node) else {
            return false;
        };
        if arena.in_dropping_subtree(node)
            || node_rect.size.width <= 0.0
            || node_rect.size.height <= 0.0
        {
            return false;
        }
        let Some(mapping) = arena.mappings.published(node) else {
            return false;
        };
        if !mapping.visible {
            return false;
        }
        if node != id {
            // Rotation/shear visibility needs polygon coverage. Keep diagnostics
            // conservative instead of claiming visibility from overlapping AABBs.
            let [_, b, c, _, _, _] = mapping.transform.as_array();
            if b != 0.0 || c != 0.0 {
                return false;
            }
            if let Some(clip) = mapping.clip {
                let Some(ancestor_map) = recipient_mapping_from_published(arena, bounds, node)
                else {
                    return false;
                };
                let Some(intersection) =
                    visible_rect.intersection(ancestor_map.map_rect_to_window(clip.band))
                else {
                    return false;
                };
                let a = ancestor_map.map_position(intersection.origin);
                let b = ancestor_map.map_position(openapp_geo::Point::new(
                    intersection.origin.x + intersection.size.width,
                    intersection.origin.y + intersection.size.height,
                ));
                // A rounded rectangle is monotone from its center on each axis:
                // the closest point in the overlap proves a nonempty intersection.
                let point = openapp_geo::space::Point::<Committed>::new(
                    (clip.band.origin.x + clip.band.size.width * 0.5)
                        .clamp(a.x.min(b.x), a.x.max(b.x)),
                    (clip.band.origin.y + clip.band.size.height * 0.5)
                        .clamp(a.y.min(b.y), a.y.max(b.y)),
                );
                if !child_clip_contains(clip, point) {
                    return false;
                }
                visible_rect = intersection;
            }
        }
        if matches!(arena.state(node), crate::NodeState::Overlay { .. }) {
            break;
        }
        current = arena.parent_of(node);
    }
    true
}

/// The theme-free shadow damage answer, pinned both ways: exact for every
/// LITERAL — a transparent literal reports zero extra damage — and conservative
/// only for a ROLE, which reports its halo because its alpha belongs to a
/// theme a damage read has not got. A blanket "assume it inks" would have
/// added a pixel of damage to every unshadowed widget; a blanket "exact"
/// cannot be computed without a theme.
#[cfg(test)]
mod declared_shadow_damage_tests {
    use super::*;
    use openapp_geo::Point;
    use openapp_paint::Color;
    use openapp_style::{ColorRole, Theme, ThemeColor};

    const GEOMETRY: (Point, f32, f32) = (Point::new(1.0, 3.0), 6.0, 2.0);

    fn with_colour(color: ThemeColor) -> ShadowStyle {
        let (offset, blur, spread) = GEOMETRY;
        ShadowStyle::new(offset, blur, spread, color)
    }

    #[test]
    fn a_literal_transparent_shadow_reports_zero_extra_damage() {
        assert_eq!(declared_shadow_overflow(&ShadowStyle::NONE), Insets::ZERO);
        let clear = with_colour(ThemeColor::Literal(Color::from_rgba_u32(0)));
        assert_eq!(declared_shadow_overflow(&clear), Insets::ZERO);
        // Through the consumer every widget's `paint_overflow` reads.
        assert_eq!(
            SurfacePaintState::default().shadow_reach(&clear),
            Insets::ZERO
        );
        assert_eq!(
            SurfacePaintState::default().shadow_reach(&ShadowStyle::NONE),
            Insets::ZERO
        );
        // A role washed to nothing is transparent under every theme too.
        let washed_out = with_colour(ThemeColor::RoleAlpha(ColorRole::OnBackground, 0));
        assert_eq!(declared_shadow_overflow(&washed_out), Insets::ZERO);
    }

    #[test]
    fn a_literal_visible_shadow_is_exact() {
        let ink = with_colour(ThemeColor::Literal(Color::rgba(0, 0, 0, 0x40)));
        for theme in [Theme::light(), Theme::dark()] {
            assert_eq!(
                declared_shadow_overflow(&ink),
                shadow_overflow(ink.resolve(&theme)),
                "a literal needs no theme to be answered exactly"
            );
        }
    }

    #[test]
    fn a_role_valued_shadow_reports_its_halo() {
        let role = with_colour(ThemeColor::Role(ColorRole::OnBackground));
        let halo = declared_shadow_overflow(&role);
        assert_ne!(halo, Insets::ZERO, "a role may ink: its halo is damage");
        assert_eq!(
            halo,
            shadow_overflow(role.resolve(&Theme::light())),
            "and it is the SAME halo the resolved shadow reaches — conservative \
             about whether it inks, never about where"
        );
        assert_eq!(SurfacePaintState::default().shadow_reach(&role), halo);
    }
}
