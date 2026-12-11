//! A colour VALUE that can name a theme ROLE instead of a literal.
//!
//! At build time no theme exists, so an app that wants "muted ink" has had two
//! answers, both bad: thread a theme signal through its own widget tree, or
//! write a constant — which then ignores the theme, every [`with_theme`] scope,
//! and the accessibility adaptation. That last one is the real cost:
//! colour adaptation runs on the THEME
//! ([`Theme::adapted_for_accessibility`](crate::Theme::adapted_for_accessibility)),
//! and every scope resolves against the already-adapted theme — so a ROLE is
//! adapted for free, where an app's literal never is.
//!
//! [`ThemeColor`] is the third answer: a value that is either a literal or a
//! role, resolved against the painting node's theme at the ONE door its field
//! kind offers (for inherited ink that is
//! [`ComputedStyle::ink`](crate::ComputedStyle::ink)). Everything upstream of
//! that door — the cascade, the style resolver, `MemoEq` — carries it
//! UNRESOLVED, which is what lets a role set outside a `with_theme` scope
//! resolve against the inner one.
//!
//! # What this type deliberately cannot express
//!
//! There is no `Derived` variant: no "the primary, darkened 20%". A derived
//! look is computed at paint from a RESOLVED value, in a pack or a closure
//! that has the theme — which is where [`seek_contrast`](crate::seek_contrast)
//! and the stock packs already do it. If a wash could wrap a role, equality,
//! the style memo and every paint-cache key would have to reason about an
//! expression tree, and "compare unresolved" would stop being decidable.
//!
//! [`with_theme`]: crate::ThemeSpec

use openapp_paint::Color;
use openapp_signals::MaybeSignal;

use crate::Theme;

// `ColorRole` / `GroundRole` are generated from the role lines of the
// `theme_tokens!` table (`theme_tokens.rs`): a role is ONE line there — its
// field, its variant, its ground and ink — so the enum, the array and the
// matches cannot drift from `Theme`.
pub use crate::theme_tokens::{ColorRole, GroundRole};

impl GroundRole {
    /// This ground's colour in `theme`.
    pub fn resolve(self, theme: &Theme) -> Color {
        self.role().resolve(theme)
    }
}

impl From<GroundRole> for ColorRole {
    fn from(ground: GroundRole) -> Self {
        ground.role()
    }
}

/// An app-defined colour key, with a stock-role fallback for independent theme scopes.
/// Declare each key once as a constant; install its colour through [`Theme::with_role`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AppColorRole {
    name: &'static str,
    fallback: ColorRole,
}
impl AppColorRole {
    /// Declare a namespaced key and the stock role an unbranded scope uses.
    pub const fn new(name: &'static str, fallback: ColorRole) -> Self {
        Self { name, fallback }
    }
    /// The stable app-chosen key.
    pub const fn name(self) -> &'static str {
        self.name
    }
    /// Resolve in this node's theme, never in a process-global app palette.
    pub fn resolve(self, theme: &Theme) -> Color {
        theme
            .app_role(self)
            .unwrap_or_else(|| self.fallback.resolve(theme))
    }
}

/// A colour a style can carry: a literal, or a [`ColorRole`] that resolves
/// against the painting node's theme.
///
/// **Equality is on the UNRESOLVED value**, and that is deliberate: two roles
/// are equal because they name the same thing, not because they currently look
/// the same. It is also the reason no cache may key on this type — two roles
/// that resolve differently under two themes compare equal here, so a cache
/// keyed on a `ThemeColor` would serve one theme's pixels under another. Keys
/// hold the RESOLVED colour; see
/// `conf_3::conf_style_colour_fields_are_role_capable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ThemeColor {
    /// An exact colour, whatever the theme. What every literal call site means,
    /// and what the cascade root is seeded with.
    Literal(Color),
    /// A theme role, resolved at paint.
    Role(ColorRole),
    /// An app-defined role, resolved in the painting node's theme.
    App(AppColorRole),
    /// An app role at a fraction of its own opacity.
    AppAlpha(AppColorRole, u8),
    /// A theme role at reduced opacity — the wash idiom (a 12%-alpha primary
    /// as a selection band) without a `Derived` variant.
    ///
    /// The factor SCALES the role's own alpha rather than replacing it: `255`
    /// leaves the role untouched, `0` is fully transparent, and a role the
    /// theme already made semi-transparent cannot be turned MORE opaque by a
    /// wash. Replacing would do exactly that, and silently: a 12% wash over a
    /// role sitting at 40% alpha would come out at 12% of OPAQUE — three times
    /// heavier than the thing it is washing — and the bug would only show in
    /// the one theme that made the role translucent.
    RoleAlpha(ColorRole, u8),
}

