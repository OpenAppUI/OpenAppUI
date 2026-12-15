//! [`Background`] — a background fill that may name a theme ROLE.
//!
//! See [`crate::ThemeColor`] for
//! the colour vocabulary this type carries.

use openapp_geo::MemoEq;
use openapp_paint::{Color, Paint};
use openapp_signals::MaybeSignal;

use crate::{ColorRole, IntoThemeColor, Theme, ThemeColor};

/// What a style's background may say.
///
/// # Why this is not just a `ThemeColor`
///
/// A background is the one style colour that is not only a colour: it may be a
/// gradient or an image. Those belong to `openapp-paint`, which knows nothing
/// about themes and must not — the paint layer and every raster cache key hold
/// RESOLVED values, because two roles compare equal while unresolved and a
/// theme-keyed cache would otherwise serve one theme's pixels under another
/// (pinned by `conf_style_colour_fields_are_role_capable`).
///
/// So the split is drawn here, on the style side: the [`Color`](Self::Color)
/// arm is role-capable, the [`Paint`](Self::Paint) arm carries everything a
/// theme role could never name. `openapp-paint` never learns the word
/// `ThemeColor`.
///
/// # Why this is not a `Paint` with a role variant
///
/// Same boundary, from the other end: adding a role to [`Paint`] would put an
/// unresolved value inside the type every painter, cache key and shadow raster
/// already takes by value.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Background {
    /// A paint stated outright — a gradient, an image, or a solid fill no
    /// theme role names.
    Paint(Paint),
    /// A colour, which may name a theme [`ColorRole`] and is then resolved
    /// against the theme of the node that PAINTS it.
    Color(ThemeColor),
}

impl Background {
    /// The cascade-reset default: fully transparent.
    pub const TRANSPARENT: Background = Background::Paint(Paint::TRANSPARENT);

    /// This background as a [`Paint`], resolved against `theme` — the theme of
    /// the node being painted, already scoped and already
    /// accessibility-adapted.
    pub fn resolve(&self, theme: &Theme) -> Paint {
        match self {
            Self::Paint(p) => p.clone(),
            Self::Color(c) => Paint::Solid(c.resolve(theme)),
        }
    }

    /// The [`Paint`] this background is, if it needs no theme to say so.
    ///
    /// `Some` for a stated paint and for a literal colour; `None` for anything
    /// that names a role. The one caller is a theme-free path that must not
    /// invent a theme to get a colour (measurement); everything that paints
    /// goes through [`Self::resolve`].
    pub fn literal(&self) -> Option<Paint> {
        match self {
            Self::Paint(p) => Some(p.clone()),
            Self::Color(c) => c.literal().map(Paint::Solid),
        }
    }
}

impl Default for Background {
    fn default() -> Self {
        Self::TRANSPARENT
    }
}

/// Conservative value equality, inherited from [`Paint`].
///
/// `Paint` is `#[non_exhaustive]` and its `Image` variant is not
/// value-comparable, so an exhaustive `==` is impossible; the trailing
/// CONSERVATIVE arm reports MORE inequality (at worst a redundant re-cascade),
/// never a false-equal that would suppress a real change. The
/// [`Color`](Self::Color) arm compares UNRESOLVED, so two equal roles are
/// equal across a theme swap — which is correct here and is exactly why a
/// theme swap must invalidate on the THEME rather than on a style diff (pinned
/// by `behav_theme_swap_repaints`).
impl PartialEq for Background {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Paint(a), Self::Paint(b)) => paint_eq(a, b),
            (Self::Color(a), Self::Color(b)) => a == b,
            // A stated paint and a colour are never reported equal, even when
            // they would resolve alike: see this impl's conservative rule.
            _ => false,
        }
    }
}

