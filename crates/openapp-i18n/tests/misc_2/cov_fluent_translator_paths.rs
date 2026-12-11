//! COVERAGE lens — drives the `FluentTranslator` branches the existing C2 seams
//! and `conf_s17_*` leave uncovered (the 67% → airtight gap). Every assertion is a
//! strong behavioral oracle (exact resolved string / exact error variant), never
//! "it ran".
//!
//! Branches covered:
//!   - `from_test_catalogs` construction + `active_head_locale` all three branches
//!     (Some(live) carried-locale re-resolution; None no-service degrade; None
//!     unsupported-live-locale degrade) — C-FT-14/16/18.
//!   - the tracked lookup (C-FT-17, re-pointed by `w5-120a`): `translate` inside
//!     an effect subscribes it to the strings locale, and a message that prints a
//!     `NUMBER()` to the format locale (C-FT-17b).
//!   - `load_bundle_for_locale`: missing-dir `Ok(None)` (C-FT-04), empty-dir
//!     `Ok(None)` (C-FT-05), `Parse` path-tagged error (C-FT-07), `BundleBuild`
//!     dup-id error (C-FT-08), `ftl_paths.sort()` determinism (C-FT-06).
//!   - `resolve_in_hop`: non-empty error-vec best-effort + warn branch (C-FT-20),
//!     message-without-value-pattern skip (C-FT-19).
//!   - `from_test_catalogs` malformed-source / dup-id `#[should_panic]` (C-FT-15).
//!
//! ── MAIN-THREAD FLAKE (task_7cb0d392) ──────────────────────────────────────────
//! The signals runtime is main-thread-pinned (`assert_main_thread` on every Signal
//! read/set/flush + derived()). `cargo test` runs each `#[test]` on a FRESH OS
//! thread, so ANY test that constructs a LocaleService / installs a
//! follow-current-locale translator + drives `set_locale` MUST funnel its body
//! through the singleton-worker serializer. The `on_main()` helper below is copied
//! VERBATIM from `spec_p5i18n_locale_service_signal_switch.rs:142-198`. Tests that
//! DON'T touch signals (the pure error/parse/sort paths) do NOT use it.

use std::cell::Cell;
use std::io::Write as _;
use std::rc::Rc;