impl ThemeColor {
    /// Fully transparent — "no colour here at all".
    ///
    /// The resting value of [`crate::Style::wash`]: a surface in no pointer
    /// state carries this, and the one painter that reads a wash skips its op
    /// when the resolved alpha is zero.
    pub const TRANSPARENT: ThemeColor = ThemeColor::Literal(crate::palette::NEUTRAL_TRANSPARENT);

    /// This colour in `theme`.
    pub fn resolve(self, theme: &Theme) -> Color {
        match self {
            Self::Literal(c) => c,
            Self::Role(role) => role.resolve(theme),
            Self::App(role) => role.resolve(theme),
            Self::AppAlpha(role, factor) => {
                let base = role.resolve(theme);
                base.with_alpha(scale_alpha(base.a(), factor))
            }
            Self::RoleAlpha(role, factor) => {
                let base = role.resolve(theme);
                base.with_alpha(scale_alpha(base.a(), factor))
            }
        }
    }

    /// Scale this declaration's opacity without resolving its role early.
    pub fn with_opacity(self, factor: u8) -> Self {
        match self {
            Self::Literal(c) => Self::Literal(c.with_alpha(scale_alpha(c.a(), factor))),
            Self::Role(role) => Self::RoleAlpha(role, factor),
            Self::App(role) => Self::AppAlpha(role, factor),
            Self::RoleAlpha(role, alpha) => Self::RoleAlpha(role, scale_alpha(alpha, factor)),
            Self::AppAlpha(role, alpha) => Self::AppAlpha(role, scale_alpha(alpha, factor)),
        }
    }

    /// The literal this carries, or `None` for a role. For the few places that
    /// must know whether a value follows the theme at all (a diagnostic, a
    /// golden's explanation) — never as a way to resolve without a theme.
    pub fn literal(self) -> Option<Color> {
        match self {
            Self::Literal(c) => Some(c),
            Self::Role(_) | Self::App(_) | Self::AppAlpha(..) | Self::RoleAlpha(..) => None,
        }
    }

    /// Whether this colour is transparent under EVERY theme — answerable
    /// without one: a literal of alpha 0, or a role washed to 0.
    ///
    /// For theme-free damage arithmetic, which must answer conservatively: a
    /// colour that is not provably transparent is assumed to ink. That keeps a
    /// literal exact (no damage for a transparent literal shadow) and over-reports
    /// only for a role — widening damage, never
    /// clipping.
    pub fn is_provably_transparent(self) -> bool {
        match self {
            Self::Literal(c) => c.a() == 0,
            Self::RoleAlpha(_, factor) | Self::AppAlpha(_, factor) => factor == 0,
            Self::Role(_) | Self::App(_) => false,
        }
    }
}

/// `alpha` scaled by `factor`, both `0..=255`, with both endpoints exact:
/// a factor of `255` returns `alpha` unchanged and `0` returns `0`.
fn scale_alpha(alpha: u8, factor: u8) -> u8 {
    ((u16::from(alpha) * u16::from(factor) + 127) / 255) as u8
}

impl Default for ThemeColor {
    /// Transparent — the same default a bare [`Color`] field carries, named
    /// through the palette rather than restated as a literal.
    fn default() -> Self {
        Self::TRANSPARENT
    }
}

