//! Compiled-in widget message catalogs + the framework's default-translator
//! install.
//!
//! # The gap this closes
//!
//! The `tr!`-authored built-in widget strings (`FormDialog` Apply/Cancel, the
//! `DefaultTextContextMenu` labels, the `FindBar` labels) resolve at runtime
//! through the process translator slot ([`openapp_i18n::translate`]). When an
//! app never installs a translator that slot is EMPTY, and every such key
//! degrades to its RAW KEY LITERAL — `"form-dialog-apply"` on the button
//! instead of `"Apply"` (the drift-G terminal fallback,
//! `openapp-i18n/src/translator.rs`). The crate SHIPS the catalogs
//! (`crates/openapp-widgets/i18n/<locale>/widgets.ftl`) but nothing installed
//! them, and reading them off disk at runtime is fragile (the `.ftl` live in
//! this crate's SOURCE tree, not beside a shipped binary).
//!
//! This module `include_str!`-embeds those catalogs into the binary and
//! installs a [`FluentTranslator`] over them as the framework default. The
//! umbrella bootstrap (`openapp::install_default_factories`, invoked by
//! `WidgetApp::new`) calls [`install_bundled_widget_catalog_if_absent`], which
//! installs this default ONLY when the app has not already installed its own
//! translator — so a zero-config app shows real English out of the box, while
//! an app that DOES set up i18n keeps full control. Under the umbrella a
//! zero-config app stays in that development language whatever the system
//! language; `WidgetApp::translations(&[BUNDLED_WIDGET_CATALOGS])`
//! opts it into every shipped locale.
//!
//! # App-over-widget layering, without a source-tree path
//!
//! An app that installs its own translator REPLACES the process slot (the
//! REPLACEABLE contract that hot-reload / locale switching depend on). To keep
//! the framework strings resolving underneath its own catalog, an app layers
//! [`BUNDLED_WIDGET_CATALOGS`] as the LOWEST root of
//! [`FluentTranslator::from_static_roots`] — entirely in memory, no `.ftl`
//! path:
//!
//! ```no_run
//! use openapp_i18n::{install_translator, FluentTranslator};
//! # const APP_CATALOGS: &[(&str, &str)] = &[];
//! // App strings win; every key the app catalog does not define resolves from
//! // the compiled-in widget baseline.
//! let translator = FluentTranslator::from_static_roots(&[
//!     APP_CATALOGS,
//!     openapp_widgets::BUNDLED_WIDGET_CATALOGS,
//! ]);
//! install_translator(std::rc::Rc::new(translator));
//! ```
//!
//! Under the umbrella, `openapp::WidgetApp::translations(&[APP_CATALOGS])` is
//! this layering plus the app's negotiation set: the app's
//! catalogs, not the bundled ones, decide which locales the app negotiates.
//! The default translator also layers `openapp_scene::BUNDLED_SCENE_CATALOGS`.
//! Apps building a translator directly should include that root when using
//! SceneView; the umbrella's `translations` method includes it automatically.

use openapp_i18n::{is_translator_installed, FluentTranslator};

/// The bundled en-US (the source language) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/en-US/widgets.ftl`. Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_EN_US: &str = include_str!("../i18n/en-US/widgets.ftl");
/// The bundled ja (Japanese) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/ja/widgets.ftl`. Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_JA: &str = include_str!("../i18n/ja/widgets.ftl");
/// The bundled ar (Arabic, a right-to-left locale) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/ar/widgets.ftl`. Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_AR: &str = include_str!("../i18n/ar/widgets.ftl");
/// The bundled de (German) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/de/widgets.ftl`. Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_DE: &str = include_str!("../i18n/de/widgets.ftl");
/// The bundled fr (French) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/fr/widgets.ftl`. Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_FR: &str = include_str!("../i18n/fr/widgets.ftl");
/// The bundled es (Spanish) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/es/widgets.ftl` (machine-written,
/// not yet reviewed by a speaker). Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_ES: &str = include_str!("../i18n/es/widgets.ftl");
/// The bundled it (Italian) widget-catalog Fluent source, embedded at compile time
/// from `crates/openapp-widgets/i18n/it/widgets.ftl` (machine-written,
/// not yet reviewed by a speaker). Feed it to a translator via
/// [`install_bundled_widget_catalog`] (or layer an app catalog over it with
/// `from_static_roots`); the bytes are the raw `.ftl` text, not a parsed bundle.
pub const WIDGET_CATALOG_IT: &str = include_str!("../i18n/it/widgets.ftl");

