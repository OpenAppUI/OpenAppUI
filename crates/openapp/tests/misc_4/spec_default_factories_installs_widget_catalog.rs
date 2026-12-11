//! End-to-end acceptance: the umbrella bootstrap installs the compiled-in
//! widget i18n catalog, so a zero-config app resolves the built-in widget
//! strings out of the box.
//!
//! `openapp::install_default_factories()` is what `WidgetApp::new` invokes
//! internally. This file pins the bootstrap-level contract the per-crate seams
//! (`openapp-widgets`/`openapp-i18n`) prove in isolation:
//!
//!   * **A** — after `install_default_factories()` (the real bootstrap path,
//!     with NO app-side i18n setup), `translate("form-dialog-apply")` resolves
//!     to "Apply" — not the raw fluent key. This is the reported acceptance
//!     test through the umbrella entry point.
//!   * **B** — the bootstrap does NOT clobber an app's own translator installed
//!     first (the guard).
//!
//! Signal-free (no `LocaleService`): `install_default_factories` installs
//! `OnceLock` factories + the thread-local translator, touching no signals, so
//! each `#[test]` runs on its own thread.
//!
//! Run: `cargo test -p openapp --test spec_default_factories_installs_widget_catalog`

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp::{
    install_default_factories, install_translator, translate, FluentTranslator, TranslationArgs,
    Translator,
};

fn t(key: &str) -> String {
    translate(key, &TranslationArgs::new()).into_owned()
}

/// **Acceptance.** Through the real bootstrap path with zero app-authored i18n,
/// the built-in FormDialog Apply label resolves to "Apply", not the raw key.
/// Reverting the `install_bundled_widget_catalog_if_absent()` call in
/// `install_default_factories` re-REDs this (empty slot → raw key literal).
#[test]
fn default_factories_resolves_widget_keys_out_of_the_box() {
    // No app-side i18n setup — just the framework bootstrap.
    install_default_factories();

    assert_eq!(
        t("form-dialog-apply"),
        "Apply",
        "after the framework bootstrap (no app i18n), the FormDialog Apply label \
         must resolve to \"Apply\" — the reported bug showed the raw fluent key \
         \"form-dialog-apply\""
    );
    assert_eq!(t("form-dialog-cancel"), "Cancel");
    assert_eq!(t("context-menu-copy"), "Copy");

    // Idempotent: a second bootstrap call must not change the resolved strings.
    install_default_factories();
    assert_eq!(t("form-dialog-apply"), "Apply");
}

/// **Guard.** An app that installs its own translator BEFORE the bootstrap keeps
/// it — `install_default_factories` must not overwrite it with the bundled
/// default.
#[test]
fn default_factories_does_not_clobber_app_translator() {
    // The app's own translator, installed before WidgetApp::new / bootstrap.
    // `openapp::install_translator` takes `Rc<dyn Translator>` (hunt U5-18:
    // the one door; `FluentTranslator` is `!Send`/`!Sync`, the slot is
    // main-thread).
    let app_translator: Rc<dyn Translator> = Rc::new(FluentTranslator::from_static_roots(&[&[(
        "en-US",
        "form-dialog-apply = MY-APP-APPLY\n",
    )]]));
    install_translator(app_translator);

    install_default_factories();

    assert_eq!(
        t("form-dialog-apply"),
        "MY-APP-APPLY",
        "the app's pre-installed translator must survive the bootstrap — the \
         guarded bundled-catalog install must not clobber it"
    );
}