impl From<Color> for ThemeColor {
    fn from(c: Color) -> Self {
        Self::Literal(c)
    }
}

impl From<ColorRole> for ThemeColor {
    fn from(role: ColorRole) -> Self {
        Self::Role(role)
    }
}

impl From<AppColorRole> for ThemeColor {
    fn from(role: AppColorRole) -> Self {
        Self::App(role)
    }
}
impl IntoThemeColor for AppColorRole {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        ThemeColor::App(self).into_theme_color()
    }
}

/// **The colour-declaration door** — what every colour-typed builder accepts.
///
/// `impl Into<MaybeSignal<ThemeColor>>` cannot express this: `MaybeSignal`
/// lives in `openapp-signals` and `Color` in `openapp-paint`, so an
/// `impl From<Color> for MaybeSignal<ThemeColor>` is refused by the orphan
/// rule (no local type ahead of the uncovered parameter). A local trait is the
/// one shape that keeps every existing call site compiling — a literal, a
/// role, a bound `Signal<Color>` — while the field itself becomes
/// `MaybeSignal<ThemeColor>`.
///
/// # The seven accepted inputs
///
/// | Write | Means |
/// |---|---|
/// | `.color(Color::rgb(0x33, 0x33, 0x33))` | that exact colour, in every theme |
/// | `.color(ColorRole::OnBackgroundMuted)` | the theme's muted ink, re-resolved on every theme change |
/// | `.color(ThemeColor::RoleAlpha(ColorRole::Primary, 0x20))` | the primary at 12% of its own opacity |
/// | `.color(my_color_signal)` | a bound `Signal<Color>`, repainting when it is written |
/// | `.color(maybe_color)` | a `MaybeSignal<Color>` a caller passed through |
/// | `.color(my_theme_color_signal)` | a `Signal<ThemeColor>` — an app swapping a ROLE at runtime |
/// | `.color(maybe_theme_color)` | a `MaybeSignal<ThemeColor>` forwarded verbatim |
///
/// That all seven reach a real builder is pinned by
/// `conf_3::conf_style_colour_fields_are_role_capable`, which compiles one call
/// per row rather than trusting this table.
///
/// Sealed: the seven inputs above plus [`AppColorRole`] are the whole set.
pub trait IntoThemeColor: theme_color_sealed::Sealed {
    /// This value as a colour declaration.
    fn into_theme_color(self) -> MaybeSignal<ThemeColor>;
}

mod theme_color_sealed {
    use super::{AppColorRole, Color, ColorRole, MaybeSignal, ThemeColor};
    /// The seal of [`super::IntoThemeColor`].
    pub trait Sealed {}
    impl Sealed for Color {}
    impl Sealed for ColorRole {}
    impl Sealed for AppColorRole {}
    impl Sealed for ThemeColor {}
    impl Sealed for openapp_signals::Signal<Color> {}
    impl Sealed for MaybeSignal<Color> {}
    impl Sealed for openapp_signals::Signal<ThemeColor> {}
    impl Sealed for MaybeSignal<ThemeColor> {}
    impl Sealed for openapp_signals::ReadSignal<Color> {}
    impl Sealed for openapp_signals::ReadSignal<ThemeColor> {}
}

/// `.color(some_literal)` — every existing literal call site, unchanged.
impl IntoThemeColor for Color {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::value(ThemeColor::Literal(self))
    }
}

/// `.color(ColorRole::OnBackgroundMuted)` — a colour ROLE as a declaration.
impl IntoThemeColor for ColorRole {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::value(ThemeColor::Role(self))
    }
}

impl IntoThemeColor for ThemeColor {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::value(self)
    }
}

/// `.color(a_signal_of_colour)` — a bound `Signal<Color>` stays a legal colour
/// declaration and keeps its repaint edge. The signal is still the
/// subscription; only the wrapping is new. Four existing load-bearing pins depend on
/// this compiling (`behav_31`'s progressbar and text colour-signal repaint
/// edges, `behav_32`'s reactive-parity Divider, the styleable roster's
/// `PaintSignal` declaration).
impl IntoThemeColor for openapp_signals::Signal<Color> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::signal(self.read_only()).map(ThemeColor::Literal)
    }
}

