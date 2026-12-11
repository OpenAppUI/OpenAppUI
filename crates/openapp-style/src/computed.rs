//! [`ComputedStyle`] — the fully-resolved `Style` produced by
//! [`crate::cascade()`]. Every field is non-`Option`.

use openapp_geo::Insets;
use openapp_paint::{Color, Paint, Shadow};

use crate::ShadowStyle;

use crate::palette;
use crate::style::{FontStyle, FontWeight, TextAlign, TextDecoration, TextTransform};
use crate::theme::Theme;
use crate::theme_color::ThemeColor;
use crate::{Background, Border, Outline, ResolvedBorder, ResolvedOutline};

/// Fully-resolved style — every field has a concrete value. Widgets
/// receive `&ComputedStyle` via `MeasureCtx::theme` and `PaintCtx.theme`.
/// Produced by [`crate::cascade()`] from a parent
/// `ComputedStyle` and a child [`crate::Style`] overlay.
#[derive(Clone, Debug)]
pub struct ComputedStyle {
    /// Foreground/text ink, carried UNRESOLVED. Crate-private: every reader
    /// outside the cascade goes through [`Self::ink`], with the theme of the
    /// node it paints — which is what lets an ink that names a
    /// [`ColorRole`](crate::ColorRole) follow the READING scope's theme rather
    /// than the one it was declared under.
    pub(crate) color: ThemeColor,
    /// Background fill, carried UNRESOLVED. Crate-private for the same reason
    /// as [`Self::color`]: every reader outside the cascade goes through
    /// [`Self::fill`], with the theme of the node it paints, so a background
    /// that names a [`ColorRole`](crate::ColorRole) follows the READING
    /// scope's theme rather than the one it was declared under.
    pub(crate) background: Background,
    /// Font family name.
    pub font_family: String,
    /// Font size in logical pixels — the cascade's BODY face (seeded from
    /// [`crate::TypeScale::body`] by [`Self::from_theme`], CARD A2).
    pub font_size: f32,
    /// The resolved type-scale ramp (CARD A5) — the theme's named type STEPS
    /// (`caption` / `small` / `body` / `title` / `heading`) carried onto the
    /// cascade so a widget can bind its type to a NAMED step, not a
    /// widget-intrinsic constant ratio.
    ///
    /// **Why the ramp rides the cascade.** Type size is an INHERITED property,
    /// so a widget's type must reach it through the cascade (THE SUB-THEME RULE
    /// on [`Theme`]). But a widget whose ramp differs from body text — a menu
    /// row is the `small` step, not `body` — needs the OTHER steps' values too,
    /// and the LAYOUT pass has only the cascade in hand (it never sees the app
    /// [`Theme`]). Carrying the ramp here is what lets a row's PITCH (laid from
    /// the cascade) and its INK (painted from the cascade) resolve the SAME
    /// named step, so an app controls the menu row size by editing the
    /// `small` TOKEN (`menu_chrome::menu_item_font_size` reads
    /// `type_scale.small`; the palette search reads `type_scale.title`).
    ///
    /// A RESET-style field with NO [`crate::Style`] overlay: it is seeded at the
    /// cascade root ([`Self::root_default`] / [`Self::from_theme`]) and
    /// inherited unchanged by every descendant — a `with_theme` scope re-roots
    /// it through [`Self::from_theme`], so a scoped subtree binds to the SCOPE's
    /// ramp. Sanitized at its point of USE (`menu_chrome`), not in
    /// `Self::finitize`, which touches only the historic scalar `f32` fields.
    ///
    /// **Why a ramp rides the cascade root.** LAYOUT-time ramps (this and
    /// [`Self::spacing`]) are carried here because layout, intrinsic
    /// measurement and geometry preparation see ONLY the [`ComputedStyle`],
    /// never the [`crate::Theme`]. PAINT-time colour roles are read from the
    /// `Theme` only; they do not ride the cascade.
    pub type_scale: crate::theme::TypeScale,
    /// The theme's SPACING ramp — the steps every
    /// control's stock padding and gaps derive from, through its default pack
    /// in [`crate::defaults`]. The `type_scale` twin: a RESET-style field with
    /// NO [`crate::Style`] overlay, seeded at the cascade root
    /// ([`Self::root_default`] / [`Self::from_theme`], sanitized there by
    /// [`crate::SpacingScale::sanitized`]) and inherited unchanged; a
    /// `with_theme` scope re-roots it, so a scoped subtree binds to the scope's
    /// ramp.
    ///
    /// LAYOUT-time ramps ride the cascade root because layout, intrinsic
    /// measurement and geometry preparation see only the [`ComputedStyle`];
    /// PAINT-time colour roles come from the [`crate::Theme`] only.
    pub spacing: crate::theme::SpacingScale,
    /// The theme's RADIUS ramp — the `spacing` twin: set at the cascade root
    /// and inherited unchanged; a `with_theme` scope replaces it. A
    /// [`crate::Radius::Step`] declaration resolves against it.
    pub radius: crate::theme::RadiusScale,
    /// The theme's MOTION scale — the `spacing` twin: a
    /// RESET-style field set at the cascade root ([`Self::root_default`] /
    /// [`Self::from_theme`]) and inherited unchanged; a `with_theme` scope
    /// re-roots it, so a scoped subtree's animations follow the scope's
    /// scale. Read by role through [`crate::defaults::motion`].
    pub motion: crate::theme::MotionScale,
    /// The theme's DWELL scale — the `motion` twin for
    /// waits: set at the cascade root, inherited unchanged, re-rooted by a
    /// `with_theme` scope; reduce motion does not touch it.
    pub dwell: crate::theme::DwellScale,
    /// The theme's DENSITY — the `motion` twin: set at the
    /// cascade root, inherited unchanged, re-rooted by a `with_theme` scope.
    /// Every row host's pitch reads it through [`crate::defaults::row_pitch`].
    pub density: crate::theme::Density,
    /// Logical font weight.
    pub font_weight: FontWeight,
    /// Italic vs upright.
    pub font_style: FontStyle,
    /// Horizontal text alignment.
    pub text_align: TextAlign,
    /// Line height as a multiplier of `font_size`.
    pub line_height: f32,
    /// True when a local or ancestor style explicitly declared line height.
    /// Distinguishes an explicit root-default value from an unset widget default.
    pub line_height_declared: bool,
    /// Extra tracking added after every glyph cluster, in logical pixels
    /// (`0.0` = no extra tracking).
    pub letter_spacing: f32,
    /// Extra advance added to every inter-word space, in logical pixels
    /// (`0.0` = no extra word spacing).
    pub word_spacing: f32,
    /// Text decoration (underline / strikethrough).
    pub text_decoration: TextDecoration,
    /// Case transform applied to the display string ([`TextTransform::None`]
    /// = display equals model).
    pub text_transform: TextTransform,
    /// Chrome vs model text: [`openapp_paint::TextKind::Label`]
    /// by default; a collection's mounted row declares `Content`.
    pub text_kind: openapp_paint::TextKind,
    /// Inner padding.
    pub padding: Insets,
    /// Border around the content rect — a DECLARATION whose colour may name a
    /// role. Crate-private: painters read it resolved through
    /// [`Self::border`]; layout and damage arithmetic, which have no theme and
    /// must not grow one, read the declaration through
    /// [`Self::declared_border`].
    pub(crate) border: Border,
    /// Corner radius in logical pixels.
    pub corner_radius: f32,
    /// Drop shadow — a DECLARATION whose colour may name a role.
    /// Crate-private: painters read it resolved through [`Self::shadow`];
    /// damage arithmetic, which has no theme, reads the declaration through
    /// [`Self::declared_shadow`].
    pub(crate) shadow: ShadowStyle,
    /// Ring outside the box ([`Outline::NONE`] = none). Paint-only.
    ///
    /// Crate-private, like [`Self::color`] and [`Self::background`]: the ring
    /// is a DECLARATION whose colour may name a role, so every reader outside
    /// the cascade goes through [`Self::outline`] with the theme of the node
    /// it paints. Paint-only means no layout path ever needs the declaration,
    /// so there is deliberately no theme-free accessor beside the door.
    pub(crate) outline: Outline,
    /// **The state layer** over [`Self::background`] — ink laid OVER the fill
    /// rather than replacing it, carried UNRESOLVED like every colour. Read
    /// through [`Self::wash_ink`], with the theme of the node being painted.
    ///
    /// Transparent means "no pointer state", which paints no op at all. It is
    /// composited by exactly ONE painter
    /// (`openapp_widget::paint_resolved_surface`), never by a widget — see
    /// `conf_style_composing_washes`.
    pub(crate) wash: ThemeColor,
    /// Opacity multiplier in `[0.0, 1.0]`.
    pub opacity: f32,
    /// Normalized material for the compositor, reset at every element.
    pub backdrop_material: crate::BackdropMaterial,
    /// Explicit backdrop scope, reset at every element.
    pub composition_isolation: crate::CompositionIsolation,
}