impl MemoEq for Background {
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

/// Conservative value comparison for [`Paint`]: [`Paint::value_eq`], where
/// `openapp-paint` decides per variant (a solid or a gradient compares
/// structurally; an image fill is never reported equal).
pub(crate) fn paint_eq(a: &Paint, b: &Paint) -> bool {
    a.value_eq(b)
}

impl From<Paint> for Background {
    fn from(p: Paint) -> Self {
        Self::Paint(p)
    }
}

impl From<ThemeColor> for Background {
    fn from(c: ThemeColor) -> Self {
        Self::Color(c)
    }
}

impl From<Color> for Background {
    fn from(c: Color) -> Self {
        Self::Color(ThemeColor::Literal(c))
    }
}

impl From<ColorRole> for Background {
    fn from(r: ColorRole) -> Self {
        Self::Color(ThemeColor::Role(r))
    }
}

/// What a background builder accepts.
///
/// # One colour door, widened — not a second one
///
/// The colour half of this trait is a SINGLE blanket impl over
/// [`IntoThemeColor`], so every shape that trait admits reaches a background
/// automatically and nothing can reach it any other way. Adding a colour shape
/// to [`IntoThemeColor`] adds it here the same day; there is no second list to
/// keep in step.
///
/// The rows written out below are the ones a colour can never be:
///
/// | input | arm |
/// |---|---|
/// | anything [`IntoThemeColor`] accepts (seven shapes) | [`Background::Color`] |
/// | [`Paint`] | [`Background::Paint`] |
/// | `Signal<Paint>` / `ReadSignal<Paint>` / `MaybeSignal<Paint>` | [`Background::Paint`], reactive |
///
/// A reactive paint goes through [`MaybeSignal::map`], never
/// `MaybeSignal::computed`: a background is read on the LAYOUT path as well as
/// the paint path, and `derived`'s closure arm subscribes even on `peek`,
/// which would re-measure a widget on a paint-only fill change.
///
/// Sealed: the framework owns the accepted source types.
pub trait IntoBackground: background_sealed::Sealed {
    /// This value as a background declaration.
    fn into_background(self) -> MaybeSignal<Background>;
}

mod background_sealed {
    use super::{IntoThemeColor, MaybeSignal, Paint};
    /// The seal of [`super::IntoBackground`]: the colour door's inputs and
    /// the four paint shapes.
    pub trait Sealed {}
    impl<T: IntoThemeColor> Sealed for T {}
    impl Sealed for Paint {}
    impl Sealed for MaybeSignal<Paint> {}
    impl Sealed for openapp_signals::Signal<Paint> {}
    impl Sealed for openapp_signals::ReadSignal<Paint> {}
}

/// The colour door, widened — see the trait docs.
impl<T: IntoThemeColor> IntoBackground for T {
    fn into_background(self) -> MaybeSignal<Background> {
        self.into_theme_color().map(Background::Color)
    }
}

impl IntoBackground for Paint {
    fn into_background(self) -> MaybeSignal<Background> {
        MaybeSignal::value(Background::Paint(self))
    }
}

impl IntoBackground for MaybeSignal<Paint> {
    fn into_background(self) -> MaybeSignal<Background> {
        self.map(Background::Paint)
    }
}

impl IntoBackground for openapp_signals::Signal<Paint> {
    fn into_background(self) -> MaybeSignal<Background> {
        MaybeSignal::signal(self.read_only()).map(Background::Paint)
    }
}

impl IntoBackground for openapp_signals::ReadSignal<Paint> {
    fn into_background(self) -> MaybeSignal<Background> {
        MaybeSignal::signal(self).map(Background::Paint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Color = Color::rgb(0x12, 0xB4, 0x5A);

    #[test]
    fn a_role_valued_background_follows_the_theme_and_a_paint_does_not() {
        let role = Background::Color(ThemeColor::Role(ColorRole::Surface));
        let light = role.resolve(&Theme::light());
        let dark = role.resolve(&Theme::dark());
        match (light.solid_color(), dark.solid_color()) {
            (Some(l), Some(d)) => assert_ne!(
                l, d,
                "a role-valued background must resolve to the READING theme's \
                 surface colour"
            ),
            _ => panic!("a colour background resolves to a solid: {light:?} / {dark:?}"),
        }

        let stated = Background::Paint(Paint::Solid(A));
        let (light, dark) = (
            stated.resolve(&Theme::light()),
            stated.resolve(&Theme::dark()),
        );
        match (light.solid_color(), dark.solid_color()) {
            (Some(l), Some(d)) => {
                assert_eq!((l, d), (A, A), "a stated paint ignores the theme")
            }
            _ => panic!("unexpected: {light:?} / {dark:?}"),
        }
    }

    #[test]
    fn every_declaration_shape_reaches_the_same_resolved_paint() {
        let theme = Theme::light();
        let want: Paint = Paint::Solid(A);
        for (what, got) in [
            ("Paint", Paint::Solid(A).into_background()),
            ("Color", A.into_background()),
            ("ThemeColor", ThemeColor::Literal(A).into_background()),
        ] {
            let resolved = got.peek().resolve(&theme);
            match (resolved.solid_color(), want.solid_color()) {
                (Some(g), Some(w)) => {
                    assert_eq!(g, w, "{what} resolves to the same paint")
                }
                _ => panic!("{what}: {resolved:?} / {want:?}"),
            }
        }
    }

    #[test]
    fn a_stated_paint_and_a_literal_colour_are_not_reported_equal() {
        // Conservative by construction: they RESOLVE alike, and the impl still
        // says "unequal" rather than risk a false-equal across the arms.
        assert_ne!(
            Background::Paint(Paint::Solid(A)),
            Background::Color(ThemeColor::Literal(A))
        );
        assert_eq!(
            Background::Color(ThemeColor::Role(ColorRole::Surface)),
            Background::Color(ThemeColor::Role(ColorRole::Surface)),
            "equality is on the UNRESOLVED value — two equal roles are equal"
        );
    }

    #[test]
    fn the_cascade_reset_default_is_the_transparent_paint() {
        assert_eq!(
            Background::Paint(Paint::TRANSPARENT),
            Background::Paint(Paint::TRANSPARENT)
        );
        assert_eq!(
            Background::TRANSPARENT,
            Background::default(),
            "the cascade-reset default is the transparent paint"
        );
    }

    #[test]
    fn a_role_has_no_literal_and_a_stated_paint_does() {
        assert!(Background::Color(ThemeColor::Role(ColorRole::Surface))
            .literal()
            .is_none());
        assert!(Background::Paint(Paint::TRANSPARENT).literal().is_some());
        assert!(Background::Color(ThemeColor::Literal(A))
            .literal()
            .is_some());
    }

    #[test]
    fn a_signal_valued_declaration_stays_peekable() {
        // The `Computed` arm's `peek` SUBSCRIBES (documented on `MaybeSignal`),
        // and a background is read on the layout path — so no declaration may
        // land there. See `MaybeSignal::map`.
        openapp_signals::SignalScope::new().run(|| {
            let s = openapp_signals::Signal::new(Paint::Solid(A));
            assert!(
                !s.into_background().is_computed(),
                "a signal-valued background must be a projection, not a closure"
            );
        });
    }
}
