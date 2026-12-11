//! [`ThemeSpec`] — the ergonomic builder for a custom [`Theme`].
//!
//! Set semantic color roles + the token ramps (type / spacing / radius /
//! elevation), then [`ThemeSpec::resolve`] once into a [`Theme`].
//!
//! # CARD B1 — a `Theme` is TOKENS ONLY
//!
//! Since the sub-theme dissolution, a [`Theme`] carries no per-widget-kind
//! palette structs and no resolved button set — every widget's default
//! appearance is a pure function of the tokens, resolved on read by
//! [`crate::defaults`]. So [`ThemeSpec::resolve`] is a pure token copy (roles +
//! ramps + the authoritative mode bit); there is no per-variant override surface
//! left to thread, because recoloring one button variant is now a per-instance
//! [`crate::Styleable`] slot / part override, and recoloring ALL of a variant is
//! a token move (e.g. `with_primary` recolors every Primary button, since the
//! Primary fill derives from the `primary` role).

use openapp_paint::Color;

use crate::palette;
use crate::theme::Theme;

/// Builder for a custom [`Theme`] (CARD B1 — tokens only).
///
/// Set semantic roles + token ramps, then [`ThemeSpec::resolve`] once into a
/// [`Theme`]. A custom `primary` role flows to every derived Primary button fill
/// (and the cascaded accent) by construction.
///
/// # Example
///
/// ```
/// use openapp_style::{ThemeSpec, Theme};
/// use openapp_paint::Color;
///
/// // Recolor the brand accent: a custom primary role flows to every Primary
/// // button (its fill derives from the `primary` role, resolved on read).
/// let theme: Theme = ThemeSpec::light()
///     .with_primary(Color::rgb(0x00, 0xFF, 0x00))
///     .resolve();
/// assert_eq!(theme.primary, Color::rgb(0x00, 0xFF, 0x00));
/// ```
///
/// # `PartialEq`
///
/// `ThemeSpec` derives `PartialEq` so a `with_theme` scope's resolve effect can
/// dedup a value-equal `signal.set(same_spec)` payload write BY VALUE (mirroring
/// `Runtime::subscribe_theme`'s theme dedup) — the discipline that keeps a no-op
/// payload write from re-resolving + re-dirtying the subtree. It rides `Theme`'s
/// existing `PartialEq`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSpec {
    // ── Roles + token ramps (the source of truth; default to a base theme) ──
    /// The base roles + token ramps (default = [`Theme::light`] /
    /// [`Theme::dark`] per the `is_dark` selector). The setters mutate these in
    /// place; [`ThemeSpec::resolve`] copies them onto the resolved [`Theme`].
    pub(crate) roles: Theme,
    /// The authoritative light/dark mode of the resolved theme. Set by
    /// [`ThemeSpec::light`] / [`ThemeSpec::dark`] / [`ThemeSpec::with_dark`].
    pub(crate) is_dark: bool,
    /// The brand fill (`primary` / `on_primary`) was set, so an
    /// UNSET selection pair is derived from it on [`ThemeSpec::resolve`].
    pub(crate) derive_selection: bool,
    /// `selection` was set explicitly (it is then never derived).
    pub(crate) selection_set: bool,
    /// `on_selection` was set explicitly (it is then never derived).
    pub(crate) on_selection_set: bool,
}

/// A finding [`ThemeSpec::diagnostics`] reports about the theme it resolves —
/// a bar a derivation had to give up. The theme still resolves; the diagnostic
/// says what it could not deliver.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ThemeDiagnostic {
    /// The resolved selection fill falls short of the 3:1 graphic bar on the
    /// background and / or the surface: the PAIR won (its
    /// label clears 4.5:1 rendered). Reported for a derived fill when no colour between
    /// `primary` and `on_background` clears both bars, and for a declared or
    /// stock fill that misses the graphic bar (the stock dark surface).
    #[non_exhaustive]
    SelectionGraphicBarUnmet {
        /// The resolved selection fill.
        fill: Color,
        /// Its ratio against `background`.
        vs_background: f64,
        /// Its ratio against `surface`.
        vs_surface: f64,
    },
}

// Field-wise `MemoEq` (the total equality `openapp_signals::derived` memoizes
// on): `Theme` carries `f32` type scales, so `==` is irreflexive the moment one
// is `NaN`. Written here rather than in `memo_eq_impls.rs` because the fields
// are private to this module; the exhaustive destructuring makes a new
// `ThemeSpec` field a compile error instead of a silently dropped comparison.
openapp_geo::memo_eq_fields!(ThemeSpec {
    roles,
    is_dark,
    derive_selection,
    selection_set,
    on_selection_set
});

impl ThemeSpec {
    /// Override an app role in this independent theme scope.
    pub fn with_role(mut self, role: crate::AppColorRole, colour: Color) -> Self {
        self.roles = self.roles.with_role(role, colour);
        self
    }

    /// Start from the default LIGHT roles (`Theme::light()`), no overrides.
    ///
    /// A `ThemeSpec::light()` with no further calls MUST [`ThemeSpec::resolve`] to
    /// a `Theme` byte-equal to `Theme::light()` (byte-identical inheritance:
    /// the no-override path is exactly the resolver call
    /// `Theme::light/dark` already make).
    pub fn light() -> Self {
        Self::from_roles(Theme::light(), false)
    }

    /// Start from the default DARK roles (`Theme::dark()`), no overrides.
    pub fn dark() -> Self {
        Self::from_roles(Theme::dark(), true)
    }