/// The cascade root's line-height multiplier — [`ComputedStyle::root_default`]
/// seeds it and `finitize` restores it for a non-finite value (one value,
/// two readers).
const ROOT_LINE_HEIGHT: f32 = 1.2;

impl ComputedStyle {
    /// This node's foreground/text ink, resolved against `theme` — the theme
    /// the node paints under (`PaintCtx::app_theme()`, `GeometryCtx::app_theme`),
    /// which a `with_theme` scope re-points.
    ///
    /// The ONE read path for the inherited ink, so
    /// that an ink naming a colour ROLE resolves against the reading node's
    /// theme scope, not the scope it was declared in. A literal ink ignores
    /// `theme`.
    pub fn ink(&self, theme: &Theme) -> Color {
        self.color.resolve(theme)
    }

    /// This node's background fill, resolved against `theme` — the theme the
    /// node paints under, which a `with_theme` scope re-points.
    ///
    /// The ONE read path for the resolved background, named differently from
    /// the field it reads so that a resolved read never looks like a raw one.
    /// A stated [`Paint`] — a gradient, an image — ignores `theme`.
    pub fn fill(&self, theme: &Theme) -> Paint {
        self.background.resolve(theme)
    }

    /// This node's outline ring, resolved against `theme` — the theme the
    /// node paints under, which a `with_theme` scope re-points.
    ///
    /// The ONE read path for the ring. It shares
    /// the field's name because the field is crate-private: outside
    /// openapp-style this method is the only spelling there is, so a raw read
    /// cannot be mistaken for a resolved one. Visibility and the exact damage
    /// reach are asked of the [`ResolvedOutline`] it returns.
    pub fn outline(&self, theme: &Theme) -> ResolvedOutline {
        self.outline.resolve(theme)
    }

