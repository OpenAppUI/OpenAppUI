//! [`ShadowStyle`] — a drop-shadow DECLARATION whose colour may name a theme
//! role — and [`IntoShadowStyle`], the one door every shadow builder takes.
//!
//! # Why THIS declaration takes the new name
//!
//! [`Border`](crate::Border) and [`Outline`](crate::Outline) keep their names
//! as declarations and gave the new name to the resolved type
//! ([`ResolvedBorder`](crate::ResolvedBorder) /
//! [`ResolvedOutline`](crate::ResolvedOutline)), because both halves live in
//! this crate. A shadow's resolved type is [`openapp_paint::Shadow`], and it
//! lives in the paint leaf, which knows nothing about themes and must not:
//! `ShadowKey` hashes its colour to key rasterised shadows, and a cache key may
//! never hold an unresolved value (two roles compare equal across a theme swap
//! while resolving differently). So here the DECLARATION is the one that takes
//! the new name. The asymmetry follows the crate boundary, not a naming whim —
//! do not "fix" it.

use openapp_geo::Point;
use openapp_paint::{Color, Shadow};
use openapp_signals::MaybeSignal;

use crate::{Theme, ThemeColor};

/// A drop-shadow declaration: `color` (which may name a theme role), `offset`,
/// `blur` and `spread`, exactly the geometry of [`openapp_paint::Shadow`].
///
/// Produced from a literal shadow by `From<Shadow>`, or by [`Self::new`] with a
/// role; resolved against the painting node's theme by [`Self::resolve`] —
/// reached from a computed style only through `ComputedStyle::shadow(theme)`.
///
/// Whether a shadow inks is not answerable here: a role's alpha belongs to a
/// theme the declaration has not met. Damage arithmetic that has no theme
/// assumes it does (see `openapp_widget::declared_shadow_overflow`).
///
/// [`ShadowStyle::NONE`] is the cascade-reset default.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ShadowStyle {
    /// Shadow colour, carried UNRESOLVED. Alpha governs the shadow's opacity —
    /// once it has met a theme.
    pub color: ThemeColor,
    /// Offset of the shadow relative to the casting path, in logical pixels.
    pub offset: Point,
    /// Gaussian blur radius in logical pixels.
    pub blur: f32,
    /// Outward expansion of the casting path, in logical pixels, before the
    /// blur is applied. Negative values contract the shadow.
    pub spread: f32,
}

impl ShadowStyle {
    /// No shadow: zero offset, blur and spread, transparent. The
    /// cascade-reset default, the declaration twin of [`Shadow::NONE`].
    pub const NONE: ShadowStyle = ShadowStyle {
        color: ThemeColor::Literal(Color::from_rgba_u32(0x00_00_00_00)),
        offset: Point::new(0.0, 0.0),
        blur: 0.0,
        spread: 0.0,
    };

    /// A shadow cast `offset` from its path, blurred by `blur`, spread by
    /// `spread`, in `color` — a literal or a theme role.
    pub fn new(offset: Point, blur: f32, spread: f32, color: impl Into<ThemeColor>) -> Self {
        Self {
            color: color.into(),
            offset,
            blur,
            spread,
        }
    }

    /// This shadow with its colour resolved against `theme` — the value the
    /// painter and the shadow cache take.
    pub fn resolve(&self, theme: &Theme) -> Shadow {
        Shadow::new(self.offset, self.blur, self.color.resolve(theme)).with_spread(self.spread)
    }
}

impl Default for ShadowStyle {
    fn default() -> Self {
        Self::NONE
    }
}

/// A literal shadow is a declaration whose colour ignores the theme — so every
/// plain `Shadow { .. }` value works wherever a declaration goes.
impl From<Shadow> for ShadowStyle {
    fn from(shadow: Shadow) -> Self {
        Self {
            color: ThemeColor::Literal(shadow.color),
            offset: shadow.offset,
            blur: shadow.blur,
            spread: shadow.spread,
        }
    }
}

/// **The one shadow door** — everything a shadow builder accepts, as a
/// (possibly reactive) declaration.
///
/// The same arrangement as [`IntoBackground`](crate::IntoBackground): the
/// declaration and its signal shapes pass through, and the RESOLVED type's
/// shapes (`Shadow`, `Signal<Shadow>`, …) convert as literals, so every
/// `.shadow(Shadow { .. })` compiles. A role
/// enters through the declaration's own constructor, [`ShadowStyle::new`].
///
/// Signal shapes are carried by [`MaybeSignal::map`], which stays PEEKABLE —
/// a shadow is read on damage paths, which must not subscribe.
///
/// Sealed: the framework owns the accepted source types.
pub trait IntoShadowStyle: shadow_sealed::Sealed {
    /// This value as a shadow declaration.
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle>;
}

