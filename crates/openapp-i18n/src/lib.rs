//! Internationalization: translation (Fluent catalogs and the `tr!` macro),
//! locale negotiation and the active locale, and locale-aware formatting.
//!
//! The canonical [`Locale`] carrier lives in `openapp-geo` (a std-only data
//! type at the bottom of the dependency graph); this crate owns the locale
//! *behavior* over it and re-exports it.
//!
//! # Modules
//!
//! - [`locale_service`] — the signal-driven [`LocaleService`]: the active
//!   locale and the derived `layout_direction()` signal.
//! - [`negotiation`] — RFC 4647 locale lookup, re-wrapping the winner into
//!   [`Locale`].
//! - [`translator`] — the translation seam: the [`Translator`] trait, the
//!   [`TranslationArgs`] arg map, the replaceable [`install_translator`] slot,
//!   and the free fns [`translate`] / [`tr`](fn@tr) every consumer routes through.
//! - [`fluent_translator`] — the default backend [`FluentTranslator`]: loads
//!   on-disk `.ftl` catalogs (one directory, or ordered app-over-crate roots),
//!   falls back per key, selects CLDR plurals for numeric args, and keeps
//!   bidi isolation of arguments on.
//! - `bidi` — the paragraph base-direction inference (UAX-9 first strong
//!   character), re-exported from `openapp-text`.
//! - [`error`] — [`I18nError`] and the [`Result`] alias.
//! - [`format`](mod@format) — locale-aware formatting of numbers, dates, times, currency
//!   amounts, measurements and relative times; see its module docs.
//!
//! # Re-exports
//!
//! - [`Locale`] — the canonical BCP-47 carrier (from `openapp-geo`).
//! - [`LocaleService`] / [`install_locale_service`] /
//!   [`install_locale_service_with_available`] / [`publish_locale_service`] —
//!   the active-locale service.
//! - [`strings_locale_signal`] / [`format_locale_signal`] — the process-global
//!   STRINGS and FORMAT locale signals that locale-reactive code (a widget's
//!   paint) reads to re-resolve on a locale switch.
//! - [`Translator`] / [`TranslationArgs`] / [`install_translator`] /
//!   [`translate`] / [`tr`](fn@tr) — the translation seam.
//! - [`I18nError`] / [`Result`] — the error surface.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

/// BiDi paragraph base-direction surface (UAX #9 P2/P3 first-strong).
///
/// Re-exports the inference HOMED in `openapp-text` (ruling R4): the
/// implementation lives in `openapp_text::bidi` (Layer 4, with its sole
/// consumer `build_skia_paragraph`), and this Layer-3 module re-exports it so
/// consumers reach it through the spec'd `openapp_i18n::bidi::paragraph_direction`
/// surface without a forbidden Layer-4 → Layer-3 dependency edge. The downward
/// `openapp-i18n` → `openapp-text` re-export is the legal direction.
///
/// Gated behind the OPT-IN `bidi` feature: this
/// re-export is the crate's SOLE `openapp-text` edge, and openapp-text is a
/// Layer-4 Skia-backed crate with no wasm32 build. Keeping `bidi` off the
/// default set holds this crate's documented Layer-3 position (the default
/// build pulls no openapp-text); consumers that need the base-direction surface
/// request `features = ["bidi"]`, and a wasm build simply omits it.
#[cfg(feature = "bidi")]
#[cfg_attr(docsrs, doc(cfg(feature = "bidi")))]
pub mod bidi {
    // A36 — both functions return `openapp_geo::LayoutDirection`, the one
    // reading direction.
    pub use openapp_text::bidi::{paragraph_direction, resolve_direction};
}

mod catalog_discovery;
pub mod catalog_locales;
pub mod error;
mod fluent_select;
pub mod fluent_translator;
pub mod format;
pub mod locale_service;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod memo_eq_impls;

pub mod negotiation;
pub mod translator;

// Crate-internal Q4 bridges. The module is `pub` so the `__test-support`-gated
// `to_langid` / `to_icu_locale` re-exposures are reachable from the Q4 witness
// (an integration test); on a normal build both functions are `pub(crate)`.
pub mod bridge;

// Crate-internal (Q2) `BlobDataProvider` over the committed build-time-filtered
// blob. `provider()` is `pub(crate)` — the number / date formatters in THIS
// crate (p5i18n-10 / p5i18n-11) consume it; no public re-export, so no umbrella
// surface change.
mod data_provider;

// The `.ftl` hot-reload pipeline — fully `hot-reload`-gated, so the default
// build pulls neither the module nor the shared watch engine. It watches the
// `.ftl` roots through `openapp_async::hot_reload` → background parse-validate →
// main-thread pump → rebuild + re-install the translator + re-fire the locale
// signal.
#[cfg(feature = "hot-reload")]
pub mod hot_reload;

pub use catalog_locales::{catalog_for, negotiation_locales, static_root_locales};
pub use error::{I18nError, Result};
pub use fluent_translator::FluentTranslator;
#[cfg(any(test, feature = "__test-support"))]
pub use locale_service::set_strings_locale_for_test;
pub use locale_service::{
    format_locale_for, format_locale_signal, install_locale_service,
    install_locale_service_with_available, publish_locale_service, strings_locale_signal,
    LocaleService, PublishedLocale,
};
pub use openapp_geo::Locale;

// p5i18n-06 (C3): the compile-time-validated `tr!` macro (CRATES.md:3082). It and
// the `translator::tr` free fn share the name `tr` but occupy DIFFERENT namespaces
// (macro vs. value), so both re-exports coexist: `openapp_i18n::tr!(...)` resolves
// the macro, `openapp_i18n::tr(...)` resolves the free fn. The macro expands to
// `::openapp_i18n::translate(key, &TranslationArgs{…})` (ruling R6 runtime seam).
pub use openapp_i18n_macros::tr;

pub use translator::{
    install_default_translator, install_translator, installed_translator_is_default,
    installed_translator_locales, is_translator_installed, tr, translate, ArgNumber,
    TranslationArgs, Translator,
};

// p5i18n-14 (C9): the `.ftl` hot-reload pump + watch hooks. The main-thread
// `pump_pending_reloads()` drain is re-exported (and forwarded by the umbrella —
// DD6) so dev tooling / the eventual `Runtime::about_to_wait` integration can
// drive it; `watch_translator` / `watch_bundles` install a file-watched
// translator. Fully `hot-reload`-gated.
#[cfg(feature = "hot-reload")]
pub use hot_reload::{watch_bundles, watch_translator};

#[cfg(all(feature = "hot-reload", any(test, feature = "__test-support")))]
pub use hot_reload::__watch_pump_len_for_test;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(locale_service::register_resets)
}
