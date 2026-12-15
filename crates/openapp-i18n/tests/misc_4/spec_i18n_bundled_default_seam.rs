//! Bundled-default i18n seam — the `is_translator_installed` probe + the
//! in-memory multi-root `FluentTranslator::from_static_roots` constructor.
//!
//! These are the two `openapp-i18n` primitives the framework's compiled-in
//! widget-catalog default is built on (`openapp-widgets/src/bundled_i18n.rs`):
//!
//!   * [`openapp_i18n::is_translator_installed`] — the slot-state probe the
//!     bootstrap's GUARDED auto-install reads so it installs the default ONLY
//!     when an app has not already installed its own translator (never
//!     clobbering an app-supplied one).
//!   * [`openapp_i18n::FluentTranslator::from_static_roots`] — the disk-free,
//!     `include_str!`-friendly analogue of `from_roots`: ordered in-memory
//!     catalog roots with the SAME app-over-crate resolution priority, so an
//!     app can layer its own catalog over the compiled-in widget baseline with
//!     no source-tree `.ftl` path.
//!
//! Signal-free: no `LocaleService` is installed, so `follow_current_locale`
//! degrades to the static first-seen HEAD and no on-main serializer is needed
//! (each `#[test]` runs on its own thread with a fresh translator slot).
//!
//! Run: `cargo test -p openapp-i18n --test spec_i18n_bundled_default_seam`

#![forbid(unsafe_code)]

use openapp_i18n::{
    install_translator, is_translator_installed, tr, FluentTranslator, TranslationArgs,
};

/// Resolve `key` (no args) through the installed translator.
fn t(key: &str) -> String {
    tr(key, &TranslationArgs::new()).into_owned()
}

/// The probe reflects the slot: `false` on a fresh thread, `true` after an
/// install. This is the exact predicate the bootstrap's `_if_absent` guard
/// branches on. Reverting `is_translator_installed` to a `const true`/`false`
/// (or reading the wrong slot) flips one of these assertions.
#[test]
fn is_translator_installed_reflects_the_slot() {
    assert!(
        !is_translator_installed(),
        "a fresh thread has installed no translator — the probe must report \
         false (this is the state in which `translate` returns the raw key \
         literal, and the state the bootstrap guard installs the default in)"
    );

    install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[&[
        ("en-US", "probe-key = present\n"),
    ]])));

    assert!(
        is_translator_installed(),
        "after install_translator the probe must report true — the bootstrap \
         guard relies on this to NOT re-install (clobber) over an app's translator"
    );
}

/// `from_static_roots` with a single root resolves its keys exactly like the
/// on-disk `from_bundles`/`from_roots` path — proving the in-memory constructor
/// feeds the same resolve machinery.
#[test]
fn from_static_roots_single_root_resolves_keys() {
    install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[&[
        (
            "en-US",
            "form-dialog-apply = Apply\nform-dialog-cancel = Cancel\n",
        ),
    ]])));

    assert_eq!(t("form-dialog-apply"), "Apply");
    assert_eq!(t("form-dialog-cancel"), "Cancel");
    // A key absent from every bundle still degrades to the raw key literal (the
    // drift-G terminal contract is unchanged by the new constructor).
    assert_eq!(
        t("no-such-key"),
        "no-such-key",
        "an absent key must still fall back to the key literal — the terminal \
         contract is unchanged"
    );
}

/// **The Part-B core:** ordered roots resolve app-over-crate. `roots[0]` (the
/// app) wins for a shared key; a crate-only key still resolves from the lower
/// `roots[1]` (crate) baseline. This is the layering an app uses to keep the
/// compiled-in widget strings underneath its own catalog without a `.ftl` path.
#[test]
fn from_static_roots_layers_app_over_crate() {
    const APP: &[(&str, &str)] = &[("en-US", "shared = APP-SHARED\napp-only = APP-ONLY\n")];
    const CRATE: &[(&str, &str)] = &[("en-US", "shared = CRATE-SHARED\ncrate-only = CRATE-ONLY\n")];

    install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[
        APP, CRATE,
    ])));

    assert_eq!(
        t("shared"),
        "APP-SHARED",
        "a key defined in BOTH roots must resolve to the higher-priority app \
         root (roots[0]) — app-over-crate, identical to `from_roots`"
    );
    assert_eq!(
        t("app-only"),
        "APP-ONLY",
        "an app-only key resolves from the app root"
    );
    assert_eq!(
        t("crate-only"),
        "CRATE-ONLY",
        "a crate-only key STILL resolves from the lower crate root — the app \
         catalog does not shadow keys it never defines (the whole point of \
         layering the widget baseline underneath an app catalog)"
    );
}

/// A multi-locale root set loads every locale's catalog: with no locale service
/// the en-US HEAD leads, but the per-key fallback chain still walks the
/// remaining supported locales, so a key present ONLY in a non-head locale
/// resolves through its hop. Proves the constructor built bundles for every
/// tag across every root (the shape the 5-locale widget default relies on).
#[test]
fn from_static_roots_builds_every_locale_across_roots() {
    const APP: &[(&str, &str)] = &[("en-US", "en-key = EN\n"), ("fr", "fr-key = FR-APP\n")];
    const CRATE: &[(&str, &str)] = &[("de", "de-key = DE-CRATE\n")];

    // supported = first-seen union {en-US, fr, de}; HEAD (no service) = en-US.
    install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[
        APP, CRATE,
    ])));

    assert_eq!(
        t("en-key"),
        "EN",
        "hop 1 — the en-US HEAD resolves its own key"
    );
    assert_eq!(
        t("fr-key"),
        "FR-APP",
        "a key only in the fr catalog resolves through the fr supported-locale \
         hop — proving the fr bundle (from the app root) was built"
    );
    assert_eq!(
        t("de-key"),
        "DE-CRATE",
        "a key only in the de catalog (from the CRATE root) resolves through \
         the de hop — proving a non-en locale carried by a lower root was built"
    );
}