    /// This node's border, resolved against `theme` — the theme the node
    /// paints under, which a `with_theme` scope re-points.
    ///
    /// The ONE read path for a paintable border.
    /// Like [`Self::outline`] it shares the field's name because the field is
    /// crate-private. Whether the border inks is asked of the
    /// [`ResolvedBorder`] it returns.
    pub fn border(&self, theme: &Theme) -> ResolvedBorder {
        self.border.resolve(theme)
    }

    /// The border DECLARATION, unresolved — for the questions that have no
    /// theme and must not grow one: layout (`insets()`), the stroke pattern
    /// (`stroke()`), equality, and the conservative damage answer (a declared
    /// border of positive width is assumed to ink).
    ///
    /// It MUST NOT be used to get a colour to paint: its `color` is a
    /// [`ThemeColor`] that may name a role, and resolving it anywhere but
    /// against the painting node's theme is exactly the wrong-scope read this
    /// accessor split exists to prevent. A paintable border is [`Self::border`]`(theme)`.
    pub fn declared_border(&self) -> &Border {
        &self.border
    }

    /// This node's drop shadow, resolved against `theme` — the theme the node
    /// paints under, which a `with_theme` scope re-points.
    ///
    /// The ONE read path for a paintable shadow.
    /// It returns the paint crate's [`Shadow`], which is what the painter and
    /// the shadow cache key take — never the declaration.
    pub fn shadow(&self, theme: &Theme) -> Shadow {
        self.shadow.resolve(theme)
    }

