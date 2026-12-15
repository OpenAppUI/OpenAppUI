//! The per-widget STYLE-PART surface: the PARTS axis.
//!
//! This is the third axis of the three-axis style model (PROPERTIES / STATES /
//! PARTS). PROPERTIES ([`Styled`](crate::Styled) + [`StyleProps`](crate::StyleProps))
//! styles a widget *as a whole*, one reactive value per
//! [`Style`](openapp_style::Style) field. STATES
//! ([`Styleable`](openapp_style::Styleable) / [`StyleSlots`](openapp_style::StyleSlots))
//! overlays a whole [`Style`](openapp_style::Style) *per pseudo-state*. Neither
//! can say WHICH sub-region of a compound widget it means — a slider's track vs
//! its thumb, a menu's panel vs its rows. That is the PARTS axis: builders
//! named by PART, on the widget, each TYPED BY KIND.
//!
//! # The kinds (not one struct per part per widget)
//!
//! A part is one of a small set of narrow kind structs — never a fresh
//! per-widget bag. They come in four families:
//!
//! * **Boxes** — [`SurfaceStyle`] (`backdrop_material` / `background` /
//!   `border` / `corner_radius` / `shadow` / `padding`: a popup panel, a scrollbar or progress track),
//!   [`FillStyle`] (a surface with no `padding`: a slider track, a chip's
//!   dismiss disc, a banner's panel) and [`DiscStyle`] (a fill with no
//!   `corner_radius`: a slider thumb).
//! * **Ink** — [`InkSurfaceStyle`] (a surface that also carries text `color` +
//!   `font_size`: a menu row, a dropdown trigger), [`InkFillStyle`] (an ink
//!   surface with no `padding`: a banner's action pill), [`LabelStyle`] (a
//!   text run with no box of its own: a dialog title, a match counter) and
//!   [`InkStateStyle`] (a box and ink with NO type size: the state of an
//!   already-sized part, such as a highlighted menu row).
//! * **Editor inks** — [`EditorInkStyle`] (`caret` / `selection` /
//!   `find_highlight`: the inks a text editor paints over its own text) and
//!   [`GutterStyle`] (`background` / `color`: a code editor's line-number
//!   band).
//! * **Rules** — [`HairlineStyle`] (`color` / `thickness` / `inset`: a menu
//!   separator or any divider-like part; it owns the ONE rule geometry,
//!   [`HairlineStyle::rule_rect`]) and [`RingStyle`] (a closed rule with no
//!   `inset`: a progress spinner's arc and track).
//!
//! **Narrow kinds are the type-safety.** A part that has no text takes a box
//! kind, which has NO `font_size` field: handing a thumb a font size is a
//! *compile error*, never a silent no-op. The kind is the contract. The ink
//! kinds carry EXACTLY the two ink properties their parts paint (`color` +
//! `font_size`); every other typography property comes from the inherited
//! cascade.
//!
//! # Reactive PER FIELD
//!
//! Every field is `Option<`[`MaybeSignal<T>`](crate::MaybeSignal)`>`, exactly
//! like [`StyleProps`](crate::StyleProps) — NOT a
//! `MaybeSignal<`whole-struct`>`. Per-field is what lets one bound `Signal`
//! (say a reactive `corner_radius`) repaint precisely the part that reads it
//! while a sibling static `background` costs nothing, and it lets a static
//! value and a reactive value coexist in one part. A whole-struct signal would
//! force a struct clone-compare on every field read and couldn't mix the two.
//! Each field resolves as `part override > token default`: a declared value
//! read through `MaybeSignal::get` (subscribing), else the default.
//!
//! # Resolution — token default → part override (base only)
//!
//! A widget computes each part's TOKEN-DRIVEN default (a plain
//! [`Style`](openapp_style::Style)-vocabulary value from the resolved theme /
//! cascade) and resolves each field as `part override > token default`
//! through the kind's `resolve_*` helpers. An unset field (`None`) yields the
//! token default byte-for-byte — a widget with no part override paints
//! exactly as its theme says.
//!
//! Part overrides are BASE-only: there is no `thumb_style().hover(..)`. STATES
//! (whole-widget) and PARTS (base) compose; a widget that styles a part's state
//! offers a separate builder for it (an [`InkStateStyle`] for a highlighted
//! row).

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{finite_or, finitize_length, Insets, Orientation, Size};
type Rect = SpaceRect<Committed>;
use openapp_paint::{Color, Paint, Shadow};
use openapp_style::{
    Background, Border, IntoBackground, IntoShadowStyle, IntoThemeColor, ResolvedBorder,
    ShadowStyle, Theme, ThemeColor,
};

use crate::MaybeSignal;

/// **KIND 1 — SURFACE: a filled box.** `background` / `border` /
/// `corner_radius` / `shadow` / `padding`, each an
/// `Option<`[`MaybeSignal<T>`](crate::MaybeSignal)`>` (reactive per field, the
/// [`StyleProps`](crate::StyleProps) shape). This is the kind for every
/// part that is a rectangle of fill with no text of its own: a slider track /
/// track-fill / thumb, a popup panel, a scrollbar or progress track / fill.
///
/// A part builder takes this by value; the app builds it with the field
/// setters ([`Self::background`] …), each accepting `impl Into<MaybeSignal<T>>`
/// so a plain value, a [`Signal`](openapp_signals::Signal) or a
/// [`MaybeSignal::computed`] closure all coerce in. Every field defaults to
/// `None` — an all-`None` `SurfaceStyle` resolves to the widget's token default
/// for every field (the identity override).
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct SurfaceStyle {
    /// Backdrop material, sampled before this part's foreground fill and border.
    pub backdrop_material: Option<MaybeSignal<openapp_paint::BackdropMaterial>>,
    /// Box fill — a [`Paint`] or a colour that may name a theme ROLE.
    /// Resolve with [`Self::resolve_background`].
    pub background: Option<MaybeSignal<Background>>,
    /// Border stroke. Resolve with [`Self::resolve_border`].
    pub border: Option<MaybeSignal<Border>>,
    /// Uniform corner radius: logical px, or a step of the theme's radius
    /// ramp. Resolve with [`Self::resolve_corner_radius`].
    pub corner_radius: Option<MaybeSignal<openapp_style::Radius>>,
    /// Drop shadow — its colour may name a theme ROLE. Resolve with
    /// [`Self::resolve_shadow`].
    pub shadow: Option<MaybeSignal<ShadowStyle>>,
    /// Inner padding insets. Resolve with [`Self::resolve_padding`].
    pub padding: Option<MaybeSignal<openapp_style::SpacingInsets>>,
}