mod shadow_sealed {
    use super::{MaybeSignal, Shadow, ShadowStyle};
    /// The seal of [`super::IntoShadowStyle`]: the declaration, the resolved
    /// shadow, and their signal shapes.
    pub trait Sealed {}
    impl Sealed for ShadowStyle {}
    impl Sealed for MaybeSignal<ShadowStyle> {}
    impl Sealed for openapp_signals::Signal<ShadowStyle> {}
    impl Sealed for openapp_signals::ReadSignal<ShadowStyle> {}
    impl Sealed for Shadow {}
    impl Sealed for MaybeSignal<Shadow> {}
    impl Sealed for openapp_signals::Signal<Shadow> {}
    impl Sealed for openapp_signals::ReadSignal<Shadow> {}
}

impl IntoShadowStyle for ShadowStyle {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::value(self)
    }
}

impl IntoShadowStyle for MaybeSignal<ShadowStyle> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        self
    }
}

impl IntoShadowStyle for openapp_signals::Signal<ShadowStyle> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::signal(self.read_only())
    }
}

impl IntoShadowStyle for openapp_signals::ReadSignal<ShadowStyle> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::signal(self)
    }
}

impl IntoShadowStyle for Shadow {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::value(self.into())
    }
}

impl IntoShadowStyle for MaybeSignal<Shadow> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        self.map(ShadowStyle::from)
    }
}

impl IntoShadowStyle for openapp_signals::Signal<Shadow> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::signal(self.read_only()).map(ShadowStyle::from)
    }
}

impl IntoShadowStyle for openapp_signals::ReadSignal<Shadow> {
    fn into_shadow_style(self) -> MaybeSignal<ShadowStyle> {
        MaybeSignal::signal(self).map(ShadowStyle::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorRole;

    #[test]
    fn none_is_the_declaration_twin_of_the_paint_none() {
        const _: ShadowStyle = ShadowStyle::NONE;
        assert_eq!(ShadowStyle::NONE.resolve(&Theme::light()), Shadow::NONE);
        assert_eq!(ShadowStyle::from(Shadow::NONE), ShadowStyle::NONE);
        assert_eq!(ShadowStyle::default(), ShadowStyle::NONE);
    }

    #[test]
    fn a_role_valued_shadow_resolves_to_the_reading_theme() {
        let s = ShadowStyle::new(Point::new(0.0, 2.0), 4.0, 1.0, ColorRole::OnBackground);
        let (light, dark) = (Theme::light(), Theme::dark());
        assert_eq!(s.resolve(&light).color, light.on_background);
        assert_eq!(s.resolve(&dark).color, dark.on_background);
        assert_ne!(light.on_background, dark.on_background, "the arm must bite");
        // The geometry is the declaration's, under every theme.
        let r = s.resolve(&dark);
        assert_eq!((r.offset, r.blur, r.spread), (s.offset, s.blur, s.spread));
    }

    #[test]
    fn a_literal_shadow_round_trips_and_ignores_the_theme() {
        let lit = Shadow::new(
            Point::new(1.0, 3.0),
            6.0,
            Color::rgba(0x10, 0x20, 0x30, 0x40),
        )
        .with_spread(-1.0);
        let decl = ShadowStyle::from(lit);
        assert_eq!(decl.resolve(&Theme::light()), lit);
        assert_eq!(decl.resolve(&Theme::dark()), lit);
    }

    #[test]
    fn every_shadow_shape_reaches_the_door_and_stays_peekable() {
        openapp_signals::SignalScope::new().run(|| {
            let lit = Shadow::NONE.with_color(Color::rgb(1, 2, 3));
            let role = ShadowStyle::new(Point::new(0.0, 1.0), 2.0, 0.0, ColorRole::Primary);
            assert_eq!(lit.into_shadow_style().peek(), ShadowStyle::from(lit));
            assert_eq!(role.into_shadow_style().peek(), role);
            let sig = openapp_signals::Signal::new(lit);
            let declared = sig.clone().into_shadow_style();
            assert_eq!(declared.peek(), ShadowStyle::from(lit));
            let next = lit.with_blur(9.0);
            sig.set(next);
            assert_eq!(
                declared.peek(),
                ShadowStyle::from(next),
                "a signal-bound shadow is read through `map`, which stays peekable"
            );
            let role_sig = openapp_signals::Signal::new(role);
            assert_eq!(role_sig.into_shadow_style().peek(), role);
        });
    }
}
