//! §17 CONFORMANCE — `LocaleService` signal holder
//! (`crates/openapp-i18n/src/locale_service.rs`).
//!
//! SPEC-conformance witnesses for the active-locale signal service. Each `#[test]`
//! carries a `/// DOC:` anchor and GREEN-asserts the documented contract THROUGH
//! THE PUBLIC SURFACE — never reaching into private fields. Per the openapp-model
//! idiom (`crates/openapp-model/tests/misc_7/conf_s3_3_6_selection.rs`): assert the
//! *behavioral consequence* observed inside the production signal graph (a spy
//! effect/derived readback), or via the public accessors / free fns.
//!
//! Authoritative spec anchors:
//!   - `docs/I18N.md` §4 (locale negotiation + `LocaleService` trait shape:
//!     `current`/`os_preferred`/`available`/`negotiate`/`set_locale`), §6 (BiDi).
//!   - `docs/CRATES.md:3064-3070` (LocaleService block), `:3132` (negotiation
//!     determinism).
//!   - `docs/ARCHITECTURE.md` §17 (Internationalization & BiDi).
//!   - `docs/build/Phase5.0-i18n/DECISIONS.md` D-C1-1 (concrete struct not trait),
//!     D-C1-2 (i18n is the authoritative validation seam), D-C1-3 (layout_direction
//!     data-free via unic-langid character_direction).
//!
//! MAIN-THREAD: the openapp-signals runtime is main-thread-pinned
//! (`assert_main_thread` on every Signal read/set/flush + `derived()`). cargo runs
//! each `#[test]` on a FRESH OS thread, so every test that constructs a Signal /
//! LocaleService / drives a switch MUST funnel its body through the singleton
//! `on_main` worker serializer (copied verbatim from
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs:142-198`,
//! task_7cb0d392). `__reset_current_locale_signal_for_test()` is called between
//! install-bearing tests so a later test never reads a handle over a dropped scope.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Locale};
use openapp_i18n::{
    install_locale_service, install_locale_service_with_available, publish_locale_service,
    strings_locale_signal,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime — copied VERBATIM from
// `spec_p5i18n_locale_service_signal_switch.rs:142-198`. The signals runtime is
// main-thread-pinned; `cargo test` spawns a fresh OS thread per `#[test]`, so we
// route every test body through ONE singleton worker thread. HARNESS-thread
// detail only — it changes nothing about what the assertions observe.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// C-LS-08 / C-LS-09 / C-LS-10 — set_system_preferences (C7 PUSH re-negotiation).
// ───────────────────────────────────────────────────────────────────────────

/// DOC: `crates/openapp-i18n/src/locale_service.rs:193-202` (C-LS-08) +
/// `docs/I18N.md:142-147` (OS LocaleChanged re-fires negotiation) +
/// `docs/CRATES.md:3132` (negotiation determinism). `set_system_preferences`
/// re-runs RFC-4647 `negotiate(prefs, &available, None)` and writes the winner
/// onto `current`, driving the same reactive graph a `set_locale` switch does — a
/// pref list that negotiates to a DIFFERENT available locale switches the active
/// locale, observed INSIDE a subscribed effect.
#[test]
fn conf_set_system_preferences_renegotiates_and_switches_through_signal_graph() {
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
            // Multi-locale catalog so negotiation has a non-trivial target.
            let service = install_locale_service_with_available(
                Locale::EN_US,
                vec![Locale::EN_US, Locale::FR, Locale::AR],
            );

            // Spy effect on the active-locale signal (subscribes by reading it).
            let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_eff = Rc::clone(&seen);
            let current = service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                *seen_eff.borrow_mut() = Some(current.get());
            });
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                Some(Locale::EN_US),
                "seeded en-US baseline before the OS push"
            );

            // === C7 PUSH: OS now prefers French (exact match in the catalog). ===
            service.set_system_preferences(&[Locale::FR]);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                Some(Locale::FR),
                "set_system_preferences([fr]) re-negotiates to the available fr and \
                 switches the active locale through the production signal graph"
            );
        });
    });
}

/// DOC: `crates/openapp-i18n/src/locale_service.rs:198-201` (C-LS-09) — the
/// re-negotiation is EQUALITY-GATED on the winner vs `current.peek()`:
/// `Signal::set` does not memoize, so a no-op re-negotiation (OS fires
/// LocaleChanged with the same effective locale) must NOT spuriously re-fire
/// active-locale subscribers.
#[test]
fn conf_set_system_preferences_same_winner_does_not_refire() {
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
            let service =
                install_locale_service_with_available(Locale::FR, vec![Locale::EN_US, Locale::FR]);

            // Count every subscriber fire.
            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let current = service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                let _ = current.get();
                fires_eff.set(fires_eff.get() + 1);
            });
            SignalRuntime::flush();
            fires.set(0); // zero out the registration fire

            // Re-negotiate to the SAME winner (fr is already active).
            service.set_system_preferences(&[Locale::FR]);
            SignalRuntime::flush();

            assert_eq!(
                fires.get(),
                0,
                "a re-negotiation whose winner equals the current locale must be \
                 equality-gated and NOT re-fire the subscriber (Signal::set does \
                 not memoize — the gate lives in set_system_preferences)"
            );
        });
    });
}