impl SurfaceStyle {
    /// Set the backdrop material, with an opaque software/accessibility fallback.
    pub fn backdrop_material(
        mut self,
        value: impl Into<MaybeSignal<openapp_paint::BackdropMaterial>>,
    ) -> Self {
        self.backdrop_material = Some(value.into());
        self
    }

    /// A fresh, all-unset SURFACE part override (the identity — resolves to the
    /// widget's token default for every field).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the box fill — anything [`IntoBackground`] accepts, including a
    /// [`ColorRole`](openapp_style::ColorRole).
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.background = Some(value.into_background());
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.border = Some(value.into());
        self
    }
    /// Set the uniform corner radius — anything
    /// [`IntoRadius`](openapp_style::IntoRadius) accepts: logical px, or a
    /// [`RadiusStep`](openapp_style::RadiusStep) that follows the theme's
    /// radius ramp (and a `with_theme` scope's), literal or reactive.
    pub fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self {
        self.corner_radius = Some(value.into_radius());
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts: a literal
    /// [`Shadow`], or a [`ShadowStyle`] whose colour names a theme role.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.shadow = Some(value.into_shadow_style());
        self
    }
    /// Set the inner padding insets.
    pub fn padding(mut self, value: impl openapp_style::IntoSpacingInsets) -> Self {
        self.padding = Some(value.into_spacing_insets());
        self
    }

    /// Resolve `background` against `theme`: override (subscribing) else
    /// `default`. `default` is `impl Into<Background>`, so a caller's fallback
    /// may itself name a role.
    pub fn resolve_background(&self, default: impl Into<Background>, theme: &Theme) -> Paint {
        self.background
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
    /// Resolve `border`: override (subscribing) else `default`.
    pub fn resolve_border(&self, default: Border) -> Border {
        self.border.as_ref().map_or(default, MaybeSignal::get)
    }
    /// Resolve `corner_radius` against `ramp`, the covering cascade's radius
    /// ramp: override (subscribing) else `default`.
    pub fn resolve_corner_radius(&self, default: f32, ramp: &openapp_style::RadiusScale) -> f32 {
        self.corner_radius
            .as_ref()
            .map_or(default, |value| value.get().resolve(ramp))
    }
    /// Resolve `shadow` against `theme`: override (subscribing) else
    /// `default`. `default` is `impl Into<ShadowStyle>`, so a pack's
    /// declaration (or a literal [`Shadow`]) both fit.
    pub fn resolve_shadow(&self, default: impl Into<ShadowStyle>, theme: &Theme) -> Shadow {
        self.shadow
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
    /// Resolve `padding`: override (subscribing) else `default`.
    pub fn resolve_padding(
        &self,
        default: Insets,
        spacing: &openapp_style::SpacingScale,
    ) -> Insets {
        self.padding
            .as_ref()
            .map_or(default, |value| value.get().resolve(spacing))
    }
}

/// **Painting a SURFACE part** — the one resolution + paint sequence every
/// control's surface parts share (Slider, RangeSlider, Dial, ProgressBar): the
/// token default fill ([`Self::resolve_background`]), then the part's optional
/// shadow / border chrome around its box or disc. An all-unset part paints
/// exactly the token default: one fill op, no shadow op, no border op.
impl SurfaceStyle {
    /// The part's shadow, resolved against `theme`, if it draws anything
    /// (non-zero alpha, finite non-negative blur); `None` for an unset part,
    /// whose default is [`ShadowStyle::NONE`], so an unstyled part emits no
    /// shadow op.
    pub fn visible_shadow(&self, default: impl Into<ShadowStyle>, theme: &Theme) -> Option<Shadow> {
        let s = self.resolve_shadow(default, theme);
        (s.color.a() != 0 && s.blur.is_finite() && s.blur >= 0.0).then_some(s)
    }

    /// The part's border if it inks (positive width, non-zero alpha); `None`
    /// for an unset part ([`Border::NONE`]).
    ///
    /// Takes the theme because "does it ink?" is a question about a RESOLVED
    /// colour: a declared border may name a role whose alpha belongs to a
    /// theme it has not met yet.
    pub fn visible_border(&self, default: Border, theme: &Theme) -> Option<ResolvedBorder> {
        let b = self.resolve_border(default).resolve(theme);
        b.is_visible().then_some(b)
    }

    /// Paint this part as a rounded box over `rect`: its shadow cast from its
    /// own rounded silhouette, then `fill` (normally
    /// [`Self::resolve_background`]), then its border. The part's
    /// `corner_radius` overrides `default_radius`. No stock border — see
    /// [`Self::paint_box_with_border`].
    pub fn paint_box(
        &self,
        ctx: &mut crate::PaintCtx<'_>,
        rect: Rect,
        fill: &Paint,
        default_radius: f32,
    ) {
        self.paint_box_with_border(ctx, rect, fill, default_radius, Border::NONE);
    }

    /// [`Self::paint_box`] for a part whose STOCK look carries a border
    /// (`default_border`, e.g. a severity pill's `defaults::border`): the
    /// part's `border` overrides it field by field, like every part field.
    pub fn paint_box_with_border(
        &self,
        ctx: &mut crate::PaintCtx<'_>,
        rect: Rect,
        fill: &Paint,
        default_radius: f32,
        default_border: Border,
    ) {
        paint_box_sequence(
            ctx,
            rect,
            self.resolve_corner_radius(default_radius, &ctx.theme.radius),
            fill,
            // A stateless part has no resolved pointer state of its own; its
            // washes are already folded into the fill it is handed.
            ResolvedSurface::NO_WASH,
            self.visible_shadow(ShadowStyle::NONE, ctx.app_theme()),
            self.visible_border(default_border, ctx.app_theme()),
        );
    }
}

/// **THE surface-box paint sequence** — shadow silhouette, rounded fill, the
/// STATE WASH over that fill, then the border inside the silhouette, in that
/// order.
///
/// Every surface painter goes through here, so a box is painted ONE way:
/// [`SurfaceStyle::paint_box_with_border`] (a stateless part),
/// `SurfaceChrome::paint` (a retained part, which additionally records the
/// painted shadow's reach) and [`paint_resolved_surface`] (a styled widget's
/// own box). `shadow` / `border` are `None` when they do not ink, and `wash`
/// is transparent when the surface is in no pointer state — none of the three
/// emits an op then.
///
/// The wash sits between the fill and the border on purpose: it is a layer on
/// the SURFACE, so a border must read at full strength over it.
pub(crate) fn paint_box_sequence(
    ctx: &mut crate::PaintCtx<'_>,
    rect: Rect,
    radius: f32,
    fill: &Paint,
    wash: Color,
    shadow: Option<Shadow>,
    border: Option<ResolvedBorder>,
) {
    if let Some(shadow) = shadow {
        let silhouette = openapp_paint::Path::rounded_rect(rect, radius);
        ctx.painter.draw_shadow(&silhouette, &shadow);
    }
    ctx.painter.fill_rrect(rect, radius, fill);
    if wash.a() != 0 {
        ctx.painter.fill_rrect(rect, radius, &Paint::Solid(wash));
    }
    if let Some(border) = border {
        openapp_paint::paint_box_border(
            ctx.painter,
            rect,
            radius,
            &Paint::Solid(border.color),
            &border.stroke(),
        );
    }
}

/// **THE resolved surface of a styled widget** — everything the ONE style
/// resolver produced for one painted box, in one value: its fill, the STATE
/// WASH that composes over that fill, its border band and its shadow.
///
/// It exists so a widget cannot paint half of its own resolved style: the
/// stock packs used to composite the live pointer wash into their `selected`
/// slot by hand, per paint, with maths a caller had no way to reproduce. With
/// the wash a resolved FIELD and this the only thing that
/// paints it, the composite happens once, for everyone.
///
/// The `outline` is deliberately NOT here. A widget's focus ring is painted
/// through its own retained painter ([`crate::SurfacePaintState::paint_outline`],
/// already the one ring painter) and its position relative to the border and
/// to the disabled dim layer differs per widget on purpose — folding it in
/// would change pixels, and this type exists to move none.
#[non_exhaustive]
pub struct ResolvedSurface {
    /// The box fill, ALREADY resolved against the painting node's theme
    /// (`ComputedStyle::fill`) — a role-valued background resolves at this one
    /// door, never at the painter.
    pub fill: Paint,
    /// The state layer composited OVER [`Self::fill`] on the same silhouette —
    /// the hover / press wash. Transparent (alpha 0) when the widget is in no
    /// pointer state, which emits no op at all.
    pub wash: Color,
    /// The border band, inside the silhouette, ALREADY resolved against the
    /// painting node's theme (`ComputedStyle::border`) — a role-valued border
    /// resolves at that one door, never at the painter, exactly like
    /// [`Self::fill`]. [`ResolvedBorder::NONE`] paints nothing.
    pub border: ResolvedBorder,
    /// The drop shadow, cast from the silhouette. [`Shadow::NONE`] paints
    /// nothing.
    pub shadow: Shadow,
}

impl ResolvedSurface {
    /// The four resolved surface fields.
    pub fn new(fill: Paint, wash: Color, border: ResolvedBorder, shadow: Shadow) -> Self {
        Self {
            fill,
            wash,
            border,
            shadow,
        }
    }

    /// A fully transparent state layer — the value [`Self::of`] reports for a
    /// surface in no pointer state.
    pub const NO_WASH: Color = Color::from_rgba_u32(0x0000_0000);

    /// Every surface field of a resolved style, in one value.
    ///
    /// A caller that paints a SUB-surface of its widget (a radio option's cell,
    /// a segmented control's band) builds the value directly instead: those
    /// pixels are not the whole widget's box.
    pub fn of(style: &openapp_style::ComputedStyle, theme: &openapp_style::Theme) -> Self {
        Self {
            fill: style.fill(theme),
            // The resolved state layer, through the same theme door as the
            // fill. Transparent whenever the surface is in no pointer state,
            // and then the sequence emits no op at all.
            wash: style.wash_ink(theme),
            border: style.border(theme),
            shadow: style.shadow(theme),
        }
    }

    /// The same surface with no border band — for a sub-surface whose
    /// `ComputedStyle` carries a border that belongs to different pixels (a
    /// radio group's ring is its DOT's, not its option cell's).
    pub fn without_border(mut self) -> Self {
        self.border = ResolvedBorder::NONE;
        self
    }

    /// The same surface casting no shadow — for a sub-surface whose
    /// `ComputedStyle` carries its host's elevation (a menu's highlighted row
    /// resolves its `selected` slot over the PANEL's base, shadow included;
    /// the row's band casts none).
    pub fn without_shadow(mut self) -> Self {
        self.shadow = Shadow::NONE;
        self
    }
}

/// **Paint a resolved surface** — the ONE sequence: shadow silhouette, fill,
/// the state wash over it, then the border inside the silhouette.
///
/// `radius` is passed rather than read from the style because a widget may
/// paint the same resolved style onto silhouettes of different shape (a chip's
/// pill radius comes from its own geometry, a segmented control's pill from a
/// different slot than its track).
pub fn paint_resolved_surface(
    ctx: &mut crate::PaintCtx<'_>,
    rect: Rect,
    radius: f32,
    surface: &ResolvedSurface,
) {
    paint_box_sequence(
        ctx,
        rect,
        radius,
        &surface.fill,
        surface.wash,
        (surface.shadow.color.a() != 0).then_some(surface.shadow),
        surface.border.is_visible().then(|| surface.border.clone()),
    );
}

/// **KIND 2 — INK SURFACE: a filled box that carries text.** Every
/// [`SurfaceStyle`] field PLUS the two ink properties its consumers paint —
/// `color` and `font_size`. This is the kind for a part that is a fill AND a
/// text run: a menu row, a list row, a sheet cell, a dropdown trigger.
///
/// Its two siblings carry what THEIR parts paint: a
/// [`LabelStyle`] is a text run with no box of its own (a title, a shortcut,
/// a counter); an [`InkStateStyle`] is a box and ink with NO type size — the
/// STATE of an already-sized part (a highlighted row cannot change height on
/// highlight). Each field of each kind is read by measure and paint alike.
///
/// It is a strict superset of [`SurfaceStyle`], so the box fields resolve the
/// same way; the two ink fields resolve against the same token/cascade the
/// PROPERTIES axis inherits. The distinction from [`SurfaceStyle`] is the whole
/// point: only an ink part can be handed a `font_size`.
///
/// **The ink vocabulary is EXACTLY what the part overrides.** The
/// menu row and the dropdown trigger shape their labels through the widgets'
/// shared typography path, which takes every OTHER typography property from
/// the inherited cascade (family, weight, spacing, `text_transform`,
/// `text_decoration`, …) — a parent's `Styled` properties reach them there.
/// What a PART can override per instance is only its `color` + `font_size`; a
/// part-level `font_weight` / `line_height` / `text_align` / … would be a
/// silent no-op, and the KIND makes it a *compile error* instead. If a
/// consumer ever
/// grows a real per-part typography read, WIRE the resolver into that paint
/// and add the field back — never a setter with no reader.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct InkSurfaceStyle {
    /// The box's fill, border, corner radius, shadow and inner padding.
    /// Each field retains the per-field reactive override in [`SurfaceStyle`].
    pub surface: SurfaceStyle,
    // ---- ink fields ----
    /// Text / foreground colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
    /// Font size: logical pixels, or a [`TypeStep`](openapp_style::TypeStep)
    /// of the CONSUMING node's type ramp (so a scoped theme re-sizes it).
    pub font_size: Option<MaybeSignal<openapp_style::FontSize>>,
}