    /// The shadow DECLARATION, unresolved — for the questions that have no
    /// theme and must not grow one: the damage halo (its offset, blur and
    /// spread, assumed to ink) and equality.
    ///
    /// It MUST NOT be used to get a colour to paint: its `color` is a
    /// [`ThemeColor`] that may name a role, and a shadow resolved anywhere but
    /// against the painting node's theme is the wrong-scope read this split
    /// exists to prevent. A paintable shadow is [`Self::shadow`]`(theme)`.
    pub fn declared_shadow(&self) -> &ShadowStyle {
        &self.shadow
    }

    /// This node's STATE LAYER, resolved against `theme` — the wash laid over
    /// [`Self::fill`] rather than replacing it.
    ///
    /// A fully transparent result means the surface is in no pointer state;
    /// the one painter that reads this skips the op entirely, so an idle
    /// widget's op stream is unchanged by the field existing.
    pub fn wash_ink(&self, theme: &Theme) -> Color {
        self.wash.resolve(theme)
    }

    /// The framework's hard-coded default starting point for the cascade
    /// root. Concrete defaults: black text, transparent background, 14pt
    /// regular system font, zero insets, no border, no shadow, opacity
    /// 1.0.
    pub fn root_default() -> Self {
        Self {
            color: ThemeColor::Literal(palette::NEUTRAL_TEXT_BLACK),
            background: Background::TRANSPARENT,
            font_family: String::from(crate::SYSTEM_UI_FAMILY),
            // THE cascade's starting type face. Sourced from the TYPE TOKEN
            // (`TypeScale::baseline().body`) — the SAME token `from_theme`
            // seeds the theme-driven root from (`theme.type_scale.body`), so
            // the framework-default root and every themed root share ONE type
            // source by construction (CARD A2), not two 14.0 literals that
            // happen to agree. `TypeScale::baseline().body` is defined as
            // `DEFAULT_FONT_SIZE_BODY` — the constant that is still the
            // denominator of every widget-intrinsic type RATIO — so a ratio
            // reproduces its historic absolute exactly at the default cascade.
            font_size: crate::theme::TypeScale::baseline().body,
            // CARD A5 — the framework-default type ramp on the cascade root.
            // The SAME `TypeScale::baseline()` `font_size` above draws its body
            // face from, so the ramp and the seeded body face cannot drift; a
            // themed root replaces the whole ramp in `from_theme`.
            type_scale: crate::theme::TypeScale::baseline(),
            spacing: crate::theme::SpacingScale::baseline(),
            radius: crate::theme::RadiusScale::baseline(),
            motion: crate::theme::MotionScale::baseline(),
            dwell: crate::theme::DwellScale::baseline(),
            density: crate::theme::Density::regular(),
            font_weight: FontWeight::Regular,
            font_style: FontStyle::Normal,
            text_align: TextAlign::Start,
            line_height: ROOT_LINE_HEIGHT,
            line_height_declared: false,
            // Card 1b — inert typography defaults. `0.0` spacing +
            // `None`/`None` decoration/transform keep the resolved root
            // byte-identical to the pre-field cascade (goldens do not move).
            letter_spacing: 0.0,
            word_spacing: 0.0,
            text_decoration: TextDecoration::None,
            text_transform: TextTransform::None,
            text_kind: openapp_paint::TextKind::Label,
            padding: Insets::default(),
            border: Border::NONE,
            corner_radius: 0.0,
            shadow: ShadowStyle::NONE,
            outline: Outline::NONE,
            wash: ThemeColor::TRANSPARENT,
            opacity: 1.0,
            backdrop_material: crate::BackdropMaterial::NONE,
            composition_isolation: crate::CompositionIsolation::Auto,
        }
    }