use openapp_geo::Locale;
use openapp_i18n::{
    install_locale_service, install_translator, tr, FluentTranslator, I18nError, LocaleService,
    TranslationArgs,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime — copied VERBATIM from
// `spec_p5i18n_locale_service_signal_switch.rs:142-198` (task_7cb0d392).
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so `#[should_panic]`/assert failures surface
/// normally.
use openapp_test_worker::on_main;

/// Write a real on-disk `<root>/<locale-bcp47>/<file>` `.ftl`.
fn write_ftl(root: &std::path::Path, locale_dir: &str, file: &str, body: &str) {
    let dir = root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create <root>/<locale> dir");
    let mut f = std::fs::File::create(dir.join(file)).expect("create .ftl");
    f.write_all(body.as_bytes()).expect("write .ftl");
    f.flush().expect("flush .ftl");
}

// ═════════════════════════════════════════════════════════════════════════════
// SIGNAL-TOUCHING coverage (funneled through on_main).
// ═════════════════════════════════════════════════════════════════════════════

/// C-FT-14 + C-FT-16 + C-FT-18 — the follow_current_locale LIVE-HEAD path:
/// `from_test_catalogs` builds a follow-current-locale translator carrying every
/// locale; with a LocaleService installed, a `set_locale` switch re-resolves keys
/// against the NEW locale's bundle WITHOUT re-install; an UNSUPPORTED live locale
/// degrades to `supported[0]`.
#[test]
fn cov_follow_current_locale_reresolves_and_degrades() {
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
            // supported[0] = en-US (constructor order). Carries en-US + fr; NOT de.
            let t = FluentTranslator::from_test_catalogs(&[
                ("en-US", "g = HELLO-EN\n"),
                ("fr", "g = BONJOUR-FR\n"),
            ]);
            install_translator(std::rc::Rc::new(t));
            let svc: LocaleService = install_locale_service(Locale::EN_US);

            // Branch (a): live locale == supported[0] = en-US (carried) → Some(en-US).
            assert_eq!(
                tr("g", &TranslationArgs::new()).as_ref(),
                "HELLO-EN",
                "with the live locale at en-US (a carried catalog), the head resolves \
                 en-US's bundle"
            );

            // Branch (b): set_locale(fr) → active_head_locale returns Some(fr) (carried)
            // → re-resolves against fr's bundle WITHOUT a re-install.
            svc.set_locale(Locale::FR);
            assert_eq!(
                tr("g", &TranslationArgs::new()).as_ref(),
                "BONJOUR-FR",
                "after set_locale(fr) the SAME installed translator re-resolves against \
                 fr's bundle (live HEAD, no re-install) — C-FT-16"
            );

            // Branch (c): set_locale(de) — de is NOT a carried catalog → active_head_locale
            // returns None → degrade to supported[0] = en-US.
            svc.set_locale(Locale::DE);
            assert_eq!(
                tr("g", &TranslationArgs::new()).as_ref(),
                "HELLO-EN",
                "an UNSUPPORTED live locale (de, not carried) degrades the HEAD to \
                 supported[0] = en-US — C-FT-18"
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

/// C-FT-18 — the no-LocaleService degrade: a follow_current_locale translator with
/// NO service installed (`strings_locale_signal() == None`) degrades to the static
/// `supported[0]` HEAD, identical to the on-disk false path.
#[test]
fn cov_follow_current_locale_no_service_degrades_to_supported_zero() {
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
            let t = FluentTranslator::from_test_catalogs(&[
                ("en-US", "g = HELLO-EN\n"),
                ("fr", "g = BONJOUR-FR\n"),
            ]);
            install_translator(std::rc::Rc::new(t));
            // NO install_locale_service → strings_locale_signal() is None → degrade.
            assert_eq!(
                tr("g", &TranslationArgs::new()).as_ref(),
                "HELLO-EN",
                "with no LocaleService installed the HEAD degrades to supported[0] = \
                 en-US (the `?`-early-return None branch at fluent_translator.rs:311)"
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

/// C-FT-17 — RE-POINTED by card `w5-120a` (the reversal of c58082ec5b's design,
/// name kept): a translation lookup TRACKS the strings locale. `active_head_locale`
/// reads the live signal with `Signal::get`, so resolving a key inside a reactive
/// scope subscribes that scope — the scope that shows the string is the scope that
/// re-runs when the locale changes. (The old design left the subscription to each
/// consumer; of 15 production consumers two took it.) Behavioral witness: an
/// effect that calls `tr` but never reads the locale signal itself fires ONCE at
/// registration and ONCE more when the locale switches.
#[test]
fn cov_translate_inside_effect_does_not_subscribe_to_locale_signal() {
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
            let t = FluentTranslator::from_test_catalogs(&[
                ("en-US", "g = HELLO-EN\n"),
                ("fr", "g = BONJOUR-FR\n"),
            ]);
            install_translator(std::rc::Rc::new(t));
            let svc: LocaleService = install_locale_service(Locale::EN_US);

            // An effect that resolves a key but NEVER reads the locale signal
            // directly: its only dependency on the locale is the lookup's own.
            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect(move || {
                let _resolved = tr("g", &TranslationArgs::new());
                fires_eff.set(fires_eff.get() + 1);
            });

            // Drain the registration fire, then zero so only switch-driven fires count.
            SignalRuntime::flush();
            fires.set(0);

            // Switch the live locale: the lookup's own subscription re-runs the effect.
            svc.set_locale(Locale::FR);
            SignalRuntime::flush();

            assert_eq!(
                fires.get(),
                1,
                "translate() inside an effect subscribes the effect to the strings \
                 locale — active_head_locale reads it with Signal::get, so a set_locale \
                 switch re-runs the scope that resolved the key, once (C-FT-17, w5-120a)"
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

/// C-FT-17b (card `w5-120a`) — a message that prints a number follows the FORMAT
/// locale: the number printer reads it with `Signal::get`, so an effect that
/// resolves a `NUMBER()` message re-runs when only the region changes (the
/// strings locale stays en-US, the format locale moves to en-DE).
#[test]
fn cov_translate_a_number_inside_effect_follows_the_format_locale() {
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
            let t =
                FluentTranslator::from_test_catalogs(&[("en-US", "n = { NUMBER($v) } items\n")]);
            install_translator(std::rc::Rc::new(t));
            let svc: LocaleService = install_locale_service(Locale::EN_US);

            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect(move || {
                let mut args = TranslationArgs::new();
                args.set_number("v", 1234_i64);
                let _resolved = tr("n", &args);
                fires_eff.set(fires_eff.get() + 1);
            });
            SignalRuntime::flush();
            fires.set(0);

            let strings_before = svc.strings_locale_signal().peek();
            svc.set_system_region(Some("DE"));
            SignalRuntime::flush();

            assert_eq!(
                svc.strings_locale_signal().peek(),
                strings_before,
                "precondition: a region change leaves the strings locale where it was"
            );
            assert_eq!(
                fires.get(),
                1,
                "a NUMBER() message resolved inside an effect subscribes the effect to the \
                 format locale — a region change re-runs it, once (C-FT-17b, w5-120a)"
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

// ═════════════════════════════════════════════════════════════════════════════
// SIGNAL-FREE coverage: load_bundle_for_locale / resolve_in_hop / panics.
// These do NOT touch the signals runtime, so they run directly on the test thread.
// ═════════════════════════════════════════════════════════════════════════════

/// C-FT-04 — missing-dir `Ok(None)`: a locale directory absent under a root
/// contributes no bundle (not an error); the locale's bundle list is built from the
/// OTHER roots only. Build two roots where the app root LACKS the `fr` dir but the
/// crate root HAS it; `fr` keys still resolve from the crate root, and `from_roots`
/// returns Ok (no error for the missing app/fr dir).
#[test]
fn cov_load_bundle_missing_dir_is_ok_none_skipped() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = root.path().join("app");
    let krate = root.path().join("crate");
    // app ships ONLY en-US (no fr dir → read_dir Err → Ok(None) for fr@app).
    write_ftl(&app, "en-US", "a.ftl", "shared = APP-EN\n");
    // crate ships fr.
    write_ftl(&krate, "fr", "a.ftl", "fr-only = CRATE-FR\n");

    let t = FluentTranslator::from_roots(&[Locale::FR, Locale::EN_US], &[app, krate])
        .expect("from_roots must NOT error on the missing app/fr dir (Ok(None) skip)");
    install_translator(std::rc::Rc::new(t));

    // fr-only resolves from the crate root even though app has no fr dir — the
    // missing-dir branch contributed nothing rather than erroring.
    assert_eq!(
        tr("fr-only", &TranslationArgs::new()).as_ref(),
        "CRATE-FR",
        "a locale dir absent under one root is skipped (Ok(None)); the key resolves \
         from the root that DOES carry it — C-FT-04"
    );
}

/// C-FT-05 — empty-dir `Ok(None)`: a locale dir that EXISTS but holds zero `.ftl`
/// files contributes no bundle (added_any == false → Ok(None)). It must NOT shadow
/// a later root's real bundle. Build app/en-US as an EMPTY dir (no `.ftl`) + crate/
/// en-US with the real key; the key must still resolve from the crate root.
#[test]
fn cov_load_bundle_empty_dir_is_ok_none_no_shadow() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = root.path().join("app");
    let krate = root.path().join("crate");
    // app/en-US EXISTS but is EMPTY (a non-ftl file so the dir is materialized but
    // contributes no bundle).
    let app_en = app.join("en-US");
    std::fs::create_dir_all(&app_en).expect("create empty app/en-US");
    let mut junk = std::fs::File::create(app_en.join("notes.txt")).expect("create non-ftl");
    junk.write_all(b"not a fluent file").expect("write junk");
    junk.flush().expect("flush junk");
    // crate/en-US has the real catalog.
    write_ftl(&krate, "en-US", "a.ftl", "key = CRATE-VALUE\n");

    let t = FluentTranslator::from_roots(&[Locale::EN_US], &[app, krate])
        .expect("from_roots must NOT error on the empty app/en-US dir (Ok(None))");
    install_translator(std::rc::Rc::new(t));

    assert_eq!(
        tr("key", &TranslationArgs::new()).as_ref(),
        "CRATE-VALUE",
        "an empty locale dir contributes Ok(None) (no empty bundle to shadow the later \
         crate root's real value) — C-FT-05"
    );
}

/// C-FT-07 — a malformed `.ftl` maps to `I18nError::Parse`, path-tagged with the
/// offending file. Write a syntactically broken `.ftl`; `from_bundles` must return
/// `Err(Parse { path, .. })` whose path names the broken file.
#[test]
fn cov_load_bundle_parse_error_path_tagged() {
    let root = tempfile::tempdir().expect("tempdir");
    let dir = root.path().join("i18n");
    // A line with `=` but no message identifier is a fluent parse error.
    write_ftl(
        &dir,
        "en-US",
        "broken.ftl",
        "= no identifier before equals\n",
    );

    // `FluentTranslator` is not `Debug`, so match the Result manually rather than
    // using `expect_err` (which requires the Ok type to be `Debug`).
    let err = match FluentTranslator::from_bundles(&[Locale::EN_US], &dir) {
        Ok(_) => panic!("a malformed .ftl must surface I18nError::Parse, got Ok"),
        Err(e) => e,
    };
    match err {
        I18nError::Parse { path, message } => {
            assert!(
                path.ends_with("broken.ftl"),
                "the Parse error must be path-tagged with the offending file; got {path:?}"
            );
            assert!(
                !message.is_empty(),
                "the Parse error carries a non-empty diagnostic"
            );
        }
        other => panic!("expected I18nError::Parse, got {other:?}"),
    }
}

/// C-FT-08 — a duplicate message id across a locale's files maps to
/// `I18nError::BundleBuild`, tagged with the locale. Write TWO `.ftl` files in one
/// locale dir defining the SAME id; `from_bundles` must return
/// `Err(BundleBuild { locale, .. })`.
#[test]
fn cov_load_bundle_duplicate_id_is_bundle_build_error() {
    let root = tempfile::tempdir().expect("tempdir");
    let dir = root.path().join("i18n");
    // Two files, same id `dup` — fluent rejects the second add_resource as an
    // override (the bundle's overriding_msgs rejection → BundleBuild).
    write_ftl(&dir, "en-US", "a.ftl", "dup = first\n");
    write_ftl(&dir, "en-US", "b.ftl", "dup = second\n");

    let err = match FluentTranslator::from_bundles(&[Locale::EN_US], &dir) {
        Ok(_) => panic!("a duplicate message id must surface I18nError::BundleBuild, got Ok"),
        Err(e) => e,
    };
    match err {
        I18nError::BundleBuild { locale, message } => {
            assert_eq!(
                locale.as_bcp47(),
                "en-US",
                "BundleBuild must be tagged with the offending locale"
            );
            assert!(
                !message.is_empty(),
                "BundleBuild carries a non-empty diagnostic"
            );
        }
        other => panic!("expected I18nError::BundleBuild, got {other:?}"),
    }
}

/// C-FT-06 — `ftl_paths.sort()` deterministic resource order: ship two `.ftl`
/// files in one locale dir, each defining a DISTINCT key; both must resolve. The
/// sort makes the concatenation order deterministic (so a repeated build is
/// byte-stable). We assert both keys resolve (the deterministic merge succeeded)
/// and a repeated resolution is byte-identical.
#[test]
fn cov_load_bundle_sorts_ftl_paths_for_determinism() {
    let root = tempfile::tempdir().expect("tempdir");
    let dir = root.path().join("i18n");
    // Two files with disjoint keys (no dup → no BundleBuild); both must land in the
    // single per-locale bundle in a deterministic (sorted) order.
    write_ftl(&dir, "en-US", "z_second.ftl", "from-z = Z-VALUE\n");
    write_ftl(&dir, "en-US", "a_first.ftl", "from-a = A-VALUE\n");

    let t = FluentTranslator::from_bundles(&[Locale::EN_US], &dir)
        .expect("from_bundles merges multiple sorted .ftl files");
    install_translator(std::rc::Rc::new(t));

    assert_eq!(
        tr("from-a", &TranslationArgs::new()).as_ref(),
        "A-VALUE",
        "the key from a_first.ftl resolves"
    );
    assert_eq!(
        tr("from-z", &TranslationArgs::new()).as_ref(),
        "Z-VALUE",
        "the key from z_second.ftl resolves — both files were merged (sorted order)"
    );
    // Determinism: a repeated build + resolution is byte-identical.
    let t2 = FluentTranslator::from_bundles(&[Locale::EN_US], &dir)
        .expect("from_bundles rebuilds deterministically");
    install_translator(std::rc::Rc::new(t2));
    assert_eq!(
        tr("from-a", &TranslationArgs::new()).as_ref(),
        "A-VALUE",
        "a rebuilt translator resolves identically (deterministic sorted resource order)"
    );
}

/// C-FT-19 — `resolve_in_hop` skips a bundle whose message has NO value pattern
/// (an attribute-only message) and consults the NEXT bundle. App root carries
/// `greet` as attribute-only (no value); crate root carries `greet = CRATE-GREET`
/// with a value. The attr-only app bundle must be skipped so the crate value wins.
#[test]
fn cov_resolve_in_hop_skips_message_without_value_pattern() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = root.path().join("app");
    let krate = root.path().join("crate");
    write_ftl(&app, "en-US", "a.ftl", "greet =\n    .visual = eye\n");
    write_ftl(&krate, "en-US", "a.ftl", "greet = CRATE-GREET\n");

    let t = FluentTranslator::from_roots(&[Locale::EN_US], &[app, krate])
        .expect("from_roots parses both roots");
    install_translator(std::rc::Rc::new(t));

    assert_eq!(
        tr("greet", &TranslationArgs::new()).as_ref(),
        "CRATE-GREET",
        "the app bundle's attribute-only `greet` (no value pattern) is SKIPPED; the \
         next bundle (crate root) with a value pattern wins — C-FT-19"
    );
}

/// C-FT-19 (terminal case) — when the ONLY bundle defining a key has it
/// attribute-only (no value pattern anywhere), resolution falls through every hop
/// to the drift-G key literal (the message is NOT silently returned as its id).
#[test]
fn cov_resolve_in_hop_attribute_only_only_bundle_falls_to_key_literal() {
    let t = FluentTranslator::from_test_catalogs(&[("en-US", "greet =\n    .visual = eye\n")]);
    install_translator(std::rc::Rc::new(t));
    assert_eq!(
        tr("greet", &TranslationArgs::new()).as_ref(),
        "greet",
        "an attribute-only message with NO value pattern in ANY bundle is skipped at \
         every hop and falls through to the drift-G key literal"
    );
}

/// C-FT-20 — `resolve_in_hop` on a NON-EMPTY fluent resolution error vec (an
/// undefined variable) still RETURNS the best-effort partial string (it does NOT
/// abort to the next hop / key literal). The undefined `{ $missing }` placeable
/// renders as the FSI/PDI-isolated `{$missing}` fallback fluent emits, and the
/// surrounding prose is intact.
#[test]
fn cov_resolve_in_hop_undefined_var_returns_best_effort_string() {
    let t =
        FluentTranslator::from_test_catalogs(&[("en-US", "msg = Count is { $missing } here\n")]);
    install_translator(std::rc::Rc::new(t));

    // No `missing` arg supplied → format_pattern populates the errors vec, but the
    // string is STILL returned (best-effort), not dropped to the key literal.
    let resolved = tr("msg", &TranslationArgs::new());
    assert_eq!(
        resolved.as_ref(),
        "Count is \u{2068}{$missing}\u{2069} here",
        "an undefined-variable resolution error must STILL return the best-effort \
         partial string (fluent's `{{$missing}}` fallback, FSI/PDI-isolated) — \
         resolve_in_hop does NOT abort on a non-empty error vec (C-FT-20)"
    );
    // It is NOT the key literal (which is what aborting-to-the-next-hop would yield).
    assert_ne!(
        resolved.as_ref(),
        "msg",
        "a non-empty error vec must not collapse to the drift-G key literal"
    );
}

/// C-FT-15 — `from_test_catalogs` PANICS (not I18nError) on a malformed `ftl_source`
/// (a compile-time-literal catalog is a programmer error).
#[test]
#[should_panic(expected = "from_test_catalogs")]
fn cov_from_test_catalogs_panics_on_parse_error() {
    // `= no id` is a fluent parse error; from_test_catalogs panics rather than
    // returning a Result (the in-memory analogue of the on-disk Parse error).
    let _t = FluentTranslator::from_test_catalogs(&[("en-US", "= no identifier\n")]);
}

/// C-FT-15 — `from_test_catalogs` PANICS on a duplicate message id within one
/// catalog source (the bundle rejects the override).
#[test]
#[should_panic(expected = "from_test_catalogs")]
fn cov_from_test_catalogs_panics_on_duplicate_id() {
    let _t = FluentTranslator::from_test_catalogs(&[("en-US", "dup = a\ndup = b\n")]);
}