/// The framework's shipped widget catalogs as ordered `(bcp47_tag, ftl_source)`
/// pairs — one per locale the crate ships (en-US, ja, ar, de, fr, es, it). The
/// FIRST row is the source language: the development language of an app that
/// declared no catalogs, and the catalog every other row must complete.
///
/// Pass this as the LOWEST-priority root of
/// [`FluentTranslator::from_static_roots`] to layer app catalogs over the
/// framework baseline without a source-tree `.ftl` path (see the module docs).
pub const BUNDLED_WIDGET_CATALOGS: &[(&str, &str)] = &[
    ("en-US", WIDGET_CATALOG_EN_US),
    ("ja", WIDGET_CATALOG_JA),
    ("ar", WIDGET_CATALOG_AR),
    ("de", WIDGET_CATALOG_DE),
    ("fr", WIDGET_CATALOG_FR),
    ("es", WIDGET_CATALOG_ES),
    ("it", WIDGET_CATALOG_IT),
];

/// Build a [`FluentTranslator`] over the compiled-in widget catalogs
/// ([`BUNDLED_WIDGET_CATALOGS`]).
///
/// The returned translator carries every shipped locale in one instance and
/// follows the active locale (`follow_current_locale`), so a
/// `LocaleService::set_locale` switch relabels the built-in widget strings with
/// no re-install. Use [`install_bundled_widget_catalog`] (or the guarded
/// [`install_bundled_widget_catalog_if_absent`]) to install it.
pub fn bundled_widget_catalog_translator() -> FluentTranslator {
    FluentTranslator::from_static_roots(&[
        BUNDLED_WIDGET_CATALOGS,
        openapp_scene::BUNDLED_SCENE_CATALOGS,
    ])
}

/// Install the compiled-in widget catalog as the process translator,
/// unconditionally REPLACING any currently-installed translator.
///
/// This is the explicit-intent entry point (e.g. a custom `App` that skips
/// `WidgetApp::new` but wants the built-in widget strings localized). The
/// framework bootstrap uses the guarded
/// [`install_bundled_widget_catalog_if_absent`] instead so it never clobbers an
/// app-supplied translator; prefer that for the default path.
pub fn install_bundled_widget_catalog() {
    // Marked as the framework default (card `w5-85`): the umbrella negotiates an
    // app that declared no catalogs against `undeclared_app_locales`, not against
    // this table as if the app had declared it.
    openapp_i18n::install_default_translator(std::rc::Rc::new(bundled_widget_catalog_translator()));
}

/// **The openapp-widgets `tr!` — resolves a built-in widget string against the
/// process translator, installing the compiled-in catalog default first.**
///
/// Every `tr!` site in this crate routes through here instead of
/// [`openapp_i18n::tr`] directly, because the umbrella bootstrap
/// (`openapp::install_default_factories`, invoked by `WidgetApp::new`) is NOT
/// early enough to be the sole installer.
///
/// # The construction-order window this closes
///
/// An app legitimately builds its widget body BEFORE it constructs the
/// `WidgetApp` — the canonical umbrella shape is
///
/// ```ignore
/// let (body, state) = build_body();               // widgets constructed HERE
/// let app = WidgetApp::new(move || WidgetApp::root(body));  // catalog installed HERE
/// ```
///
/// so every built-in string a widget resolves during construction — notably
/// `FormDialog`'s Apply/Cancel labels, which are `derived` memos — resolved
/// against an EMPTY translator slot and latched the raw key literal
/// (`"form-dialog-apply"` instead of `"Apply"`). The `derived` never recomputes
/// afterwards: its only subscribed dependency is the optional active-locale
/// signal, and the translator slot is not a `Signal`, so the later
/// `WidgetApp::new` install could not heal it.
///
/// Because the slot is process-wide and first-install-wins for the DEFAULT, the
/// window is only open for the FIRST `WidgetApp` in a process: the second app
/// built in the same process inherits the first app's install and resolves the
/// same strings differently. That made a two-app-in-one-process layout
/// comparison (the `examples/todo` determinism ship-gate) diverge — a wider
/// key-literal button widened the dialog and moved the title's wrap decision.
///
/// Ensuring the default here makes the resolution independent of construction
/// order: the guarded [`install_bundled_widget_catalog_if_absent`] never
/// clobbers an app-supplied translator (the REPLACEABLE explicit-install
/// contract is untouched — an app that installs its own translator, before or
/// after, still wins), and repeat calls are a thread-local `is_some` check.
macro_rules! tr {
    ($($tt:tt)*) => {{
        $crate::bundled_i18n::install_bundled_widget_catalog_if_absent();
        ::openapp_i18n::tr!($($tt)*)
    }};
}