/// DOC: `crates/openapp-i18n/src/locale_service.rs:190-197` (C-LS-10) +
/// `docs/I18N.md:139-140` (rule-5 en-US final fallback). An EMPTY pref slice
/// negotiates the rule-5 en-US final fallback (app_default is None at this seam);
/// from a non-en-US current the equality gate then switches to en-US.
#[test]
fn conf_set_system_preferences_empty_prefs_falls_back_to_en_us_rule5() {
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
            // Active locale is AR; no en-US-language match for [] so rule-5 fires.
            let service =
                install_locale_service_with_available(Locale::AR, vec![Locale::AR, Locale::FR]);

            let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_eff = Rc::clone(&seen);
            let current = service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                *seen_eff.borrow_mut() = Some(current.get());
            });
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), Some(Locale::AR), "seeded ar baseline");

            // === Empty OS prefs → rule-5 en-US (no app default at this seam). ===
            service.set_system_preferences(&[]);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                Some(Locale::EN_US),
                "empty prefs negotiate rule-5 en-US; from a non-en-US current the \
                 equality gate switches to en-US"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-03 — layout_direction is a DERIVED + MEMOIZED signal off `current`.
// ───────────────────────────────────────────────────────────────────────────

/// DOC: `crates/openapp-i18n/src/locale_service.rs:142-153,:319-322` (C-LS-03) +
/// `docs/CRATES.md:3181` + D-C1-3. `layout_direction` is a DERIVED signal off
/// `current`, MEMOIZED on `PartialEq`: en→fr (Ltr→Ltr) must NOT re-fire the
/// direction subscriber, while the LOCALE subscriber DOES fire (proving the
/// derived's PartialEq memo). The companion en→ar flip is asserted in
/// `conf_layout_direction_flips_ltr_to_rtl_on_ar`.
#[test]
fn conf_layout_direction_memoized_no_flip_does_not_refire() {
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
            let service = install_locale_service(Locale::EN_US);

            // Subscriber on the LOCALE signal — must fire on en→fr.
            let loc_fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let loc_fires_eff = Rc::clone(&loc_fires);
            let current = service.strings_locale_signal();
            let _eff_loc = guarded_effect(move || {
                let _ = current.get();
                loc_fires_eff.set(loc_fires_eff.get() + 1);
            });

            // Subscriber on the DERIVED DIRECTION signal — must NOT fire on a
            // no-flip (Ltr→Ltr) switch.
            let dir_fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let dir_fires_eff = Rc::clone(&dir_fires);
            let direction = service.layout_direction_signal();
            let _eff_dir = guarded_effect(move || {
                let _ = direction.get();
                dir_fires_eff.set(dir_fires_eff.get() + 1);
            });

            SignalRuntime::flush();
            loc_fires.set(0);
            dir_fires.set(0);

            // === en → fr: locale changes, direction stays Ltr. ===
            service.set_locale(Locale::FR);
            SignalRuntime::flush();

            assert_eq!(
                loc_fires.get(),
                1,
                "the LOCALE subscriber must fire once on en→fr (the value changed)"
            );
            assert_eq!(
                dir_fires.get(),
                0,
                "the DERIVED layout_direction subscriber must NOT re-fire on a \
                 no-flip Ltr→Ltr switch — derived is memoized on PartialEq"
            );
        });
    });
}