    /// Chrome-band spec from ONE backdrop color (the
    /// `with_theme(ThemeSpec::for_surface(HEADER_BG), header)` call-site).
    ///
    /// The light-vs-dark family is chosen HERE, at BUILD time, by the band
    /// color's most readable ink ([`Color::pole`]; white ⇒ dark family)
    /// — never at paint time (the family choice
    /// lives on the resolver/build side, so a control reads ONE already-resolved
    /// value with no paint-time branch). A dark backdrop therefore seeds the
    /// DARK role family (derived dark button washes, white default text); a
    /// light backdrop the LIGHT family.
    ///
    /// Conservative: it seeds `background` + `surface` (both = `bg`) +
    /// `on_background` (a contrasting white/black for readable band text) + the
    /// authoritative `is_dark` mode; everything else derives normally from the
    /// chosen base family. The accent roles (`primary` / `error`) keep the
    /// family defaults — customize further with [`Self::with_primary`] etc.
    pub fn for_surface(bg: Color) -> Self {
        let is_dark = bg.pole() == crate::palette::theme_token::NEUTRAL_SURFACE_WHITE;
        let base = if is_dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        // Readable default text on the band: white on a dark backdrop, black on
        // a light one.
        let on_background = if is_dark {
            palette::NEUTRAL_SURFACE_WHITE
        } else {
            palette::NEUTRAL_TEXT_BLACK
        };
        Self::from_roles(base, is_dark)
            .with_background(bg)
            .with_surface(bg)
            .with_on_background(on_background)
    }

    /// Build a spec from an explicit base `Theme` + its authoritative mode.
    ///
    /// The base `Theme` supplies every role + token ramp; `is_dark` is the
    /// authoritative light/dark mode stamped on the resolved theme. The setters
    /// then mutate the roles / ramps on top.
    pub fn from_roles(roles: Theme, is_dark: bool) -> Self {
        Self {
            roles,
            is_dark,
            derive_selection: false,
            selection_set: false,
            on_selection_set: false,
        }
    }

    /// Resolve the spec into a [`Theme`] (the terminal).
    ///
    /// CARD B1: a `Theme` is TOKENS ONLY, so this is a pure token copy — the
    /// roles + ramps set on the spec, stamped with the authoritative `is_dark`
    /// mode bit (which `Theme::is_dark()` reads and every default pack keys the
    /// light/dark constants off). Per-widget appearance is resolved on read from
    /// these tokens by [`crate::defaults`]; there is no per-widget palette source
    /// to fold in here.
    ///
    /// **Selection.** When the brand fill (`primary` /
    /// `on_primary`) was set and the selection pair was not, the pair is
    /// DERIVED: `on_selection` = `on_primary`, and `selection` = the smallest
    /// step of `primary` toward `on_background` that clears 3:1 on the
    /// background and the surface while the pair keeps
    /// [`crate::contrast::selection_pair_nominal_target`] (the nominal ratio
    /// whose RENDERED, antialiased label clears 4.5:1). When no such colour exists the pair
    /// wins and [`Self::diagnostics`] reports the graphic bar it gave up. An
    /// explicitly set `selection` / `on_selection` is kept.
    pub fn resolve(self) -> Theme {
        let derived = self.derived_selection();
        let mut theme = self.roles;
        // Authoritative mode bit (D8a): the resolved theme's mode is THIS spec's
        // `is_dark` selector, even when `with_dark` set a selector that differs
        // from the base `roles` theme's own mode.
        theme.is_dark = self.is_dark;
        if let Some(fill) = derived {
            if !self.selection_set {
                theme.selection = fill;
            }
            if !self.on_selection_set {
                theme.on_selection = theme.on_primary;
            }
        }
        theme
    }

    /// What the theme this spec resolves does not deliver — a selection fill
    /// short of the 3:1 graphic bar on its background or surface, because the
    /// pair won (a brand `primary` with no fill that clears both selection
    /// bars, a declared fill, or the stock dark surface under the stock fill).
    pub fn diagnostics(&self) -> Vec<ThemeDiagnostic> {
        let theme = self.clone().resolve();
        let fill = theme.selection;
        let vs_background = (fill).contrast_against(theme.background);
        let vs_surface = (fill).contrast_against(theme.surface);
        let bar = crate::contrast::SELECTION_GRAPHIC_TARGET;
        if vs_background >= bar && vs_surface >= bar {
            return Vec::new();
        }
        vec![ThemeDiagnostic::SelectionGraphicBarUnmet {
            fill,
            vs_background,
            vs_surface,
        }]
    }

    /// The selection fill derived from the brand fill, or `None` when the brand
    /// fill was not set (the base theme's pair stands).
    fn derived_selection(&self) -> Option<Color> {
        if !self.derive_selection {
            return None;
        }
        let ink = if self.on_selection_set {
            self.roles.on_selection
        } else {
            self.roles.on_primary
        };
        Some(self.roles.derived_selection(ink))
    }
}

/// Lift an already-resolved [`Theme`] into a [`ThemeSpec`] —
/// `from_roles(t, t.is_dark)`.
///
/// The theme's own authoritative mode bit ([`Theme::is_dark`]) becomes the
/// spec's `is_dark` selector, so `ThemeSpec::from(theme).resolve()` round-trips
/// the mode. This is how a `with_theme(Theme::dark().into(), panel)` call-site
/// re-roots a subtree on a whole ready-made `Theme`.
impl From<Theme> for ThemeSpec {
    fn from(t: Theme) -> Self {
        let is_dark = t.is_dark;
        Self::from_roles(t, is_dark)
    }
}