impl InkSurfaceStyle {
    /// Set the whole box part at once (fill, border, corner radius, shadow
    /// and inner padding).
    pub fn surface(mut self, surface: SurfaceStyle) -> Self {
        self.surface = surface;
        self
    }

    /// A fresh, all-unset INK-SURFACE part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }

    // ---- box setters ----
    /// Set the box fill — anything [`IntoBackground`] accepts, including a
    /// [`ColorRole`](openapp_style::ColorRole).
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.surface = self.surface.background(value);
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.surface = self.surface.border(value);
        self
    }
    /// Set the uniform corner radius: logical px, or a
    /// [`RadiusStep`](openapp_style::RadiusStep) that follows the theme's
    /// radius ramp.
    pub fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self {
        self.surface = self.surface.corner_radius(value);
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts: a literal
    /// [`Shadow`], or a [`ShadowStyle`] whose colour names a theme role.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.surface = self.surface.shadow(value);
        self
    }
    /// Set the inner padding insets.
    pub fn padding(mut self, value: impl openapp_style::IntoSpacingInsets) -> Self {
        self.surface = self.surface.padding(value);
        self
    }
    // ---- ink setters ----
    /// Set the text / foreground color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Set the font size — logical pixels or a
    /// [`TypeStep`](openapp_style::TypeStep), literal or reactive.
    pub fn font_size(mut self, value: impl openapp_style::IntoFontSize) -> Self {
        self.font_size = Some(value.into_font_size());
        self
    }

    // ---- box resolvers (delegate to the contained SurfaceStyle) ----
    /// Resolve `background` against `theme`: override (subscribing) else
    /// `default`. `default` is `impl Into<Background>`, so a caller's fallback
    /// may itself name a role.
    pub fn resolve_background(&self, default: impl Into<Background>, theme: &Theme) -> Paint {
        self.surface.resolve_background(default, theme)
    }
    /// Resolve `border`: override (subscribing) else `default`.
    pub fn resolve_border(&self, default: Border) -> Border {
        self.surface.resolve_border(default)
    }
    /// Resolve `corner_radius` against `ramp`, the covering cascade's radius
    /// ramp: override (subscribing) else `default`.
    pub fn resolve_corner_radius(&self, default: f32, ramp: &openapp_style::RadiusScale) -> f32 {
        self.surface.resolve_corner_radius(default, ramp)
    }
    /// Resolve `shadow` against `theme`: override (subscribing) else
    /// `default`. `default` is `impl Into<ShadowStyle>`, so a pack's
    /// declaration (or a literal [`Shadow`]) both fit.
    pub fn resolve_shadow(&self, default: impl Into<ShadowStyle>, theme: &Theme) -> Shadow {
        self.surface.resolve_shadow(default, theme)
    }
    /// Resolve `padding`: override (subscribing) else `default`.
    pub fn resolve_padding(
        &self,
        default: Insets,
        spacing: &openapp_style::SpacingScale,
    ) -> Insets {
        self.surface.resolve_padding(default, spacing)
    }
    // ---- ink resolvers ----
    /// Resolve `color` against `theme`: override (subscribing) else `default`.
    /// `default` is `impl Into<ThemeColor>`, so a caller's fallback may itself
    /// name a role.
    pub fn resolve_color(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        self.color
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
    /// Resolve `font_size` against the consuming node's `ramp`: the override
    /// (subscribing) when it declares a size, else `default`.
    pub fn resolve_font_size(&self, default: f32, ramp: &openapp_style::TypeScale) -> f32 {
        resolve_part_font_size(self.font_size.as_ref(), default, ramp)
    }
}