/// `.color(a_read_signal)` — a `derived` output or a widget's `*_signal()`
/// getter, the way the font-size and background declarations take one.
impl IntoThemeColor for openapp_signals::ReadSignal<Color> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::signal(self).map(ThemeColor::Literal)
    }
}

impl IntoThemeColor for openapp_signals::ReadSignal<ThemeColor> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::signal(self)
    }
}

impl IntoThemeColor for MaybeSignal<Color> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        self.map(ThemeColor::Literal)
    }
}

impl IntoThemeColor for openapp_signals::Signal<ThemeColor> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        MaybeSignal::signal(self.read_only())
    }
}

impl IntoThemeColor for MaybeSignal<ThemeColor> {
    fn into_theme_color(self) -> MaybeSignal<ThemeColor> {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_resolves_to_its_theme_field_and_follows_a_theme_change() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_eq!(
            ColorRole::OnBackground.resolve(&light),
            light.on_background,
            "a role IS the theme field it names"
        );
        assert_ne!(
            ThemeColor::Role(ColorRole::OnBackground).resolve(&light),
            ThemeColor::Role(ColorRole::OnBackground).resolve(&dark),
            "the SAME role resolves differently under two themes — which is \
             the whole point, and the reason no cache may key on the \
             unresolved value"
        );
    }

    #[test]
    fn a_literal_ignores_the_theme() {
        let c = Color::rgb(0x12, 0x34, 0x56);
        assert_eq!(ThemeColor::Literal(c).resolve(&Theme::light()), c);
        assert_eq!(ThemeColor::Literal(c).resolve(&Theme::dark()), c);
    }

    #[test]
    fn role_alpha_keeps_the_role_hue_and_scales_its_alpha() {
        let theme = Theme::light();
        let washed = ThemeColor::RoleAlpha(ColorRole::Primary, 0x1F).resolve(&theme);
        assert_eq!(
            (washed.r(), washed.g(), washed.b()),
            (theme.primary.r(), theme.primary.g(), theme.primary.b()),
            "the hue is the role's"
        );
        assert_eq!(
            washed.a(),
            scale_alpha(theme.primary.a(), 0x1F),
            "the factor scales the ROLE's alpha"
        );
    }

    /// The reason the factor scales instead of replacing: a role the theme
    /// made translucent must not come back MORE opaque than it started.
    #[test]
    fn a_wash_never_makes_a_translucent_role_more_opaque() {
        let mut theme = Theme::light();
        theme.primary = theme.primary.with_alpha(0x40);

        let washed = ThemeColor::RoleAlpha(ColorRole::Primary, 0x1F).resolve(&theme);
        assert!(
            washed.a() <= 0x40,
            "a wash over a 25%-alpha role resolved to alpha {:#04x}, ABOVE the \
             role's own {:#04x} — the factor replaced the alpha instead of \
             scaling it, which makes the wash heavier than the thing it washes",
            washed.a(),
            0x40
        );
        assert_eq!(washed.a(), scale_alpha(0x40, 0x1F));
    }

    #[test]
    fn scale_alpha_is_exact_at_both_endpoints() {
        for alpha in [0u8, 1, 0x40, 0x80, 0xFE, 0xFF] {
            assert_eq!(scale_alpha(alpha, 0xFF), alpha, "a full factor is a no-op");
            assert_eq!(scale_alpha(alpha, 0), 0, "a zero factor is transparent");
        }
        assert_eq!(
            scale_alpha(0xFF, 0x80),
            0x80,
            "a half factor of opaque is the factor"
        );
    }

