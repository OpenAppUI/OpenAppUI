//! Typed styling system: [`Style`], [`ComputedStyle`], the [`cascade()`]
//! resolver, and [`Theme`] (with [`Theme::light`] / [`Theme::dark`]
//! constructors and per-widget-kind sub-themes).
//!
//! # Cascade model
//!
//! Style fields split into two categories:
//!
//! - **Inherited** — `color`, `font_family`, `font_size`, `font_weight`,
//!   `font_style`, `text_align`, `line_height`, `letter_spacing`,
//!   `word_spacing`, `text_decoration`, `text_transform`. These
//!   cascade from parent to child unless the child sets them explicitly.
//! - **Reset** — `background`, `padding`, `border`, `corner_radius`,
//!   `shadow`, `opacity`. These do **not** inherit; a
//!   child without an explicit value gets the per-widget reset default
//!   ([`openapp_paint::Paint::TRANSPARENT`] for `background`,
//!   [`openapp_geo::Insets::default`] for box-model insets,
//!   [`Border::NONE`] for `border`, etc.).
//!
//! Box-sizing (`width` / `height` / `min` / `max` / `margin`) is **not** a
//! `Style` field — it lives on the layout-native `Widget::layout_style()`
//! contribution (`openapp_widget::LayoutStyle`), the single home the Taffy
//! reconciler reads. `Style` is purely the visual + text-cascade overlay.
//!
//! See [`cascade()`] for the canonical resolver and
//! [`apply_pseudo_states`] for the additive `:hover` / `:focus` /
//! `:active` / `:disabled` overlay.
//!
//! # Field-tag classification
//!
//! Every [`Style`] field is tagged [`FieldTag::LayoutAffecting`] or
//! [`FieldTag::PaintOnly`] in [`field_tag::classify`]. This is a
//! **compile-time exhaustiveness invariant**, not a runtime gate: adding a
//! new `Style` field without a corresponding [`StyleField`] variant +
//! [`field_tag::classify`] arm fails the build via the exhaustive `match`
//! — see `tests/field_tag_exhaustive.rs`. The live dirty-bit path in
//! `openapp-widget` does NOT consult this table; it derives the
//! tag from the lifecycle method that read the signal. See
//! the `field_tag` module docs for the runtime mechanism.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use accessibility::{AccessibilityBackend, AccessibilityPreferences, DefaultBackend};
pub use background::{Background, IntoBackground};
pub use border::{Border, BorderStyle, ResolvedBorder};
pub use cascade::{
    apply_pseudo_states, cascade, cascade_inherited, cascade_with_accessibility, PseudoStates,
};
pub use computed::ComputedStyle;
/// CARD B1 — the token-driven **default packs** every widget's stock appearance
/// resolves to (`defaults::button_slots` / `text_field_slots` / `dialog` /
/// `code_area` / `rich_doc_area` / `menu_row` / `menu_separator` / `menu_panel`)
/// plus the style-local [`ButtonVariantKind`] discriminator. The per-widget-kind
/// sub-theme structs the packs replace are gone; `Theme` carries tokens only.
pub use defaults::{ButtonVariant, ButtonVariantKind, ControlSize};
pub use dimension::{Dimension, Pct};
pub use error::StyleError;
pub use field_tag::{classify, FieldTag, StyleField};
pub use lengths::{FontSize, IntoFontSize, IntoRadius, IntoSpacingInsets, SpacingInsets, TypeStep};
pub use openapp_paint::{BackdropMaterial, CompositionIsolation};
pub use outline::{Outline, ResolvedOutline};
/// `with_theme` C1 — the cached, fully-resolved per-scope theme
/// ([`ScopedTheme`]) a `with_theme` scope installs on both cascade channels
/// for its subtree. Deliberately NOT `PartialEq` (`ComputedStyle` is
/// non-`PartialEq`); the scope dedups on the `PartialEq` [`ThemeSpec`] payload
/// instead ([AMEND-3]).
pub use scoped_theme::ScopedTheme;
pub use shadow_style::{IntoShadowStyle, ShadowStyle};
pub use style::{
    CursorIcon, FontStyle, FontWeight, Style, TextAlign, TextDecoration, TextTransform,
    SYSTEM_MONOSPACE_FAMILY, SYSTEM_UI_FAMILY,
};
/// The per-instance reactive style declaration a
/// widget stores (one `Option<MaybeSignal<T>>` per [`Style`] field + `cursor`).
pub use style_props::StyleProps;
/// `with_theme` C1 / `style-one-storage` — the single styling carrier
/// [`StyleSlots`] (one declaration per pseudo-state), the consuming-builder
/// trait [`Styleable`] (the `Sizable` precedent) with its [`StyleTarget`]
/// support check, and THE resolver [`resolve_style_slots`] (paint) /
/// [`resolve_style_slots_for_layout`] (measure) that carries the one
/// precedence ladder.
pub use style_slots::{
    armed_outline_reach, require_style_declaration, require_style_target, resolve_state_opacity,
    resolve_style_slots, resolve_style_slots_for_layout, write_style_slot, StyleSlots, StyleTarget,
    Styleable,
};
pub use theme::{
    ChartPalette, ChartStatus, CodeAreaTheme, Density, DwellScale, ElevationScale, FocusRing,
    LineScale, MotionEasing, MotionScale, Radius, RadiusScale, RadiusStep, RichDocAreaTheme,
    Spacing, SpacingScale, SpacingStep, Theme, TypeScale, WashScale, DEFAULT_FONT_SIZE_BODY,
    MENU_ROW_FONT_SIZE,
};
pub use theme_color::{AppColorRole, ColorRole, GroundRole, IntoThemeColor, ThemeColor};