/// The one reading of a part's declared type size: resolved
/// against the consuming node's ramp; an unset or invalid declaration answers
/// `default`.
fn resolve_part_font_size(
    declared: Option<&MaybeSignal<openapp_style::FontSize>>,
    default: f32,
    ramp: &openapp_style::TypeScale,
) -> f32 {
    declared
        .and_then(|value| value.get().resolve(ramp))
        .unwrap_or(default)
}

/// **KIND 2a — LABEL: a text run with no box of its own** — a
/// dialog title, a shortcut, a match counter, a tab or header label. `color`
/// and `font_size`, each an `Option<`[`MaybeSignal<T>`](crate::MaybeSignal)`>`;
/// every OTHER typography property comes from the inherited cascade (the
/// [`InkSurfaceStyle`] doctrine). It is not an [`InkSurfaceStyle`]: a part that
/// paints no box would silently drop box fields, and the kind makes that a
/// compile error. Its size is read by the label's measure AND paint, so a
/// sized label takes the room it paints in.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct LabelStyle {
    /// Text colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
    /// Font size: logical pixels, or a [`TypeStep`](openapp_style::TypeStep)
    /// of the consuming node's type ramp.
    pub font_size: Option<MaybeSignal<openapp_style::FontSize>>,
}

impl LabelStyle {
    /// A fresh, all-unset LABEL part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the text color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Set the font size — logical pixels or a
    /// [`TypeStep`](openapp_style::TypeStep), literal or reactive.
    pub fn font_size(mut self, value: impl openapp_style::IntoFontSize) -> Self {
        self.font_size = Some(value.into_font_size());
        self
    }
    /// Resolve `color` against `theme`: override (subscribing) else `default`.
    pub fn resolve_color(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        self.color
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
    /// Resolve `font_size` against the consuming node's `ramp`: the override
    /// (subscribing) when it declares a size, else `default`.
    pub fn resolve_font_size(&self, default: f32, ramp: &openapp_style::TypeScale) -> f32 {
        resolve_part_font_size(self.font_size.as_ref(), default, ramp)
    }
}

/// **KIND 2b — INK STATE: a box and ink with NO type size** —
/// the STATE of an already-sized part, such as a highlighted menu row. A row
/// is laid out once, at its resting type, so a state cannot change its height:
/// the kind has no `font_size`, and handing one is a compile error.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct InkStateStyle {
    /// The box's fill, border, corner radius, shadow and inner padding.
    pub surface: SurfaceStyle,
    /// Text / foreground colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
}