    /// Normalize the numeric (`f32`) fields to a finite, in-contract
    /// range — the single finiteness SSOT for the style cascade.
    ///
    /// Called at the TAIL of [`crate::cascade()`],
    /// [`crate::apply_pseudo_states`]'s `merge_overlay`, and
    /// [`crate::cascade_with_accessibility`] so a hostile [`crate::Style`]
    /// overlay (NaN / ±Inf / out-of-range `f32`, or a
    /// [`crate::Dimension::Px`]`(NaN)`) can never produce a garbage
    /// `ComputedStyle` that flows into layout / paint / the unguarded
    /// `openapp-text` font-size setter.
    ///
    /// Specifically:
    ///
    /// - [`Self::font_size`] — NaN/±Inf or `<= 0.0` ⇒
    ///   [`Self::root_default`]'s positive `font_size` (`14.0`). Layout +
    ///   text both require a finite, positive size.
    /// - [`Self::line_height`] — NaN/±Inf ⇒ `root_default` (`1.2`);
    ///   otherwise floored at `0.0` (a negative line-height is nonsense).
    /// - [`Self::letter_spacing`] / [`Self::word_spacing`] — NaN/±Inf ⇒
    ///   `0.0` (the inert default). A NEGATIVE value is left intact: tighter
    ///   tracking / word spacing is legitimate, unlike a negative
    ///   line-height, so only the non-finite case is normalized.
    /// - [`Self::corner_radius`] — NaN/±Inf ⇒ `0.0`; otherwise floored at
    ///   `0.0`.
    /// - [`Self::opacity`] — NaN ⇒ `1.0`; otherwise clamped into the
    ///   documented `[0.0, 1.0]` invariant (which `clamp` also maps ±Inf
    ///   to the bound).
    ///
    /// This touches ONLY the `f32` fields; the `Color` / `Paint` arms
    /// (`color` / `background`) are left untouched. (Box-sizing —
    /// `width` / `height` / `min` / `max` — no longer lives on `Style` /
    /// `ComputedStyle`; it is sourced per-widget through
    /// `Widget::layout_style()` and finitized by the layout engine.)
    pub(crate) fn finitize(&mut self) {
        // The two root defaults this needs, read on their own: building the
        // whole `root_default()` here allocated its font-family `String` on
        // EVERY cascade (the resolver's one allocation per resolve —
        // `behav_a4_seam_zero_alloc`).

        // font_size: must be finite AND strictly positive.
        if !self.font_size.is_finite() || self.font_size <= 0.0 {
            self.font_size = crate::theme::TypeScale::baseline().body;
        }

        // line_height: finite, floored at 0.0.
        if !self.line_height.is_finite() {
            self.line_height = ROOT_LINE_HEIGHT;
        } else if self.line_height < 0.0 {
            self.line_height = 0.0;
        }

        // letter_spacing / word_spacing: non-finite ⇒ 0.0 (the inert
        // default). Negatives are preserved — tighter tracking / word
        // spacing is a legitimate style, so only NaN/±Inf is normalized.
        if !self.letter_spacing.is_finite() {
            self.letter_spacing = 0.0;
        }
        if !self.word_spacing.is_finite() {
            self.word_spacing = 0.0;
        }

        // corner_radius: finite, floored at 0.0. A non-finite OR negative
        // radius collapses to 0.0 (sharp corners) — both are nonsense as a
        // pixel radius.
        if !self.corner_radius.is_finite() || self.corner_radius < 0.0 {
            self.corner_radius = 0.0;
        }

        // opacity: finite, clamped into the documented [0.0, 1.0]
        // invariant. NaN does not survive `clamp` (NaN.clamp -> NaN), so
        // sanitize it explicitly first; ±Inf clamps to the bounds.
        if self.opacity.is_nan() {
            self.opacity = 1.0;
        } else {
            self.opacity = self.opacity.clamp(0.0, 1.0);
        }
    }