/// DOC: `crates/openapp-i18n/src/locale_service.rs:266-276,:319-322` (C-LS-03 /
/// C-LS-04). The complementary half of the memo contract: en→ar DOES flip the
/// derived direction Ltr→Rtl, observed inside a spy effect on the derived signal.
#[test]
fn conf_layout_direction_flips_ltr_to_rtl_on_ar() {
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
            let service = install_locale_service(Locale::EN_US);

            let seen_dir: Rc<Cell<Option<LayoutDirection>>> = Rc::new(Cell::new(None));
            let seen_dir_eff = Rc::clone(&seen_dir);
            let direction = service.layout_direction_signal();
            let _eff_dir = guarded_effect(move || {
                seen_dir_eff.set(Some(direction.get()));
            });
            SignalRuntime::flush();
            assert_eq!(
                seen_dir.get(),
                Some(LayoutDirection::Ltr),
                "seeded en-US direction is Ltr"
            );

            // === en → ar: a genuine Ltr→Rtl flip. ===
            service.set_locale(Locale::AR);
            SignalRuntime::flush();
            assert_eq!(
                seen_dir.get(),
                Some(LayoutDirection::Rtl),
                "en→ar must flip the derived layout_direction to Rtl"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-04 — direction_for is data-free; enumerated over the documented locales.
// ───────────────────────────────────────────────────────────────────────────

/// DOC: `crates/openapp-i18n/src/locale_service.rs:266-276` (C-LS-04) + D-C1-3 +
/// `docs/I18N.md:178-185`. `direction_for` maps a Locale to its base reading
/// direction data-free via unic-langid `character_direction()`: ar→Rtl;
/// en-US/fr/de/ja→Ltr; a TTB script (Mongolian `mn-Mong`) collapses to Ltr; and
/// the result is NEVER `Auto`. Asserted via `layout_direction()` after each
/// install (the public observable of `direction_for`).
#[test]
fn conf_direction_for_enumerated_ltr_rtl_ttb_never_auto() {
    // (locale, expected direction) — exact behavioral enumeration.
    let cases: Vec<(Locale, LayoutDirection)> = vec![
        (Locale::EN_US, LayoutDirection::Ltr),
        (Locale::FR, LayoutDirection::Ltr),
        (Locale::DE, LayoutDirection::Ltr),
        (Locale::JA, LayoutDirection::Ltr),
        (Locale::AR, LayoutDirection::Rtl),
        // TTB script (Mongolian, traditional). unic-langid maps `Mong` → TTB;
        // direction_for collapses TTB → Ltr (the framework lays out horizontally).
        (Locale::from_bcp47("mn-Mong"), LayoutDirection::Ltr),
    ];

    on_main(move || {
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
            for (loc, expected) in &cases {
                let service = install_locale_service(loc.clone());
                let dir = service.layout_direction_signal().peek();
                assert_eq!(
                    dir,
                    *expected,
                    "direction_for({:?}) must be {:?}",
                    loc.as_bcp47(),
                    expected
                );
                // C-LS-04 / D-C1-3: the derived direction is NEVER Auto.
                assert_ne!(
                    dir,
                    LayoutDirection::Auto,
                    "direction_for must never yield Auto (resolved upstream at the \
                     App layer) for {:?}",
                    loc.as_bcp47()
                );
            }
            // Sanity: the TTB locale really did carry the Mong script (so the TTB
            // arm — not a degraded en-US — was the path under test).
            assert_eq!(
                Locale::from_bcp47("mn-Mong").script(),
                "Mong",
                "the TTB probe locale must retain its Mongolian script subtag"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// C-LS-16 / C-LS-17 / C-LS-18 — the process-global slot contract.
// ───────────────────────────────────────────────────────────────────────────

/// DOC: `crates/openapp-i18n/src/locale_service.rs:61-81,:335-353` (C-LS-16 /
/// C-LS-18) + `docs/CRATES.md:3070`. `publish_locale_service(&svc)` records
/// `svc.current` into the global slot, and `strings_locale_signal()` then returns
/// the IDENTICAL handle `svc.strings_locale_signal()` returns (same slotmap key) — proven by a
/// `set_locale` on the service being observed through the GLOBAL handle.
#[test]
fn conf_publish_locale_service_publishes_identical_handle() {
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
            // Build a service WITHOUT publishing... except every install publishes.
            // Re-reset so the slot is None, then publish explicitly.
            let service = install_locale_service(Locale::EN_US);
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
                "slot must be cleared before the explicit publish under test"
            );

            publish_locale_service(&service);

            // The published handle is the SAME slotmap key as current() — compared
            // by the opaque structural `SignalId` (Signal<T> is not PartialEq).
            let published = strings_locale_signal().expect("slot holds a handle after publish");
            assert_eq!(
                published.id(),
                service.strings_locale_signal().id(),
                "strings_locale_signal() must return the IDENTICAL handle current() \
                 returns (same Copy slotmap key / SignalId)"
            );

            // Behavioral proof of identity: a switch on the service is observed
            // through the GLOBAL handle.
            service.set_locale(Locale::AR);
            SignalRuntime::flush();
            assert_eq!(
                published.peek(),
                Locale::AR,
                "the published global handle reflects a set_locale on the service \
                 (it is the same signal)"
            );
        });
    });
}

/// DOC: `crates/openapp-i18n/src/locale_service.rs:32-45,:324-326,:341-345`
/// (C-LS-17). The global slot is REPLACEABLE — the last installed/published
/// service wins (mirrors install_translator): publishing service B over A leaves
/// the slot holding B's handle, while each service's `current()` still returns
/// ITS OWN handle.
#[test]
fn conf_global_slot_is_replaceable_last_wins() {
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
            let svc_a = install_locale_service(Locale::EN_US);
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(svc_a.strings_locale_signal().id()),
                "installing A publishes A's handle"
            );

            let svc_b = install_locale_service(Locale::FR);
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(svc_b.strings_locale_signal().id()),
                "installing B over A makes the slot hold B's handle (last-wins)"
            );

            // Each service still returns its OWN distinct handle.
            assert_ne!(
                svc_a.strings_locale_signal().id(),
                svc_b.strings_locale_signal().id(),
                "A and B are distinct signals; current() is per-service, not the \
                 global slot"
            );

            // And publish_locale_service(A) flips the slot back to A (replaceable).
            publish_locale_service(&svc_a);
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(svc_a.strings_locale_signal().id()),
                "re-publishing A makes A the global handle again (replaceable)"
            );
        });
    });
}