impl InkStateStyle {
    /// A fresh, all-unset INK-STATE part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the box fill — anything [`IntoBackground`] accepts.
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.surface = self.surface.background(value);
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.surface = self.surface.border(value);
        self
    }
    /// Set the uniform corner radius: logical px, or a
    /// [`RadiusStep`](openapp_style::RadiusStep) that follows the theme's
    /// radius ramp.
    pub fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self {
        self.surface = self.surface.corner_radius(value);
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.surface = self.surface.shadow(value);
        self
    }
    /// Set the inner padding insets.
    pub fn padding(mut self, value: impl openapp_style::IntoSpacingInsets) -> Self {
        self.surface = self.surface.padding(value);
        self
    }
    /// Set the text / foreground color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Resolve `background` against `theme`: override (subscribing) else `default`.
    pub fn resolve_background(&self, default: impl Into<Background>, theme: &Theme) -> Paint {
        self.surface.resolve_background(default, theme)
    }
    /// Resolve `color` against `theme`: override (subscribing) else `default`.
    pub fn resolve_color(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        self.color
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
}

/// Preserve the reactive declaration when a typed state part enters the shared
/// selected slot. This is the one conversion; consumers forward the part intact.
impl From<InkStateStyle> for openapp_style::StyleProps {
    fn from(style: InkStateStyle) -> Self {
        let InkStateStyle { surface, color } = style;
        let SurfaceStyle {
            background,
            border,
            corner_radius,
            shadow,
            padding,
            backdrop_material,
        } = surface;
        let mut props = Self::default();
        props.background = background;
        props.border = border;
        props.corner_radius = corner_radius;
        props.shadow = shadow;
        props.padding = padding;
        props.backdrop_material = backdrop_material;
        props.color = color;
        props
    }
}

/// **KIND 3 — HAIRLINE: a thin rule.** `color` / `thickness` / `inset`, each an
/// `Option<`[`MaybeSignal<T>`](crate::MaybeSignal)`>`. This is the kind for a
/// divider-like part: a menu separator, a `Divider`, a `Splitter`
/// gutter, the edges of a `RichDocArea` block outline. It is deliberately NOT a
/// [`SurfaceStyle`] — a hairline has no fill/shadow/padding, only a colored
/// rule of a thickness, trimmed at its ends.
///
/// # The geometry is the kind's, not the consumer's
///
/// Every consumer paints its rule through [`Self::rule_rect`], so the three
/// fields mean the same thing on every widget:
///
/// * `thickness` — the rule's extent ACROSS its run (logical px).
/// * `inset` — how far the rule pulls in from BOTH ends ALONG its own run
///   (logical px), symmetric. It never touches the cross axis, and because it
///   is symmetric it needs no right-to-left mirroring. Space AROUND a rule is
///   layout (the box the widget is given), not a part of the rule: the rule is
///   centred on the cross axis of that box.
/// * `color` — the rule's ink.
///
/// Lengths are sanitized on resolution: [`Self::resolve_thickness`] and
/// [`Self::resolve_inset`] never return a non-finite or negative value, and
/// [`Self::rule_rect`] never returns a rect that is inverted, non-finite or
/// outside the box it was given.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct HairlineStyle {
    /// The rule's ink colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
    /// The rule's thickness ACROSS its run, in logical pixels.
    pub thickness: Option<MaybeSignal<f32>>,
    /// The symmetric trim from BOTH ends ALONG the rule's run, in logical
    /// pixels. Never the cross axis (see the type docs).
    pub inset: Option<MaybeSignal<f32>>,
}