    #[test]
    fn equality_is_on_the_unresolved_value() {
        // Two roles are equal because they name the same thing — NOT because
        // they currently look the same, and not unequal because they do.
        assert_eq!(
            ThemeColor::Role(ColorRole::Primary),
            ThemeColor::Role(ColorRole::Primary)
        );
        assert_ne!(
            ThemeColor::Role(ColorRole::Primary),
            ThemeColor::Literal(Theme::light().primary),
            "a role is not its current value — a memo that treated them as \
             equal would skip the repaint a theme change owes"
        );

        // The wash factor is part of the value. Two washes of the same role at
        // different strengths are DIFFERENT declarations: a memo that compared
        // only the role would skip the repaint when an app animates a
        // selection band's weight.
        assert_ne!(
            ThemeColor::RoleAlpha(ColorRole::Primary, 0x20),
            ThemeColor::RoleAlpha(ColorRole::Primary, 0x40),
            "same role, different wash — not equal"
        );
        assert_eq!(
            ThemeColor::RoleAlpha(ColorRole::Primary, 0x20),
            ThemeColor::RoleAlpha(ColorRole::Primary, 0x20)
        );
        assert_ne!(
            ThemeColor::RoleAlpha(ColorRole::Primary, 0xFF),
            ThemeColor::Role(ColorRole::Primary),
            "a full-strength wash RESOLVES like the bare role, but it is not \
             the same declaration — equality is on the unresolved value"
        );
    }

    /// Every declaration shape a colour builder accepts arrives as the same
    /// kind of value and resolves to the same thing — so widening the door
    /// cannot quietly change what a call site means.
    #[test]
    fn every_declaration_shape_reaches_the_same_resolved_colour() {
        openapp_signals::SignalScope::new().run(|| {
            let theme = Theme::light();
            let lit = Color::rgb(0x0A, 0x0B, 0x0C);

            assert_eq!(lit.into_theme_color().get().resolve(&theme), lit);
            assert_eq!(
                ColorRole::OnBackgroundMuted
                    .into_theme_color()
                    .get()
                    .resolve(&theme),
                theme.on_background_muted,
                "a role names the theme field"
            );
            assert_eq!(
                ThemeColor::RoleAlpha(ColorRole::Primary, 0x40)
                    .into_theme_color()
                    .get()
                    .resolve(&theme)
                    .a(),
                scale_alpha(theme.primary.a(), 0x40)
            );

            // A bound `Signal<Color>` keeps its identity as a declaration AND
            // its reactivity: writing the signal changes what the declaration
            // resolves to, with no rebuild.
            let sig = openapp_signals::Signal::new(lit);
            let declared = sig.clone().into_theme_color();
            assert_eq!(declared.get().resolve(&theme), lit);
            let next = Color::rgb(0x99, 0x88, 0x77);
            sig.set(next);
            // NO flush: a `Signal<Color>` reaches the field through
            // `MaybeSignal::map`, which reads the ORIGINAL cell on both
            // halves — so there is no projection node to lag behind, and the
            // new value is visible immediately.
            assert_eq!(
                declared.get().resolve(&theme),
                next,
                "a signal-valued colour declaration still follows its signal"
            );

            // And a `Signal<ThemeColor>` — a role that an app swaps at runtime.
            let role_sig = openapp_signals::Signal::new(ThemeColor::Role(ColorRole::Error));
            let declared = role_sig.clone().into_theme_color();
            assert_eq!(declared.get().resolve(&theme), theme.error);
            role_sig.set(ThemeColor::Role(ColorRole::Success));
            assert_eq!(declared.get().resolve(&theme), theme.success);
        });
    }