    /// Build a cascade-root [`ComputedStyle`] from a [`Theme`].
    ///
    /// The
    /// [`openapp_widget::Runtime::subscribe_theme`][rt-sub] effect calls
    /// this to convert the latest `Signal<Theme>` value into a
    /// `ComputedStyle` written through the per-window
    /// `Rc<RefCell<ComputedStyle>>` cell. The next paint pass reads
    /// the cell and observes the new theme.
    ///
    /// The conversion is intentionally SHALLOW — the resulting style
    /// inherits [`Self::root_default`] for every field EXCEPT the
    /// theme-derived overrides:
    ///
    /// - `Self::background` ← `Paint::Solid(theme.background)`
    /// - `Self::color` ← `theme.on_background`
    /// - [`Self::font_family`] ← `theme.font_family.clone()`
    /// - [`Self::font_size`] ← `theme.font_size_body`
    ///
    /// This constructor does NOT overlay widget styles; it builds the
    /// CASCADE ROOT consumed by `MeasureCtx::theme` / `PaintCtx::theme`
    /// for GENERIC styling (`background` / `color`).
    ///
    /// **Colour roles are NOT on the cascade root.** A paint-time colour role
    /// (`surface`, `error`,
    /// `primary`, `on_primary`, …) is read from the resolved [`Theme`] only —
    /// `openapp_widget::PaintCtx::app_theme`, which a `with_theme` scope
    /// re-points — never from a copy carried here, so a role has ONE channel.
    /// The rich per-variant control palettes (`Theme.buttons` / `text_field` /
    /// `dialog`) flow the same resolved-`Theme` path:
    /// [`openapp_widget::Runtime::subscribe_theme`][rt-sub] re-resolves the
    /// incoming theme's per-variant overrides ONCE at the ingestion edge, read
    /// as `ctx.app_theme().buttons.<variant>`. The cascade root carries only the
    /// INHERITED / overlayable properties plus the LAYOUT-time ramps
    /// ([`Self::type_scale`], [`Self::spacing`]).
    ///
    /// The window-background-clear in `Runtime::paint` reads
    /// `Self::background` produced by this function.
    ///
    /// [rt-sub]: ../../openapp_widget/struct.Runtime.html#method.subscribe_theme
    pub fn from_theme(theme: &Theme) -> Self {
        let mut style = Self::root_default();
        // LITERALS of the theme's own fields, not `ColorRole::Background` /
        // `ColorRole::OnBackground`: the root is re-seeded per theme scope
        // (`ScopedTheme::resolve`), so it already carries the right theme's
        // value, and a role here would only add a second resolution of the
        // same field. A role earns its keep on a DECLARATION that outlives its
        // scope, which the root never does.
        style.background = Background::from(theme.background);
        style.color = ThemeColor::Literal(theme.on_background);
        style.font_family = theme.font_family.clone();
        // CARD A2 — seed the cascade-root font size from the TYPE TOKEN
        // `theme.type_scale.body` (the de-jure cascade-root type source;
        // `Theme::font_size_body()` is a pure read of this same field). The
        // token, not a loose scalar, is what a widget-intrinsic ratio divides
        // and what `subscribe_theme` moves when an app themes the body face.
        //
        // fix[7] — finitize the token on the theme→root-ComputedStyle edge. A
        // `Theme` built by direct pub-field mutation can carry a NaN / ±Inf /
        // non-positive `type_scale.body`; a non-finite cascade root would
        // inherit straight down to every descendant (no downstream font-size
        // finitizer). Fall back to the framework default so the cascade root is
        // ALWAYS finite + positive. The built-in `Theme::light()`/`dark()`
        // carry a finite, positive body size, so this is a no-op for them (the
        // inline `from_theme_light_carries_*` pins stay green).
        let token_body = theme.type_scale.body;
        style.font_size = if token_body.is_finite() && token_body > 0.0 {
            token_body
        } else {
            Self::root_default().font_size
        };
        // CARD A5 — carry the theme's whole type ramp onto the cascade root, so
        // a widget can bind to a NAMED step (`type_scale.small` for a menu row,
        // `type_scale.title` for the palette search) and the LAYOUT pass — which
        // sees only the cascade — resolves the same step the paint pass does.
        // A `with_theme` scope re-roots through here, so a scoped subtree binds
        // to the scope's ramp. The individual steps are sanitized where the menu
        // family reads them (`menu_chrome`); `font_size` above stays the SSOT
        // finiteness guard for the cascade-root body face.
        style.type_scale = theme.type_scale.clone();
        // Card `padding-defaults` — the spacing ramp rides the root the same
        // way, sanitized on this edge so no widget lays out a malformed inset.
        style.spacing = theme.spacing.sanitized();
        style.radius = theme.radius.clone();
        // Card `w3-25` — the motion scale rides the root the same way.
        style.motion = theme.motion;
        // Card api-tuning-consts — the dwell scale rides the root the same way.
        style.dwell = theme.dwell;
        // Card `w3-24` — the density rides the root the same way.
        style.density = theme.density;
        style
    }
}