impl HairlineStyle {
    /// A fresh, all-unset HAIRLINE part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the rule's ink color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Set the rule's thickness across its run (logical px).
    pub fn thickness(mut self, value: impl Into<MaybeSignal<f32>>) -> Self {
        self.thickness = Some(value.into());
        self
    }
    /// Set the symmetric trim from both ends along the rule's run (logical px).
    pub fn inset(mut self, value: impl Into<MaybeSignal<f32>>) -> Self {
        self.inset = Some(value.into());
        self
    }

    /// Resolve `color` against `theme`: override (subscribing) else `default`.
    /// `default` is `impl Into<ThemeColor>`, so a caller's fallback may itself
    /// name a role.
    pub fn resolve_color(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        self.color
            .as_ref()
            .map_or_else(|| default.into(), MaybeSignal::get)
            .resolve(theme)
    }
    /// Resolve `thickness`: override (subscribing) else `default`, sanitized —
    /// NaN / ±inf / negative become `0` (no rule), whichever side it came from.
    pub fn resolve_thickness(&self, default: f32) -> f32 {
        finitize_length(self.thickness.as_ref().map_or(default, MaybeSignal::get))
    }
    /// Resolve `inset`: override (subscribing) else `default`, sanitized —
    /// NaN / ±inf / negative become `0` (no trim), whichever side it came from.
    pub fn resolve_inset(&self, default: f32) -> f32 {
        finitize_length(self.inset.as_ref().map_or(default, MaybeSignal::get))
    }

    /// **THE hairline geometry** — the one rect every consumer paints a rule
    /// into, so no widget grows a second reading of `thickness` / `inset`.
    ///
    /// `run` is the axis the rule runs ALONG (`Horizontal` = a horizontal rule
    /// spanning the box's width). Given the box `bounds` the widget was laid out
    /// into and the resolved `thickness` / `inset`:
    ///
    /// * along the run, the rule is trimmed by `inset` at BOTH ends; an inset of
    ///   half the run or more collapses it to zero length at the run's centre
    ///   (it never inverts);
    /// * across the run, it is `thickness` wide (clamped to the box's cross
    ///   extent) and CENTRED in the box.
    ///
    /// `thickness` / `inset` are sanitized again here (NaN / ±inf / negative →
    /// `0`), and non-finite `bounds` yield an empty rect at a finite origin, so
    /// the result is always finite, non-negative and inside `bounds`. Paint
    /// it through [`Self::fill_rule`] (pixel snap + the empty-rule guard).
    pub fn rule_rect<S>(
        bounds: openapp_geo::space::Rect<S>,
        run: Orientation,
        thickness: f32,
        inset: f32,
    ) -> openapp_geo::space::Rect<S> {
        let origin = openapp_geo::space::Point::new(
            finite_or(bounds.origin.x, 0.0),
            finite_or(bounds.origin.y, 0.0),
        );
        let finite_box = bounds.origin.x.is_finite()
            && bounds.origin.y.is_finite()
            && bounds.size.width.is_finite()
            && bounds.size.height.is_finite();
        if !finite_box {
            return openapp_geo::space::Rect {
                origin,
                size: Size {
                    width: 0.0,
                    height: 0.0,
                },
            };
        }
        let (along, across) = match run {
            Orientation::Horizontal => (bounds.size.width, bounds.size.height),
            Orientation::Vertical => (bounds.size.height, bounds.size.width),
        };
        let (along, across) = (finitize_length(along), finitize_length(across));
        let trim = finitize_length(inset).min(along / 2.0);
        let length = along - 2.0 * trim;
        let thick = finitize_length(thickness).min(across);
        let cross_offset = (across - thick) / 2.0;
        match run {
            Orientation::Horizontal => openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(origin.x + trim, origin.y + cross_offset),
                size: Size {
                    width: length,
                    height: thick,
                },
            },
            Orientation::Vertical => openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(origin.x + cross_offset, origin.y + trim),
                size: Size {
                    width: thick,
                    height: length,
                },
            },
        }
    }

    /// **Paint a rule** — `rule` (from [`Self::rule_rect`]) pixel-snapped
    /// (`PaintCtx::snap_fill_rect`) and filled with `ink`, or NOTHING when it
    /// is empty: a `thickness` of 0, or a run trimmed to zero length, is no
    /// rule, and the snap's one-device-pixel floor must not resurrect it as a
    /// 1 px line or dot. Every consumer that snaps its rule paints through
    /// here.
    pub fn fill_rule(ctx: &mut crate::PaintCtx<'_>, rule: Rect, ink: Color) {
        if !(rule.size.width > 0.0 && rule.size.height > 0.0) {
            return;
        }
        let mut snapped = ctx.snap_fill_rect(rule);
        // Opposite half-pixel tie directions preserve the reflected rule.
        // Rounding both physical near edges upward shifts an RTL divider by
        // one pixel relative to its LTR counterpart.
        let scale = ctx.scale_factor;
        let near_dev = rule.origin.x * scale;
        let far_dev = (rule.origin.x + rule.size.width) * scale;
        if ctx.direction.is_rtl() && scale.is_finite() && scale > 0.0 && far_dev.is_finite() {
            snapped.origin.x = (far_dev - 0.5).ceil() / scale - snapped.size.width;
        } else if !ctx.direction.is_rtl()
            && scale.is_finite()
            && scale > 0.0
            && near_dev.is_finite()
        {
            snapped.origin.x = (near_dev + 0.5).floor() / scale;
        }
        ctx.painter.fill_rect(snapped, &Paint::Solid(ink));
    }
}

