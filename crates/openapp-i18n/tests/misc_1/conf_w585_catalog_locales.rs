//! **The installed catalogs, reduced to the negotiation form** (card `w5-85`).
//!
//! `negotiation_locales` is the ONE reduction from a catalog table to the set a
//! `LocaleService` negotiates against; `catalog_for` is the catalog a negotiated
//! locale reads its strings from. The rule (module rustdoc of
//! `openapp_i18n::catalog_locales`):
//!
//! - one catalog of a language → its region-less tag (`en-US` → `en`);
//! - several → each own tag plus the region-less alias, and the alias (or an
//!   unshipped region) reads the language's FIRST catalog in table order;
//! - a script subtag is kept as written (no script matching).
//!
//! The two-region fixture runs in both table orders: the author's order picks
//! the default, never the alphabet.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Locale;
use openapp_i18n::{
    catalog_for, install_locale_service_with_available, install_translator, negotiation_locales,
    static_root_locales, translate, FluentTranslator, TranslationArgs,
};
use openapp_signals::{SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

fn tags(locales: &[Locale]) -> Vec<String> {
    locales.iter().map(|l| l.as_bcp47().to_string()).collect()
}

fn locales(tags: &[&str]) -> Vec<Locale> {
    tags.iter().map(|t| Locale::from_bcp47(t)).collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=a language with one catalog negotiates as its region-less tag
#[test]
fn one_catalog_of_a_language_negotiates_region_less() {
    let bundled = locales(&["en-US", "ja", "ar", "de", "fr"]);
    assert_eq!(
        tags(&negotiation_locales(&bundled)),
        ["en", "ja", "ar", "de", "fr"],
        "the five bundled catalogs negotiate as five region-less tags (en-US → en)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=several catalogs of a language keep their tags plus the region-less alias
#[test]
fn several_catalogs_of_a_language_keep_their_tags_and_add_the_alias() {
    let table = locales(&["de-DE", "en-US", "de-CH"]);
    assert_eq!(
        tags(&negotiation_locales(&table)),
        ["de-DE", "de-CH", "de", "en"],
        "two German catalogs are offered as themselves plus the `de` alias; English as `en`"
    );
    // A region-less catalog in the group is its own alias (no duplicate).
    let with_bare = locales(&["de-CH", "de"]);
    assert_eq!(tags(&negotiation_locales(&with_bare)), ["de-CH", "de"]);
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=a script subtag is kept as the catalog wrote it
#[test]
fn a_script_subtag_is_kept_as_written() {
    let table = locales(&["zh-Hans-CN", "zh-Hant-TW", "sr-Cyrl"]);
    assert_eq!(
        tags(&negotiation_locales(&table)),
        ["zh-Hans", "zh-Hant", "sr-Cyrl"],
        "the region goes, the script stays: zh-Hans and zh-Hant are separate groups"
    );
    assert_eq!(
        catalog_for(&table, &Locale::from_bcp47("zh-TW")),
        None,
        "no script matching: a script-less zh-TW reaches no script-tagged catalog"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=the language default is the first catalog in table order, never the alphabet
#[test]
fn the_first_catalog_in_table_order_is_the_language_default() {
    let de_first = locales(&["de-DE", "de-CH"]);
    let ch_first = locales(&["de-CH", "de-DE"]);
    for (table, default) in [(&de_first, "de-DE"), (&ch_first, "de-CH")] {
        for asked in ["de", "de-AT", "de-LI"] {
            assert_eq!(
                catalog_for(table, &Locale::from_bcp47(asked)).map(|l| l.as_bcp47()),
                Some(default),
                "table {:?}: `{asked}` reads the first German catalog in table order",
                tags(table)
            );
        }
        // An exact catalog beats the default.
        assert_eq!(
            catalog_for(table, &Locale::from_bcp47("de-CH")).map(|l| l.as_bcp47()),
            Some("de-CH")
        );
        assert_eq!(
            catalog_for(table, &Locale::from_bcp47("de-DE")).map(|l| l.as_bcp47()),
            Some("de-DE")
        );
    }
}

/// The two-region fixture end to end: a `LocaleService` negotiating over the
/// reduction of a static table, and the translator reading the default
/// catalog. `de-AT` lands on the alias `de`, stays the active locale (the
/// served preference keeps the user's region) and reads the FIRST German
/// catalog of the table — both orders; `de-CH` reads its own. English leads the table,
/// so a translator that fell back to its static first catalog would read English.
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=negotiation set and translator resolution share one rule
#[test]
fn an_unshipped_region_reads_the_first_catalog_in_both_orders() {
    on_main(|| {
        const DE: (&str, &str) = ("de-DE", "greeting = Guten Tag\n");
        const CH: (&str, &str) = ("de-CH", "greeting = Grüezi\n");
        const EN: (&str, &str) = ("en-US", "greeting = Hello\n");
        let mut failures = Vec::new();
        for (root, default) in [
            (&[EN, DE, CH][..], "Guten Tag"),
            (&[EN, CH, DE][..], "Grüezi"),
        ] {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
            let scope = SignalScope::new();
            scope.run(|| {
                let roots: &[&[(&str, &str)]] = &[root];
                install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(roots)));
                let service = install_locale_service_with_available(
                    Locale::EN_US,
                    negotiation_locales(&static_root_locales(roots)),
                );
                // The active locale is the SERVED preference (the user's
                // region kept); the text is the catalog it reads.
                for (prefs, want_active, want_text) in [
                    (&["de-AT", "en-US"][..], "de-AT", default),
                    (&["de-CH"][..], "de-CH", "Grüezi"),
                    (&["de-DE"][..], "de-DE", "Guten Tag"),
                    (&["fr-FR", "en-GB"][..], "en-GB", "Hello"),
                ] {
                    service.set_system_preferences(&locales(prefs));
                    SignalRuntime::flush();
                    let active = service.strings_locale_signal().peek();
                    let text = translate("greeting", &TranslationArgs::new()).into_owned();
                    let order = root.iter().map(|(t, _)| *t).collect::<Vec<_>>();
                    if active.as_bcp47() != want_active {
                        failures.push(format!(
                            "table {order:?}, OS {prefs:?}: active {:?}, want {want_active:?}",
                            active.as_bcp47()
                        ));
                    }
                    // FSI/PDI isolation does not apply to a plain message.
                    if text != want_text {
                        failures.push(format!(
                            "table {order:?}, OS {prefs:?}: `greeting` = {text:?}, want {want_text:?}"
                        ));
                    }
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-85 two regions]\n{}",
            failures.join("\n")
        );
    });
}

/// `set_available` re-negotiates the remembered OS list and re-notifies the
/// active locale even when the winner does not change (the strings behind it
/// changed).
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=a catalog change re-negotiates the remembered preferences and always notifies
#[test]
fn set_available_renegotiates_the_remembered_preferences() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let service = install_locale_service_with_available(Locale::EN_US, locales(&["en"]));
            service.set_system_preferences(&locales(&["de-AT", "en-US"]));
            SignalRuntime::flush();
            assert_eq!(
                service.strings_locale_signal().peek().as_bcp47(),
                "en-US",
                "only en shipped yet: en-US is the served preference"
            );

            let fires = std::rc::Rc::new(std::cell::Cell::new(0u32));
            let spy = std::rc::Rc::clone(&fires);
            let current = service.strings_locale_signal();
            let _eff = openapp_signals::guarded_effect(move || {
                let _ = current.get();
                spy.set(spy.get() + 1);
            });
            SignalRuntime::flush();
            let base = fires.get();

            service.set_available(negotiation_locales(&locales(&["en-US", "de"])));
            assert_eq!(
                service.strings_locale_signal().peek().as_bcp47(),
                "de-AT",
                "the remembered [de-AT, en-US] re-negotiates to the newly shipped de \
                 and serves de-AT"
            );
            assert_eq!(fires.get(), base + 1, "the switch notified once");

            service.set_available(negotiation_locales(&locales(&["en-US", "de"])));
            assert_eq!(service.strings_locale_signal().peek().as_bcp47(), "de-AT");
            assert_eq!(
                fires.get(),
                base + 2,
                "a catalog change notifies even when the winner stays — its strings changed"
            );
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}

/// Layout direction follows the active locale's LANGUAGE: the served `ar-EG`
/// (region kept) is still right-to-left, and a switch back to `en-GB` is
/// left-to-right.
// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=conformance; mechanism=the served preference keeps the region and the direction follows its language
#[test]
fn a_served_regional_arabic_is_right_to_left() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let service = install_locale_service_with_available(
                Locale::EN_US,
                negotiation_locales(&locales(&["en-US", "ar"])),
            );
            let direction = service.layout_direction_signal();
            for (prefs, want_active, want_dir) in [
                (
                    &["ar-EG", "en-US"][..],
                    "ar-EG",
                    openapp_geo::LayoutDirection::Rtl,
                ),
                (&["en-GB"][..], "en-GB", openapp_geo::LayoutDirection::Ltr),
                (&["ar-SA"][..], "ar-SA", openapp_geo::LayoutDirection::Rtl),
            ] {
                service.set_system_preferences(&locales(prefs));
                SignalRuntime::flush();
                assert_eq!(
                    service.strings_locale_signal().peek().as_bcp47(),
                    want_active
                );
                assert_eq!(
                    direction.get(),
                    want_dir,
                    "OS {prefs:?}: the direction of {want_active}"
                );
            }
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}
