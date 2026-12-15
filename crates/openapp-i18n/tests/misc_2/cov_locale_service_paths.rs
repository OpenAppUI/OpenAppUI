//! PATH/BRANCH coverage — `LocaleService` signal holder
//! (`crates/openapp-i18n/src/locale_service.rs`).
//!
//! Drives the reachable surface NOT exercised by the conformance witnesses
//! (`conf_s17_locale_service.rs`) or the C1 acceptance witness
//! (`spec_p5i18n_locale_service_signal_switch.rs`): `new`,
//! `install_locale_service_with_available`, `available`, `os_preferred` (default
//! empty arm), `Clone` (shared handles + provider re-default), `__reset` →
//! `strings_locale_signal()==None`, and `set_locale`'s INTERNAL flush ownership.
//!
//! Strong-oracle behavioral asserts (exact values), never "it ran".
//!
//! Seam-(b) update: `set_locale` no longer has an invalid-tag DROP arm — geo is
//! the single syntactic validator and `set_locale` accepts every `Locale` value
//! verbatim (including extension/privateuse locales). `direction_for` now derives
//! direction from the extension-stripped PREFIX, so an RTL extension locale
//! (`ar-u-ca-islamic`) resolves to `Rtl` (pinned by
//! `red_direction_for_rtl_extension_locale_resolves_rtl`). `direction_for`'s
//! parse-`Err` arm is the conservative `Ltr` fallback for a tag whose prefix
//! still does not parse (extlang / grandfathered / 4-char primary), reachable
//! through geo's permissive surface (covered by the langid-side totality test).
//!
//! MAIN-THREAD: every test touches the main-thread-pinned signals runtime, so
//! each body funnels through the `on_main` singleton-worker serializer copied
//! verbatim from `spec_p5i18n_locale_service_signal_switch.rs:142-198`
//! (task_7cb0d392). `__reset_current_locale_signal_for_test()` runs between
//! install-bearing tests.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Locale};
use openapp_i18n::{
    install_locale_service, install_locale_service_with_available, strings_locale_signal,
    LocaleService,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// `on_main` harness — copied VERBATIM from
// `spec_p5i18n_locale_service_signal_switch.rs:142-198`.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// C-LS-14 — new(loc) ≡ install_locale_service(loc).
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-14: `new(loc)` builds the same service as `install_locale_service(loc)`
/// — same seeding (current==loc, direction==Ltr), `available == [loc]` — but
/// does NOT publish it: the global slot stays empty until an install.
#[test]
fn cov_new_equivalent_to_install_locale_service() {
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
            let svc = LocaleService::new(Locale::FR);

            // Seeded current.
            assert_eq!(
                svc.strings_locale_signal().peek(),
                Locale::FR,
                "new(fr) seeds current with fr"
            );
            // Derived direction off the seed.
            assert_eq!(
                svc.layout_direction_signal().peek(),
                LayoutDirection::Ltr,
                "new(fr) seeds the derived direction Ltr"
            );
            // available == [seed] (the one-arg seeding).
            assert_eq!(
                svc.available(),
                &[Locale::FR],
                "new(fr) seeds available with [fr] (sole-available convenience)"
            );
            // Does not publish: constructing a service never replaces the
            // process-global locale (publishing is the install seam's job).
            assert!(
                strings_locale_signal().is_none(),
                "new(fr) leaves the global slot alone"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-06 / C-LS-15 — install_locale_service_with_available seeds available
// verbatim.
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-06 / C-LS-15 (`locale_service.rs:311-333`): the two-arg constructor seeds
/// `available()` with the explicit multi-locale catalog VERBATIM (order +
/// contents preserved), and publishes the seed's `current` handle.
#[test]
fn cov_install_with_available_seeds_explicit_catalog() {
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
            let catalog = vec![Locale::EN_US, Locale::FR, Locale::DE, Locale::AR];
            let svc = install_locale_service_with_available(Locale::DE, catalog.clone());

            assert_eq!(
                svc.available(),
                catalog.as_slice(),
                "available() returns the explicit catalog verbatim (order + contents)"
            );
            assert_eq!(
                svc.strings_locale_signal().peek(),
                Locale::DE,
                "seeded with the given seed"
            );
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(svc.strings_locale_signal().id()),
                "with_available publishes the seed's current handle"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-07 — os_preferred() default-empty provider arm.
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-07 (`locale_service.rs:162-165,:331`): with no provider supplied (every
/// public install path), `os_preferred()` invokes the DEFAULT provider, which
/// yields an EMPTY list. (The non-default provider is not injectable through the
/// public surface, so only the empty arm is reachable.)
#[test]
fn cov_os_preferred_default_is_empty() {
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
            let svc = install_locale_service(Locale::EN_US);
            assert!(
                svc.os_preferred().is_empty(),
                "the default os_preferred provider yields an empty Vec<Locale>"
            );
            // It is genuinely the empty Vec (length 0), not a one-element default.
            assert_eq!(svc.os_preferred().len(), 0);
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-19 — Clone shares the Copy signal handles; re-defaults the provider.
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-19 (`locale_service.rs:355-373`): Clone shares the Copy `current` /
/// `layout_direction` signal handles — a `set_locale` on the clone fires a
/// subscriber registered against the ORIGINAL's `current` (they are the same
/// signal) — clones `available` equal, and re-defaults `os_preferred` to empty.
#[test]
fn cov_clone_shares_signal_handles_clones_available_redefaults_provider() {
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
            let original = install_locale_service_with_available(
                Locale::EN_US,
                vec![Locale::EN_US, Locale::FR],
            );

            // Subscribe against the ORIGINAL's current signal.
            let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_eff = Rc::clone(&seen);
            let orig_current = original.strings_locale_signal();
            let _eff = guarded_effect(move || {
                *seen_eff.borrow_mut() = Some(orig_current.get());
            });
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), Some(Locale::EN_US), "baseline en-US");

            // Clone shares the SAME signal handles.
            let clone = original.clone();
            assert_eq!(
                clone.strings_locale_signal().id(),
                original.strings_locale_signal().id(),
                "clone shares the same `current` slotmap key (SignalId)"
            );
            assert_eq!(
                clone.layout_direction_signal().id(),
                original.layout_direction_signal().id(),
                "clone shares the same `layout_direction` slotmap key (SignalId)"
            );

            // A set_locale on the CLONE fires the subscriber registered on the
            // ORIGINAL (shared signal).
            clone.set_locale(Locale::FR);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                Some(Locale::FR),
                "set_locale on the clone fires the original's subscriber (shared signal)"
            );

            // `available` is cloned equal.
            assert_eq!(
                clone.available(),
                original.available(),
                "clone duplicates the available catalog equal"
            );
            assert_eq!(clone.available(), &[Locale::EN_US, Locale::FR]);

            // The provider re-defaults to empty on the clone.
            assert!(
                clone.os_preferred().is_empty(),
                "clone re-defaults os_preferred to the empty provider"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-18 / C-LS-20 — __reset clears the slot; None-before-install path.
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-20 (`locale_service.rs:48-59`) + C-LS-18 (`:61-81`):
/// `__reset_current_locale_signal_for_test()` clears the global slot to `None`,
/// enabling the `strings_locale_signal() == None`-before-install assertion; after
/// a fresh install the slot is `Some(svc.strings_locale_signal())` again.
#[test]
fn cov_reset_clears_slot_enabling_none_before_install() {
    on_main(|| {
        // Clear whatever a prior test on this worker thread left in the slot.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            strings_locale_signal().is_none(),
            "after __reset the global slot is None (no service installed)"
        );

        // __reset is idempotent / no-op when already cleared.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            strings_locale_signal().is_none(),
            "a second __reset is a no-op — still None"
        );

        // A fresh install re-populates the slot; __reset clears it again.
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = install_locale_service(Locale::EN_US);
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(svc.strings_locale_signal().id()),
                "install re-populates the slot"
            );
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
            assert!(
                strings_locale_signal().is_none(),
                "__reset clears the slot back to None even after an install"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// set_locale INTERNAL flush ownership (bug-hypothesis #3).
// ───────────────────────────────────────────────────────────────────────────

/// C-LS-13 (`locale_service.rs:246-252`) + bug-hypothesis #3: `set_locale` OWNS
/// the trailing `SignalRuntime::flush()`, so the switch is OBSERVABLE by the time
/// it returns — WITHOUT any external flush. The C1 witness adds an external flush
/// after set_locale, so it would NOT catch a dropped INTERNAL flush; this test
/// asserts the subscriber observed the new locale with NO external flush.
#[test]
fn cov_set_locale_owns_internal_flush_no_external_flush_needed() {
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
            let svc = install_locale_service(Locale::EN_US);

            let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_eff = Rc::clone(&seen);
            let current = svc.strings_locale_signal();
            let _eff = guarded_effect(move || {
                *seen_eff.borrow_mut() = Some(current.get());
            });
            // Drain the registration fire WITH an explicit flush (baseline only).
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), Some(Locale::EN_US), "baseline en-US");

            // === Switch with NO external flush — set_locale owns the flush. ===
            svc.set_locale(Locale::AR);
            // Deliberately NO SignalRuntime::flush() here.
            assert_eq!(
                *seen.borrow(),
                Some(Locale::AR),
                "set_locale must own the internal flush: the subscriber observes AR \
                 by the time set_locale returns, with NO external flush. A regression \
                 dropping the trailing flush() would leave this on en-US."
            );

            // And the derived direction recomputed on that same internal flush.
            assert_eq!(
                svc.layout_direction_signal().peek(),
                LayoutDirection::Rtl,
                "the derived layout_direction recomputed to Rtl on set_locale's own flush"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// UNREACHABLE arms — documented + positive control.
// ───────────────────────────────────────────────────────────────────────────

/// POSITIVE CONTROL — ordinary tags switch.
///
/// Seam-(b) fix: `set_locale` no longer re-validates via
/// `unic_langid::LanguageIdentifier` (that re-parse rejected every extension/
/// privateuse tag and silently dropped a valid locale — the defect
/// `red_set_locale_silently_drops_*` pinned). It now accepts every `Locale`
/// value verbatim (geo's strict `FromStr` is the single syntactic validator,
/// `crates/openapp-geo/src/locale.rs:284`; `from_bcp47` degrades malformed input
/// to `EN_US`).
///
/// This test pins that the ordinary forms (language / script / region, no
/// extension) still switch — the fix did not regress the common path. The
/// extension/privateuse half is pinned by `red_set_locale_silently_drops_*`.
#[test]
fn cov_set_locale_accepted_tags_switch_positive_control() {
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
            let svc = install_locale_service(Locale::EN_US);

            // Tags unic-langid's LanguageIdentifier parser accepts (no extension /
            // privateuse section): each must pass step-1 validation and switch.
            let accepted: Vec<Locale> = vec![
                Locale::from_bcp47("fr-CA"),
                Locale::from_bcp47("sr-Cyrl-RS"),
                Locale::from_bcp47("zh-Hant-HK"),
                Locale::AR,
            ];

            for loc in &accepted {
                svc.set_locale(loc.clone());
                // set_locale owns its flush; the switch landed → step-1 did NOT drop.
                assert_eq!(
                    svc.strings_locale_signal().peek(),
                    *loc,
                    "an ordinary canonical tag {:?} must pass step-1 validation and \
                     switch the active locale (it must NOT take the invalid-tag drop \
                     arm)",
                    loc.as_bcp47()
                );
            }
        });
    });
}

/// RED WITNESS — `set_locale` SILENTLY DROPS valid BCP-47 extension/privateuse
/// locales that geo accepts but `unic_langid::LanguageIdentifier` rejects.
///
/// **Pins a genuine production defect (bug-hypothesis #1, empirically confirmed):**
///
/// `crates/openapp-geo/src/locale.rs` `from_bcp47` / `FromStr` accept a Unicode
/// extension tag (`"de-DE-u-ca-gregory"`) and a privateuse tag (`"en-x-private"`)
/// as *syntactically canonical* geo `Locale`s — the geo parser explicitly handles
/// the `-u-`/`-x-` singleton extension section (locale.rs:326-343, `in_extension`).
/// But `LocaleService::set_locale` step-1 (`locale_service.rs:232`) re-validates
/// via `loc.as_bcp47().parse::<LanguageIdentifier>()`, and
/// `unic_langid::LanguageIdentifier` parses ONLY language/script/region/variants —
/// it returns `Err("Invalid subtag")` for ANY extension (`-u-`, `-t-`) or
/// privateuse (`-x-`) section. So `set_locale` takes the invalid-tag DROP arm:
/// it logs a `warn` and RETURNS WITHOUT switching — the active locale is left on
/// whatever it held before, silently.
///
/// This contradicts the documented contract: the doc comment at
/// `locale_service.rs:229-231` claims "The geo `Locale` is already syntactically
/// canonical, but i18n owns the authoritative semantic validation seam" — framing
/// the unic-langid re-check as a *semantic* (unknown-tag) guard over an
/// already-syntactically-valid Locale. It is not: it is a SECOND, STRICTER
/// SYNTACTIC parser that rejects a SUBSET of the syntactically-valid Locales geo
/// produces. A host that constructs `Locale::from_bcp47("de-DE-u-ca-gregory")`
/// (a perfectly valid, common calendar-extension locale) and calls
/// `set_locale` gets a SILENT NO-OP, not a switch — an error-prone surprise.
///
/// # Band-aid-immune observable
///
/// Seeded at AR, then `set_locale(de-DE-u-ca-gregory)`. The contract says the
/// active locale must become `de-DE-u-ca-gregory` (the tag is a valid, distinct
/// locale, not equal to AR, so the step-2 equality gate does not apply). The
/// witness reads `current().peek()` after the switch: it must equal the
/// extension locale. TODAY it stays `AR` (the drop arm fired) → RED.
///
/// # How to GREEN (production fix — NOT applied this phase)
///
/// Either (a) validate via `unic_langid::Locale` (which DOES parse extension +
/// privateuse) instead of `LanguageIdentifier`, or (b) drop the i18n-side
/// re-validation entirely and rely on geo's `FromStr` as the single syntactic
/// validator (the doc's own framing — geo is the syntactic seam, i18n the
/// semantic one — but `LanguageIdentifier` is a syntactic parser, so it is the
/// wrong tool for a "semantic" guard). The fix is the producer's call; this
/// witness only pins the defect.
///
/// # AP#15 — un-`#[ignore]`'d, fails for the right reason, greens only on the fix.
#[test]
fn red_set_locale_silently_drops_valid_extension_and_privateuse_locales() {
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
            // Seed at AR so a successful switch is unambiguously observable (the
            // target locales are not AR, so the step-2 equality gate is irrelevant).
            let svc = install_locale_service(Locale::AR);

            // (1) Unicode `-u-` calendar-extension locale — valid geo Locale.
            let ext = Locale::from_bcp47("de-DE-u-ca-gregory");
            assert_eq!(
                ext.as_bcp47(),
                "de-DE-u-ca-gregory",
                "precondition: geo accepts the extension tag as a canonical Locale"
            );
            svc.set_locale(ext.clone());
            assert_eq!(
                svc.strings_locale_signal().peek(),
                ext,
                "set_locale must switch to the valid `-u-` extension locale \
                 `de-DE-u-ca-gregory`; today it SILENTLY DROPS it (the active locale \
                 stays on the prior value) because unic-langid's LanguageIdentifier \
                 rejects the extension section — RED until the validation seam is \
                 fixed to accept extension/privateuse locales"
            );

            // (2) Privateuse `-x-` locale — also a valid geo Locale, also dropped.
            let pvt = Locale::from_bcp47("en-x-private");
            assert_eq!(
                pvt.as_bcp47(),
                "en-x-private",
                "precondition: geo accepts the privateuse tag as a canonical Locale"
            );
            svc.set_locale(pvt.clone());
            assert_eq!(
                svc.strings_locale_signal().peek(),
                pvt,
                "set_locale must switch to the valid `-x-` privateuse locale \
                 `en-x-private`; today it SILENTLY DROPS it for the same reason — RED \
                 until fixed"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// #6 — direction_for derives from the extension-stripped PREFIX (RTL extension).
// ───────────────────────────────────────────────────────────────────────────

/// RED→GREEN — an RTL extension locale resolves to `Rtl`, not `Ltr`.
///
/// Seam-(b) defect (#6): `direction_for` parsed the RAW tag via
/// `unic_langid::LanguageIdentifier`, which REJECTS every `-u-`/`-t-`/`-x-`
/// extension section. So `ar-u-ca-islamic` (a valid, common Islamic-calendar
/// Arabic locale) failed the parse and took the conservative `Ltr` fallback — an
/// RTL locale laid out LTR. The fix derives the direction from the
/// extension-stripped language-identifier prefix (`ar`), which is RTL.
///
/// Band-aid-immune observable: install the extension locale and read
/// `layout_direction().peek()` (the public observable of `direction_for`). It
/// must be `Rtl`. Before the fix it was `Ltr` (the parse-Err fallback). The
/// companion extension-FREE `ar` already resolves Rtl
/// (`conf_layout_direction_flips_ltr_to_rtl_on_ar`), so this isolates the
/// extension-stripping behavior.
#[test]
fn red_direction_for_rtl_extension_locale_resolves_rtl() {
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
            let islamic = Locale::from_bcp47("ar-u-ca-islamic");
            assert_eq!(
                islamic.as_bcp47(),
                "ar-u-ca-islamic",
                "precondition: geo accepts the RTL extension tag verbatim"
            );
            let svc = install_locale_service(islamic);
            assert_eq!(
                svc.layout_direction_signal().peek(),
                LayoutDirection::Rtl,
                "direction_for must derive Rtl from the extension-stripped prefix `ar`; \
                 before the seam-(b) fix the raw-tag parse failed and it fell to Ltr"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// #2/#3 — the langid/direction paths are TOTAL for strict-invalid geo Locales.
// ───────────────────────────────────────────────────────────────────────────

/// #2/#3 totality — an extlang / grandfathered / 4-char-primary locale (geo
/// accepts these, but `unic_langid::LanguageIdentifier` rejects even their
/// prefix) must NOT panic any LocaleService path. `set_locale` accepts them
/// (geo is the syntactic validator), `layout_direction` recomputes without panic
/// (the parse-Err arm → conservative Ltr), and the locale is stored verbatim.
#[test]
fn cov_locale_service_total_on_strict_invalid_tags() {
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
            let svc = install_locale_service(Locale::EN_US);
            for tag in ["zh-yue", "en-GB-oed", "abcd"] {
                let loc = Locale::from_bcp47(tag);
                assert_eq!(
                    loc.as_bcp47(),
                    tag,
                    "precondition: geo accepts the permissive tag {tag:?} verbatim"
                );
                // set_locale must NOT panic and must store the tag verbatim.
                svc.set_locale(loc.clone());
                assert_eq!(
                    svc.strings_locale_signal().peek(),
                    loc,
                    "set_locale must accept the strict-invalid (but geo-valid) tag {tag:?} \
                     verbatim (no drop, no panic)"
                );
                // layout_direction recomputed without panic; the conservative Ltr
                // fallback applies (none of these are RTL).
                assert_eq!(
                    svc.layout_direction_signal().peek(),
                    LayoutDirection::Ltr,
                    "layout_direction for {tag:?} must recompute (parse-Err → Ltr) without panic"
                );
            }
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// #5 — set_system_preferences is TOTAL over an extension-bearing OS catalog.
// ───────────────────────────────────────────────────────────────────────────

/// #5 totality — `set_system_preferences` re-negotiates over a catalog that
/// CONTAINS extension locales (real `NSLocale.preferredLanguages` shapes) without
/// panicking. Before the negotiation seam-(b) fix, `Candidate::new` parsed the
/// raw tag and PANICKED on the extension section, crashing the C7 OS-locale
/// intake. Now it parses the prefix (so `de-DE-u-ca-gregory` matches like
/// `de-DE`) and is total.
///
/// Card `w5-85` re-pointed the expectation: the active locale is the SERVED
/// preference, so the user's own extension (`-u-ca-islamic`) is kept, and the
/// catalog is still reached through the translator's lookup. An unknown key or
/// an unsupported calendar in the user's extension neither panics nor breaks
/// the catalog lookup, and the formatters stay total over it.
#[test]
fn cov_set_system_preferences_total_over_extension_catalog() {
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
            // Catalog with an extension locale + en-US. (This previously PANICKED
            // inside negotiate via Candidate::new on the `-u-` section.)
            let catalog = vec![Locale::from_bcp47("de-DE-u-ca-gregory"), Locale::EN_US];
            openapp_i18n::install_translator(std::rc::Rc::new(
                openapp_i18n::FluentTranslator::from_static_roots(&[&[
                    ("de-DE-u-ca-gregory", "greeting = Guten Tag\n"),
                    ("en-US", "greeting = Hello\n"),
                ]]),
            ));
            let svc = install_locale_service_with_available(Locale::EN_US, catalog);

            let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_eff = Rc::clone(&seen);
            let current = svc.strings_locale_signal();
            let _eff = guarded_effect(move || {
                *seen_eff.borrow_mut() = Some(current.get());
            });
            SignalRuntime::flush();

            // OS prefers German with a calendar extension — its prefix `de-DE`
            // exact-matches the catalog's `de-DE-u-ca-gregory` prefix, and the
            // SERVED preference (the user's tag, extension included) is active.
            // Then an unsupported calendar and an unknown extension key.
            for tag in [
                "de-DE-u-ca-islamic",
                "de-DE-u-ca-klingon",
                "de-DE-u-xx-yyyy",
            ] {
                let pref = Locale::from_bcp47(tag);
                assert_eq!(
                    pref.as_bcp47(),
                    tag,
                    "geo keeps the extension of {tag} (no degrade)"
                );
                svc.set_system_preferences(std::slice::from_ref(&pref));
                SignalRuntime::flush();
                assert_eq!(
                    *seen.borrow(),
                    Some(pref.clone()),
                    "set_system_preferences must re-negotiate TOTALLY over an extension \
                     catalog (no panic) and activate the SERVED preference {tag} — the \
                     user's extension kept"
                );
                let text =
                    openapp_i18n::translate("greeting", &openapp_i18n::TranslationArgs::new());
                assert_eq!(
                    text, "Guten Tag",
                    "the active {tag} still reads the de-DE-u-ca-gregory catalog"
                );
                let dt = door::date::DateTime::new(
                    door::date::CalendarDate::from_ymd(2026, 3, 4),
                    door::date::Time::from_hms(0, 0, 0),
                );
                let date = door::date::format(&dt, &pref, door::date::DateStyle::Short);
                let number =
                    door::number::format(1234.5, &pref, door::number::NumberOptions::default());
                assert!(
                    !date.is_empty() && !number.is_empty(),
                    "the formatters stay total over {tag}: date {date:?}, number {number:?}"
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

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