// ── the narrow kinds (api-h3 lane P, audit A31) ─────────────────────────────
//
// A part that cannot mean one of its kind's fields takes a kind WITHOUT that
// field. These used to be runtime refusals on the widget (`assert!(style.
// padding.is_none(), …)` in eleven part builders); the narrower kind makes the
// same refusal a compile error, so a part builder never rejects a legal value
// of its own parameter type. Each converts into the kind the widget resolves
// through, so every field resolves exactly as it did before.

/// **KIND 1a — FILL: a filled box with no content inset.** `background` /
/// `border` / `corner_radius` / `shadow` — a [`SurfaceStyle`] without
/// `padding`. The kind for a part whose box IS its geometry: a slider track /
/// track-fill strip, a calendar's today mark (the mark is its day cell), a
/// chip's dismiss disc (the disc is the dismiss target), a notification
/// banner's panel (its content inset is the banner's own), a breadcrumb chip
/// (its insets are theme tokens the measure shares). Handing such a part a
/// padding is a compile error.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct FillStyle {
    /// Box fill — a [`Paint`] or a colour that may name a theme ROLE.
    pub background: Option<MaybeSignal<Background>>,
    /// Border stroke.
    pub border: Option<MaybeSignal<Border>>,
    /// Uniform corner radius: logical px, or a step of the theme's radius
    /// ramp.
    pub corner_radius: Option<MaybeSignal<openapp_style::Radius>>,
    /// Drop shadow — its colour may name a theme ROLE.
    pub shadow: Option<MaybeSignal<ShadowStyle>>,
}

impl FillStyle {
    /// A fresh, all-unset FILL part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the box fill — anything [`IntoBackground`] accepts, including a
    /// [`ColorRole`](openapp_style::ColorRole).
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.background = Some(value.into_background());
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.border = Some(value.into());
        self
    }
    /// Set the uniform corner radius — anything
    /// [`IntoRadius`](openapp_style::IntoRadius) accepts: logical px, or a
    /// [`RadiusStep`](openapp_style::RadiusStep) that follows the theme's
    /// radius ramp (and a `with_theme` scope's), literal or reactive.
    pub fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self {
        self.corner_radius = Some(value.into_radius());
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.shadow = Some(value.into_shadow_style());
        self
    }
}

/// A fill is a surface with no padding: every field resolves through
/// [`SurfaceStyle`]'s resolvers unchanged.
impl From<FillStyle> for SurfaceStyle {
    fn from(style: FillStyle) -> Self {
        let FillStyle {
            background,
            border,
            corner_radius,
            shadow,
        } = style;
        let mut surface = SurfaceStyle::new();
        surface.background = background;
        surface.border = border;
        surface.corner_radius = corner_radius;
        surface.shadow = shadow;
        surface
    }
}

/// **KIND 1b — DISC: a fixed disc.** `background` / `border` / `shadow` — a
/// [`FillStyle`] without `corner_radius`, because a disc's silhouette is its
/// diameter. The kind for a slider thumb. Handing a disc a corner radius or a
/// padding is a compile error.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct DiscStyle {
    /// Disc fill — a [`Paint`] or a colour that may name a theme ROLE.
    pub background: Option<MaybeSignal<Background>>,
    /// Border stroke around the silhouette.
    pub border: Option<MaybeSignal<Border>>,
    /// Drop shadow under the disc.
    pub shadow: Option<MaybeSignal<ShadowStyle>>,
}

impl DiscStyle {
    /// A fresh, all-unset DISC part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the disc fill — anything [`IntoBackground`] accepts.
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.background = Some(value.into_background());
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.border = Some(value.into());
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.shadow = Some(value.into_shadow_style());
        self
    }
}

/// A disc is a surface with no radius and no padding.
impl From<DiscStyle> for SurfaceStyle {
    fn from(style: DiscStyle) -> Self {
        let DiscStyle {
            background,
            border,
            shadow,
        } = style;
        let mut surface = SurfaceStyle::new();
        surface.background = background;
        surface.border = border;
        surface.shadow = shadow;
        surface
    }
}

/// **KIND 2c — INK FILL: a filled box that carries text, with no content
/// inset of its own.** A [`FillStyle`] plus `color` and `font_size` — an
/// [`InkSurfaceStyle`] without `padding`. The kind for a notification
/// banner's action pill, whose inset is its label's.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct InkFillStyle {
    /// The box's fill, border, corner radius and shadow.
    pub fill: FillStyle,
    /// Text / foreground colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
    /// Font size: logical pixels, or a [`TypeStep`](openapp_style::TypeStep)
    /// of the consuming node's type ramp.
    pub font_size: Option<MaybeSignal<openapp_style::FontSize>>,
}

impl InkFillStyle {
    /// A fresh, all-unset INK-FILL part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the whole box part at once (fill, border, corner radius, shadow).
    pub fn fill(mut self, fill: FillStyle) -> Self {
        self.fill = fill;
        self
    }
    /// Set the box fill — anything [`IntoBackground`] accepts.
    pub fn background(mut self, value: impl IntoBackground) -> Self {
        self.fill = self.fill.background(value);
        self
    }
    /// Set the border stroke.
    pub fn border(mut self, value: impl Into<MaybeSignal<Border>>) -> Self {
        self.fill = self.fill.border(value);
        self
    }
    /// Set the uniform corner radius: logical px, or a
    /// [`RadiusStep`](openapp_style::RadiusStep) that follows the theme's
    /// radius ramp.
    pub fn corner_radius(mut self, value: impl openapp_style::IntoRadius) -> Self {
        self.fill = self.fill.corner_radius(value);
        self
    }
    /// Set the drop shadow — anything [`IntoShadowStyle`] accepts.
    pub fn shadow(mut self, value: impl IntoShadowStyle) -> Self {
        self.fill = self.fill.shadow(value);
        self
    }
    /// Set the text / foreground color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Set the font size — logical pixels or a
    /// [`TypeStep`](openapp_style::TypeStep), literal or reactive.
    pub fn font_size(mut self, value: impl openapp_style::IntoFontSize) -> Self {
        self.font_size = Some(value.into_font_size());
        self
    }
}