// Card w3-26 — the token table as data (`Theme::TOKENS`), for the arms.
#[doc(hidden)]
pub use theme_tokens::{TokenDesc, TokenKind};

/// `with_theme` C1 — [`theme_diff_tag`] classifies the style-visible delta
/// between two resolved [`Theme`]s as the strongest [`FieldTag`] any differing
/// field carries (or `None` when identical); the dirty-scope decision a scope's
/// resolve effect makes.
pub use theme_diff::{deliver_theme_delta, theme_diff_tag};
/// The [`ThemeSpec`] builder — set semantic roles + token ramps, then
/// `ThemeSpec::resolve()` once into a [`Theme`]. Since CARD B1 a `Theme` is
/// tokens only, so `resolve()` is a pure token copy; per-widget appearance is
/// resolved on read from those tokens by [`defaults`].
pub use theme_spec::{ThemeDiagnostic, ThemeSpec};

// ─── P3.10 hot-reload public surface ─────────────────────────────────────
//
// Gated on the `hot-reload` feature, which also switches on the one
// hot-reload engine (`openapp_async::hot_reload`). The
// public surface follows ARCH §8.5:2620-2624 verbatim:
//
//   pub fn theme_from_path(path)   -> Result<Signal<Theme>,       ThemeError>;
//   pub fn watched_font(path)      -> Result<Signal<FontHandle>,  AssetError>;
//   pub fn watched_image(path)     -> Result<Signal<ImageHandle>, AssetError>;
//
// `ThemeError` + `AssetError` live in `crate::error` (also feature-
// gated). `FontHandle` + `ImageHandle` wrap the real decoded handles
// `openapp_paint::Font` / `openapp_paint::Image` (the font handle lives
// in `openapp-paint`, not `openapp-text`: `openapp-text` depends on this
// crate, so a font handle there would close the `openapp-style ↔
// openapp-text` cycle — see the `hot_reload` SD-5 comment).
//
// The reload call is the engine's `openapp_async::pump_pending_reloads`,
// called once per `openapp_widget::Runtime::about_to_wait` (under the widget
// crate's `hot-reload` feature).
#[cfg(feature = "hot-reload")]
pub use error::{AssetError, ThemeError};

#[cfg(feature = "hot-reload")]
pub use hot_reload::{
    theme_from_path, watched_file, watched_font, watched_image, watched_style, FontHandle,
    ImageHandle, WatchedStyle,
};