macro_rules! computed_companion_eq {
    ($left:ident, $right:ident, $field:ident, memo) => {
        openapp_geo::MemoEq::memo_eq(&$left.$field, &$right.$field)
    };
    ($left:ident, $right:ident, $field:ident, plain) => {
        $left.$field == $right.$field
    };
}
macro_rules! computed_fields_eq {
    (context { $left:ident, $right:ident }
     fields { $(($field:ident: $decl:ty => $computed:ty;
         tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
         read $read:ident; painted $painted:ident;
         style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
     computed_companions { $(($companion:ident: $ty:ty; equality $equality:ident))* }
     props_only $props_only:tt) => {{
        // No `..`: an added stored field must participate in the schema.
        let ComputedStyle { $($field: _,)* $($companion: _,)* } = $left;
        true $(&& openapp_geo::MemoEq::memo_eq(&$left.$field, &$right.$field))*
            $(&& computed_companion_eq!($left, $right, $companion, $equality))*
    }};
}

// Conservative full-style equality for preparation cache keys. Like Style's
// existing equality, non-comparable image paints remain unequal; this may
// recompute extra work but never suppresses a real style change.
impl PartialEq for ComputedStyle {
    fn eq(&self, other: &Self) -> bool {
        crate::style_fields::with_style_fields!(computed_fields_eq; self, other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_default_has_documented_values() {
        let cs = ComputedStyle::root_default();
        assert_eq!(cs.color, ThemeColor::Literal(Color::rgb(0, 0, 0)));
        assert_eq!(cs.font_size, 14.0);
        assert_eq!(cs.font_weight, FontWeight::Regular);
        assert_eq!(cs.line_height, 1.2);
        // Card 1b — inert typography defaults (byte-identical resolve).
        assert_eq!(cs.letter_spacing, 0.0);
        assert_eq!(cs.word_spacing, 0.0);
        assert_eq!(cs.text_decoration, TextDecoration::None);
        assert_eq!(cs.text_transform, TextTransform::None);
        assert_eq!(cs.opacity, 1.0);
        assert_eq!(cs.corner_radius, 0.0);
        assert_eq!(cs.padding, Insets::default());
        assert_eq!(cs.border, Border::NONE);
    }

    /// `ComputedStyle::from_theme(&Theme::light())` produces
    /// the documented cascade-root with `background = Paint::Solid(
    /// Theme::light().background)` + `color = theme.on_background`.
    /// The light theme's background is `#F5F5F7`.
    #[test]
    fn from_theme_light_carries_background_and_color() {
        let theme = Theme::light();
        let cs = ComputedStyle::from_theme(&theme);
        // Destructure the Paint::Solid variant — Paint does NOT
        // derive PartialEq (gradient / image variants would require
        // bitwise stop-list equality, which is out of scope), so
        // `Paint::solid_color` + manual color extraction is the canonical pin.
        let fill = cs.fill(&theme);
        match fill.solid_color() {
            Some(c) => assert_eq!(c, theme.background),
            None => panic!("from_theme produces Paint::Solid background, got {fill:?}"),
        }
        assert_eq!(cs.color, ThemeColor::Literal(theme.on_background));
        assert_eq!(cs.font_family, theme.font_family);
        assert_eq!(cs.font_size, theme.font_size_body());

        // NEGATIVE-COMPLEMENT pin: `from_theme` is a SHALLOW cascade
        // root — it overrides EXACTLY {background, color,
        // font_family, font_size, type_scale, spacing} and leaves EVERY
        // other field at `root_default()`. Per-widget box-model/decoration styling
        // lives in `cascade()`, never in the root. Any spurious extra
        // override inside `from_theme` (e.g. `style.corner_radius =
        // 6.0;`) flips one of these RED.
        let root = ComputedStyle::root_default();
        assert_eq!(
            cs.corner_radius, root.corner_radius,
            "from_theme is SHALLOW — corner_radius must stay root_default"
        );
        assert_eq!(cs.padding, root.padding);
        assert_eq!(cs.border, root.border);
        assert_eq!(cs.opacity, root.opacity);
        assert_eq!(cs.line_height, root.line_height);
        assert_eq!(cs.font_weight, root.font_weight);
        assert_eq!(cs.font_style, root.font_style);
        assert_eq!(cs.text_align, root.text_align);
        // Card 1b — the four new typography fields are NOT theme-derived;
        // `from_theme` leaves them at the inert `root_default` value.
        assert_eq!(cs.letter_spacing, root.letter_spacing);
        assert_eq!(cs.word_spacing, root.word_spacing);
        assert_eq!(cs.text_decoration, root.text_decoration);
        assert_eq!(cs.text_transform, root.text_transform);
    }

    /// Flipping the source theme between `light` and `dark`
    /// produces a different `ComputedStyle::background`. This is the
    /// load-bearing structural witness for Class E #23: pre-fix the
    /// per-window paint never observed any change because
    /// `Runtime::subscribe_theme` did not call this constructor (the
    /// constructor itself did not exist). Post-fix the constructor +
    /// the cascade-write seam together produce a fresh
    /// `ComputedStyle` per theme write.
    #[test]
    fn from_theme_light_vs_dark_backgrounds_differ() {
        let light = ComputedStyle::from_theme(&Theme::light());
        let dark = ComputedStyle::from_theme(&Theme::dark());
        let light_bg = light
            .fill(&Theme::light())
            .solid_color()
            .expect("light from_theme produces Paint::Solid background");
        let dark_bg = dark
            .fill(&Theme::dark())
            .solid_color()
            .expect("dark from_theme produces Paint::Solid background");
        assert_ne!(
            light_bg, dark_bg,
            "Theme::light().background and Theme::dark().background \
             must differ — else Class E #23 is unobservable"
        );

        // Per-field override-set witness: from_theme overrides EXACTLY
        // the documented theme-derived fields and inherits root_default
        // for the complement (ARCHITECTURE.md §8.2). The light-vs-dark
        // delta is confined to the theme-derived palette fields, NOT to
        // box-model/decoration fields.
        //
        // (1) Override set tracks its theme.
        assert_eq!(light.ink(&Theme::light()), Theme::light().on_background);
        assert_eq!(dark.ink(&Theme::dark()), Theme::dark().on_background);
        // (2) Complement stays at root_default for BOTH themes — a
        // spurious extra override (e.g. `style.corner_radius = 6.0;`)
        // inside from_theme trips these RED.
        let r = ComputedStyle::root_default();
        for cs in [&light, &dark] {
            assert_eq!(cs.corner_radius, r.corner_radius);
            assert_eq!(cs.padding, r.padding);
            assert_eq!(cs.opacity, r.opacity);
            assert_eq!(cs.line_height, r.line_height);
        }
    }
}