/// An ink fill is an ink surface with no padding.
impl From<InkFillStyle> for InkSurfaceStyle {
    fn from(style: InkFillStyle) -> Self {
        let InkFillStyle {
            fill,
            color,
            font_size,
        } = style;
        let mut ink = InkSurfaceStyle::new().surface(fill.into());
        ink.color = color;
        ink.font_size = font_size;
        ink
    }
}

/// **KIND 3a — RING: a closed rule.** `color` / `thickness` — a
/// [`HairlineStyle`] without `inset`, because a ring has no ends to trim.
/// The kind for a progress spinner's arc and track. Handing a ring an inset
/// is a compile error.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct RingStyle {
    /// The ring's ink colour, which may name a theme ROLE.
    pub color: Option<MaybeSignal<ThemeColor>>,
    /// The stroke width, in logical pixels.
    pub thickness: Option<MaybeSignal<f32>>,
}

impl RingStyle {
    /// A fresh, all-unset RING part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the ring's ink color.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Set the stroke width (logical px).
    pub fn thickness(mut self, value: impl Into<MaybeSignal<f32>>) -> Self {
        self.thickness = Some(value.into());
        self
    }
}

/// A ring is a hairline with no inset.
impl From<RingStyle> for HairlineStyle {
    fn from(style: RingStyle) -> Self {
        let RingStyle { color, thickness } = style;
        let mut rule = HairlineStyle::new();
        rule.color = color;
        rule.thickness = thickness;
        rule
    }
}

/// **KIND 4a — EDITOR INK: the inks a text editor paints over its own text.**
/// `caret` / `selection` / `find_highlight` — three colours, each of which may
/// name a theme ROLE. The kind every text-family editor (TextField, TextArea,
/// CodeArea, RichTextField, RichTextArea, RichDocArea) takes through its
/// `ink_style(..)` part builder. An unset field keeps the theme-derived ink:
/// the caret in the text colour, the selection band and the current find
/// match in the theme's selection and find inks.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct EditorInkStyle {
    /// The caret bar's colour.
    pub caret: Option<MaybeSignal<ThemeColor>>,
    /// The selection band, painted under the glyphs.
    pub selection: Option<MaybeSignal<ThemeColor>>,
    /// The current find-match band, painted under the glyphs.
    pub find_highlight: Option<MaybeSignal<ThemeColor>>,
}

impl EditorInkStyle {
    /// A fresh, all-unset EDITOR-INK part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the caret colour.
    pub fn caret(mut self, value: impl IntoThemeColor) -> Self {
        self.caret = Some(value.into_theme_color());
        self
    }
    /// Set the selection band colour.
    pub fn selection(mut self, value: impl IntoThemeColor) -> Self {
        self.selection = Some(value.into_theme_color());
        self
    }
    /// Set the current find-match band colour.
    pub fn find_highlight(mut self, value: impl IntoThemeColor) -> Self {
        self.find_highlight = Some(value.into_theme_color());
        self
    }
    /// Resolve `caret` against `theme`: override (subscribing) else `default`.
    pub fn resolve_caret(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        resolve_ink(self.caret.as_ref(), default, theme)
    }
    /// Resolve `selection` against `theme`: override (subscribing) else `default`.
    pub fn resolve_selection(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        resolve_ink(self.selection.as_ref(), default, theme)
    }
    /// Resolve `find_highlight` against `theme`: override (subscribing) else
    /// `default`.
    pub fn resolve_find_highlight(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        resolve_ink(self.find_highlight.as_ref(), default, theme)
    }
}

/// **KIND 4b — GUTTER: a band beside the text with ink of its own.**
/// `background` / `color` — the band's fill and the ink of what it shows (a
/// code editor's line numbers), each a colour that may name a theme ROLE. The
/// kind for `CodeArea::gutter_style`. No box geometry: the band's extent is
/// the editor's layout.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct GutterStyle {
    /// The gutter band's fill colour.
    pub background: Option<MaybeSignal<ThemeColor>>,
    /// The gutter's ink (line numbers).
    pub color: Option<MaybeSignal<ThemeColor>>,
}

impl GutterStyle {
    /// A fresh, all-unset GUTTER part override (the identity).
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the band's fill colour.
    pub fn background(mut self, value: impl IntoThemeColor) -> Self {
        self.background = Some(value.into_theme_color());
        self
    }
    /// Set the gutter's ink colour.
    pub fn color(mut self, value: impl IntoThemeColor) -> Self {
        self.color = Some(value.into_theme_color());
        self
    }
    /// Resolve `background` against `theme`: override (subscribing) else
    /// `default`.
    pub fn resolve_background(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        resolve_ink(self.background.as_ref(), default, theme)
    }
    /// Resolve `color` against `theme`: override (subscribing) else `default`.
    pub fn resolve_color(&self, default: impl Into<ThemeColor>, theme: &Theme) -> Color {
        resolve_ink(self.color.as_ref(), default, theme)
    }
}

/// One colour field: the override (subscribing) else `default`, resolved
/// against `theme`.
fn resolve_ink(
    value: Option<&MaybeSignal<ThemeColor>>,
    default: impl Into<ThemeColor>,
    theme: &Theme,
) -> Color {
    value
        .map_or_else(|| default.into(), MaybeSignal::get)
        .resolve(theme)
}