pub(crate) use tr;

/// A built-in word that a live language switch reaches: the label doors read it
/// where they paint and publish it. `tr!(..).into_owned()` at build time keeps
/// the language the widget was built in.
macro_rules! live_tr {
    ($($tt:tt)*) => {
        ::openapp_signals::MaybeSignal::computed(move || {
            $crate::bundled_i18n::tr!($($tt)*).into_owned()
        })
    };
}

pub(crate) use live_tr;

/// `live_tr!` for a dynamic catalog key.
pub(crate) fn live_message(key: &'static str) -> openapp_signals::MaybeSignal<String> {
    openapp_signals::MaybeSignal::computed(move || message(key))
}

/// Dynamic catalog keys use the same guarded default as literal tr! sites.
pub(crate) fn message(key: &str) -> String {
    install_bundled_widget_catalog_if_absent();
    openapp_i18n::translate(key, &Default::default()).into_owned()
}

/// Install the compiled-in widget catalog ONLY when no translator is present.
///
/// The framework bootstrap (`openapp::install_default_factories`, invoked by
/// `WidgetApp::new`) calls this so a zero-config app resolves the built-in
/// widget strings out of the box — while an app that installed its OWN
/// translator (before `WidgetApp::new`) is never clobbered (the
/// [`is_translator_installed`] guard makes the default first-install-wins,
/// layered under the REPLACEABLE explicit-install contract).
///
/// Returns `true` when it installed the bundled default, `false` when a
/// translator was already present. Idempotent across repeated bootstrap calls:
/// the second call sees the slot filled (by the first, or by the app) and is a
/// no-op.
pub fn install_bundled_widget_catalog_if_absent() -> bool {
    if is_translator_installed() {
        false
    } else {
        install_bundled_widget_catalog();
        true
    }
}

/// **Install the platform menus' words.** macOS supplies no
/// titles for the predefined menu roles, the standard menus or the
/// application menu; their words are this catalog's `menu-*` keys.
/// Installs `menu_word_from_catalog` as
/// [`openapp_platform_services::install_menu_word_source`] (first install
/// wins; returns `false` if a source was already installed). The umbrella's
/// `openapp::install_default_factories` calls this; a bare
/// `openapp_widget::WidgetApp` app that skips it gets platform-services'
/// English words.
pub fn install_menu_word_source() -> bool {
    openapp_platform_services::install_menu_word_source(menu_word_from_catalog)
}

/// A platform-menu word from the process translator, in the active language
/// (the lookup reads the live strings locale, so a reactive reader follows a
/// switch). Ensures the compiled-in catalog first, as this crate's `tr!` does.
/// A translator that does not carry the word (an app translator layered
/// without these catalogs) answers its key literal; the word then degrades
/// VISIBLY to its English source word, never to the key.
fn menu_word_from_catalog(word: &openapp_platform_services::MenuWord) -> String {
    install_bundled_widget_catalog_if_absent();
    let mut args = openapp_i18n::TranslationArgs::new();
    if let Some(app) = word.app() {
        args.set_str("app", app.to_owned());
    }
    let key = word.key();
    let text = openapp_i18n::translate(key, &args);
    if text.is_empty() || text == key {
        word.english()
    } else {
        text.into_owned()
    }
}