// Test-only registry-length read + register helper for the registry-leak
// witness. Gated on `hot-reload` (the module only exists under it) AND
// `__test-support`.
#[cfg(all(feature = "hot-reload", any(test, feature = "__test-support")))]
pub use hot_reload::{pump_registry_len_for_test, register_pump_for_test};

// P3.2 framework-internal install entry points. `#[doc(hidden)]` at
// the function itself; re-exported here so the orchestrator bridge
// (the `openapp-widget::WidgetApp` constructors) can reach
// them across the crate boundary.
#[doc(hidden)]
pub use accessibility::__install_backend;

// w5-128 — the DevTools bridge overrides the preferences without replacing
// the system backend.
#[doc(hidden)]
pub use accessibility::__set_preferences_override;

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use accessibility::__test_support_install_backend;

/// Workspace-only plumbing — OUTSIDE semver (see the module docs).
#[doc(hidden)]
pub mod __private;
mod accessibility;
mod accessibility_adapt;
mod border;
mod cascade;
mod computed;
/// CARD B1 — the token-driven default packs (`button_slots` / `text_field_slots`
/// / `dialog` / `code_area` / `rich_doc_area` / `menu_row` / `menu_separator` /
/// `menu_panel`) + the [`ButtonVariantKind`] discriminator. Every widget's stock
/// appearance is a pure function of [`Theme`]'s tokens, computed here on read.
pub mod defaults;
mod dimension;
mod error;
mod field_tag;
mod outline;
mod shadow_style;
/// The stock pack's literal knobs: a sub-crate path, not on
/// the umbrella. See the module docs.
pub mod stock_literals;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes `Theme`, `Style`, `Border`, … usable as an
// `openapp_signals::derived` output. Impl-only module; nothing to re-export.
mod memo_eq_impls;

mod background;
mod lengths;
mod scoped_theme;
mod style;
mod style_fields;
mod style_props;
mod style_slots;
mod theme;
mod theme_color;
mod theme_diff;
mod theme_spec;
mod theme_tokens;

// **P4-theme-fix3 Sub-B.** WCAG 2.1 contrast ratio computation —
// the load-bearing accessibility metric used by the
// `seam_p4_theme_fix3_widget_app_default_meets_wcag_aa_in_dark_mode`
// ship-gate test to pin the user-visible defect closure (1.53:1 →
// >=4.5:1 inversion). Module is `pub` because the seam tests live in
// `openapp-widget`'s test crate (sibling) and import via
// `openapp_paint::Color::contrast_against`.
pub mod contrast;

// P3.7.1 — canonical color-token palette. Every production paint surface
// across the workspace consumes `openapp_style::palette::*` constants
// instead of raw `Color::rgb(...)` / `Color::rgba(...)` literals. Module
// is grep-visible by qualified path (`openapp_style::palette::FOO`); no
// `pub use palette::*` re-export at the crate root per P3.7.1 spec §5
// Pitfall 13.
pub mod palette;

// P3.10: style + asset hot-reload producers. The module is feature-gated so
// the default build does NOT compile it (or pull a watcher transitively); the
// `hot-reload` cargo feature switches on the one engine and this module.
#[cfg(feature = "hot-reload")]
mod hot_reload;

/// Cross-crate hook installation for the OS appearance observer.
/// `openapp-platform`'s appearance backends register the real observer here;
/// `Theme::system_signal` consumes the hook. Always compiled (the hooks are
/// no-ops until registered), but `pub` only in the framework worlds
/// (api-residue, A38): openapp-platform enables `__runtime-internal` on its
/// edge and the tests enable `__test-support`. openapp-platform turns that
/// world on in every build, so the module is also `#[doc(hidden)]`: it is
/// framework plumbing, not app API.
#[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
#[doc(hidden)]
pub mod platform_bridge;
#[cfg(not(any(test, feature = "__test-support", feature = "__runtime-internal")))]
mod platform_bridge;

#[cfg(test)]
#[path = "test_support/style_field_laws_tests.rs"]
mod style_field_laws_tests;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        platform_bridge::register_resets(registry)?;
        accessibility::register_resets(registry)
    })
}

// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<Theme>();
};