    /// A signal-valued colour declaration must land in a PEEKABLE arm.
    ///
    /// `MaybeSignal::computed` cannot offer a non-subscribing read — it runs
    /// the closure, and the inner `.get()` subscribes the current scope (its
    /// own rustdoc says so). Colour is read on the LAYOUT path as well as the
    /// paint one, and there it must be PEEKED: it is a paint-only property, so
    /// a colour write must never schedule a re-measure.
    ///
    /// Wrapping a `Signal<Color>` in `MaybeSignal::computed` did exactly that
    /// and made seven widgets re-measure on a colour write
    /// (`behav_46::behav_declared_paint_only_never_relayouts`). Routing it
    /// through a real `derived` signal restores the peek. This arm keeps the
    /// shape from silently regressing to a closure.
    #[test]
    fn a_signal_valued_declaration_stays_peekable() {
        openapp_signals::SignalScope::new().run(|| {
            let sig = openapp_signals::Signal::new(Color::rgb(1, 2, 3));
            for (label, declared) in [
                ("Signal<Color>", sig.clone().into_theme_color()),
                (
                    "MaybeSignal::signal(Color)",
                    MaybeSignal::signal(sig.read_only()).into_theme_color(),
                ),
                (
                    "MaybeSignal::value(Color)",
                    MaybeSignal::value(Color::rgb(4, 5, 6)).into_theme_color(),
                ),
            ] {
                assert!(
                    !declared.is_computed(),
                    "a {label} colour declaration landed in the `Computed` \
                     arm, which cannot be peeked — every layout read of the \
                     ink would subscribe, and a paint-only colour write would \
                     schedule a re-measure. Use `MaybeSignal::map`, whose \
                     `peek` half reads the source without subscribing."
                );
            }

            // Still reactive, and still the same value: peekable is not the
            // same as frozen.
            let declared = sig.clone().into_theme_color();
            assert_eq!(
                declared.peek().resolve(&Theme::light()),
                Color::rgb(1, 2, 3)
            );
            sig.set(Color::rgb(9, 9, 9));
            assert_eq!(
                declared.get().resolve(&Theme::light()),
                Color::rgb(9, 9, 9),
                "no flush needed — `map` reads the original cell"
            );
            assert_eq!(
                declared.peek().resolve(&Theme::light()),
                Color::rgb(9, 9, 9),
                "and the PEEK sees it too — peekable is the whole point"
            );
        });
    }

    #[test]
    fn a_literal_converts_so_every_existing_call_site_keeps_compiling() {
        let c = Color::rgb(1, 2, 3);
        assert_eq!(ThemeColor::from(c), ThemeColor::Literal(c));
        assert_eq!(
            ThemeColor::from(ColorRole::Error),
            ThemeColor::Role(ColorRole::Error)
        );
    }
}

#[cfg(test)]
mod role_roster_tests {
    use super::*;

    /// Every ground's ink is a REAL role of the theme, and no ground is its own
    /// ink — the property that makes `wash(theme, ground, ..)` meaningful.
    #[test]
    fn every_ground_has_a_distinct_ink() {
        for &ground in GroundRole::all() {
            assert_ne!(
                ground.role(),
                ground.ink(),
                "{ground:?}: a ground cannot be its own ink"
            );
            assert!(
                ColorRole::all().contains(&ground.ink()),
                "{ground:?}: its ink is not a role of the theme"
            );
        }
    }

    /// The page / brand split of every ground — the totality witness for
    /// `tests/misc_2/conf_stock_theme_role_contrast.rs`, whose `brand_grounds`
    /// takes every ground of [`GroundRole::all`] except the two PAGE grounds.
    /// `GroundRole` is `#[non_exhaustive]`, so that integration test cannot
    /// match it exhaustively; this match can. A NEW ground is a compile error
    /// here: classify it, and if it is a page ground, exclude it in that test.
    #[test]
    fn only_background_and_surface_are_page_grounds() {
        let page: Vec<GroundRole> = GroundRole::all()
            .iter()
            .copied()
            .filter(|ground| match ground {
                GroundRole::Background | GroundRole::Surface => true,
                GroundRole::Primary
                | GroundRole::Secondary
                | GroundRole::Error
                | GroundRole::Success
                | GroundRole::Warning
                | GroundRole::Info
                | GroundRole::Selection => false,
            })
            .collect();
        assert_eq!(page, [GroundRole::Background, GroundRole::Surface]);
    }
}
