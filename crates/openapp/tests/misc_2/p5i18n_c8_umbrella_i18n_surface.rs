//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — Phase5.0-i18n card C8 (umbrella i18n surface)        ║
//! ╠══════════════════════════════════════════════════════════════════════╣
//! ║  EXPECTED TO FAIL until Phase5.0-i18n C8 (widget string-migration +     ║
//! ║  number/locale.rs retirement + umbrella i18n re-export) lands.          ║
//! ║                                                                         ║
//! ║  DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or      ║
//! ║  invert its assertions. It is an un-`#[ignore]`'d, falsifiable          ║
//! ║  acceptance gate that flips GREEN only when the real production wiring  ║
//! ║  lands (AP#18 revert-replay: reverting the C8c `pub use` + the :742     ║
//! ║  `Locale` identity flip must re-RED it by compile failure).             ║
//! ║                                                                         ║
//! ║  Registry: docs/build/Phase5.0-i18n/INDEX.md (card C8); design inputs   ║
//! ║  docs/build/Phase5.0-i18n/DECISIONS.md (Q1 geo-`Locale` home, Q4 bridge)║
//! ║  and docs/build/I18N_BUILDOUT_BLAST_RADIUS.md entry C8.                 ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What this witness pins (band-aid-immune; AP#15)
//!
//! C8 is the LAST Wave-A card: it retires the v0.1 numeric `Locale`
//! stand-in (`crates/openapp-widgets/src/number/locale.rs`), migrates the
//! widget string literals to `tr!`, and exposes the whole `openapp-i18n`
//! user surface through the umbrella so app code writes `use openapp::tr;`
//! / `openapp::LocaleService` / `openapp::Locale` and never reaches a
//! sub-crate (the v0.1 stable boundary is the umbrella crate alone —
//! ARCH §3 + SA24/SA25, and the SA24 umbrella-reachability ledger).
//!
//! This is the umbrella-surface SEAM precedent (sibling:
//! `tests/seam_async_umbrella_surface.rs`): **compilation IS the
//! assertion**, plus one runtime spy that proves the locale `Signal`
//! actually fires through the re-exported `LocaleService` surface.
//!
//! Three mutation-resistant channels — none greenable by a band-aid:
//!
//!   (a) TYPE IDENTITY. The fn-coercion in
//!       `umbrella_locale_is_the_geo_locale_item` names BOTH crate paths
//!       in one signature — `openapp_geo::Locale -> openapp::Locale` and
//!       its inverse. It compiles ONLY when `openapp::Locale` and
//!       `openapp_geo::Locale` are the SAME `DefId`. Today `openapp::
//!       Locale` re-exports the `openapp-widgets` 3-variant stand-in enum
//!       (`crates/openapp/src/lib.rs:742`), a DISTINCT type from the (not-
//!       yet-existent) `openapp_geo::Locale` carrier — so this coercion is
//!       a hard type error. It CANNOT be greened by re-pointing `openapp::
//!       Locale` at some third type: both directions name the geo path
//!       explicitly, pinning the Q1 decision (canonical `Locale` homed in
//!       `openapp-geo`, re-exported geo → i18n → umbrella).
//!
//!   (b) END-TO-END RESOLVE + LIVE SIGNAL. `umbrella_tr_resolves_through_
//!       installed_translator_and_locale_signal_fires` installs a
//!       translator + a `LocaleService` via the umbrella
//!       (`openapp::install_translator` / `openapp::install_locale_
//!       service`), subscribes a spy `AtomicBool` to `LocaleService::
//!       current()` through the umbrella-re-exported `openapp::effect`,
//!       resolves a key with the umbrella `openapp::tr!` macro, then flips
//!       the locale via `openapp::LocaleService::set_locale` and asserts
//!       BOTH (1) the spy fired (the `current` `Signal` propagated through
//!       the re-exported surface) AND (2) the re-resolved string changed
//!       (the translator actually re-ran against the new locale). A return
//!       value / trace proxy would not survive: the observable is a real
//!       `AtomicBool` write driven by `Signal::set` plus a real
//!       `String` inequality from the production resolve path.
//!
//!   (c) PRELUDE REACHABILITY. `umbrella_i18n_prelude_reachable` resolves
//!       the canonical i18n user surface (`tr!`, `Locale`, `Translator`,
//!       `LocaleService`, `install_translator`, the `number`/`date`/`bidi`
//!       modules) through `use openapp::prelude::*;` alone.
//!
//! # RED STATE (verified by `cargo test -p openapp --test
//! #  p5i18n_c8_umbrella_i18n_surface` on `main` at authoring)
//!
//! This file does NOT COMPILE against the unwired tree, and that is the
//! RED: `openapp-i18n` is an 8-line placeholder (no `tr!`, `Translator`,
//! `FluentTranslator`, `LocaleService`, `install_translator`,
//! `install_locale_service`, `number`/`date`/`bidi`), the umbrella has
//! ZERO i18n re-exports (no `pub use openapp_i18n::*;`), `openapp_geo::
//! Locale` does not exist (no `crates/openapp-geo/src/locale.rs`), and
//! `openapp::Locale` still names the widgets stand-in enum. So every
//! `openapp::tr` / `openapp::LocaleService` / `openapp::install_*` /
//! `openapp_geo::Locale` path below is E0432/E0433/E0599/E0412 and the
//! identity coercion is a type mismatch. The API-absence + the wrong
//! `Locale` identity IS the C8 gap.
//!
//! # is_red = false (coverage-shaped umbrella seam)
//!
//! Per the WORKFLOW_PLANNING_GUIDE coverage allowance: this is the
//! umbrella-surface seam category, authored as the execution-time GREEN
//! seam whose compile-level reachability IS the mutation resistance. It is
//! not a behavioral RED with a downstream-assertion failure mode — the
//! whole point is that the surface must EXIST and be type-correct. Once
//! C1–C4 land the real `openapp-i18n` and C8 lands the three production
//! seams, every assertion here is GREEN; the documented mutations below
//! each flip it back to RED.
//!
//! # The mutations that flip GREEN → RED (greenability + AP#18)
//!
//!   M1: delete the explicit `pub use openapp_i18n::{tr, Locale, …};` list
//!       from
//!       `crates/openapp/src/lib.rs`
//!       → every `openapp::tr` / `openapp::Translator` / `openapp::
//!       LocaleService` / `openapp::install_*` / `openapp::{number,date,
//!       bidi}` path fails to resolve (E0432/E0433) — test (b)+(c) RED.
//!   M2: revert the `:742` `Locale` identity flip back to the widgets
//!       stand-in (or re-point it at any non-geo type) → the (a) identity
//!       coercion is a type error — test (a) RED. This cannot be patched
//!       by aliasing a different type: both coercion directions name
//!       `openapp_geo::Locale`.
//!   M3: drop the `tr!` / `Locale` / `LocaleService` prelude entries →
//!       test (c) RED (prelude-glob no longer resolves them).
//!   M4: make `LocaleService::set_locale` stop writing the `current`
//!       `Signal` (a no-op band-aid) → test (b)'s spy `AtomicBool` stays
//!       false AND the re-resolved string is unchanged — RED at a REAL
//!       observable, not a proxy.
//!
//! # Production mechanism it greens on
//!
//!   C8c: the explicit `pub use openapp_i18n::{tr, Locale, LocaleService, …};`
//!        list (the `number`/`date`/`bidi` modules are umbrella `pub mod`s with
//!        written-out lists) (+ the `tr!`/`Locale`/`LocaleService`
//!        prelude entries + the SA24 umbrella-reachability ledger row) in
//!        `crates/openapp/src/lib.rs`, AND the `:742` `Locale` re-export
//!        flips from `openapp_widgets::Locale` to `openapp_geo::Locale`
//!        (legal — `openapp_widgets::Locale` becomes a re-export of the
//!        SAME geo `DefId`, so no E0252), AFTER C8b retires the
//!        `number/locale.rs` stand-in and C1–C4 land the real
//!        `openapp-i18n`. The house pre-check grep at lib.rs:733-740
//!        guards the umbrella post-check (`grep -E "(E0252|error\[)"`
//!        empty after the card lands).

#![forbid(unsafe_code)]

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

// ───────────────────────────────────────────────────────────────────────
// Single-threaded worker harness — the signal runtime is singleton-thread
// affine (`SignalScope`/`Signal::new`/`effect`/`LocaleService` install all
// pin to one thread; ARCH §4.3). Sibling pattern:
// `tests/seam_async_frame_loop_drain.rs:64-105` (canonical reference
// `tests/phase2_textfield_e2e.rs:260-296`).
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

// ───────────────────────────────────────────────────────────────────────
// (a) TYPE IDENTITY — `openapp::Locale` IS `openapp_geo::Locale`.
//
// Compile-only. Each `fn` body is a compile-time identity pin: the
// coercion type-checks ONLY when both paths name the same item. Naming
// BOTH crate paths in one signature (the `seam_async_umbrella_surface.rs`
// shape) pins the Q1 decision and forecloses re-pointing `openapp::Locale`
// at a third type.
// ───────────────────────────────────────────────────────────────────────

/// `openapp::Locale` and `openapp_geo::Locale` are the SAME type — both
/// coercion directions force `DefId` identity. RED today: `openapp::
/// Locale` is the `openapp-widgets` stand-in enum (lib.rs:742), and
/// `openapp_geo::Locale` does not yet exist.
#[test]
fn umbrella_locale_is_the_geo_locale_item() {
    fn _geo_to_umbrella(g: openapp_geo::Locale) -> openapp::Locale {
        g
    }
    fn _umbrella_to_geo(u: openapp::Locale) -> openapp_geo::Locale {
        u
    }
    // Round-trip through both directions to pin a single shared item.
    fn _round_trip(g: openapp_geo::Locale) -> openapp_geo::Locale {
        _umbrella_to_geo(_geo_to_umbrella(g))
    }
    let _ = _round_trip as fn(openapp_geo::Locale) -> openapp_geo::Locale;

    // The geo carrier's Q1 surface reaches via the umbrella alone: the
    // const `EN_US` constructor + the `as_bcp47()` accessor (Default =
    // en-US per Q1). Names `openapp::Locale` only — no sub-crate import.
    let _en: openapp::Locale = openapp::Locale::EN_US;
    let _default: openapp::Locale = openapp::Locale::default();
    fn _bcp47(l: &openapp::Locale) -> &str {
        l.as_bcp47()
    }
}

// ───────────────────────────────────────────────────────────────────────
// (b) END-TO-END RESOLVE + LIVE LOCALE SIGNAL through umbrella paths only.
//
// Installs a translator + a LocaleService via the umbrella, spies the
// `LocaleService::current` Signal with a real AtomicBool through the
// umbrella-re-exported `openapp::effect`, resolves with `openapp::tr!`,
// then flips the locale and asserts the spy fired AND the resolved string
// changed. Band-aid-immune: the observables are a real atomic write driven
// by `Signal::set` and a real `String` inequality from the resolve path.
// ───────────────────────────────────────────────────────────────────────

/// The umbrella i18n surface drives a genuine end-to-end resolve and the
/// `current` locale `Signal` fires through the re-exported `LocaleService`.
#[test]
fn umbrella_tr_resolves_through_installed_translator_and_locale_signal_fires() {
    on_worker(|| {
        // Install BOTH services through the umbrella surface alone. The
        // `FluentTranslator` is the reference `Translator`; the catalog
        // carries an `en-US` and a `fr-FR` rendering of `greeting` so a
        // locale flip yields a DIFFERENT painted string (the C8 widget-
        // migration observable, reduced to a string here).
        // `openapp::install_translator` takes `Rc<dyn Translator>` — the one
        // door (hunt U5-18): the slot is main-thread and `FluentTranslator` is
        // intentionally non-`Send`/`Sync`.
        let translator: Rc<dyn openapp::Translator> =
            Rc::new(openapp::FluentTranslator::from_test_catalogs(&[
                ("en-US", "greeting = Hello"),
                ("fr-FR", "greeting = Bonjour"),
            ]));
        openapp::install_translator(translator);

        let service = openapp::LocaleService::new(openapp::Locale::EN_US);
        openapp::install_locale_service(service.clone());

        // Spy: an AtomicBool subscriber on `LocaleService::current()`
        // through the umbrella-re-exported reactive `effect`. The effect
        // runs once at registration (reads `current`), then again every
        // time the `current` Signal is `set` — the canonical signal-fired
        // observable.
        static FIRED: AtomicBool = AtomicBool::new(false);
        FIRED.store(false, Ordering::SeqCst);
        let current = service.strings_locale_signal();
        let _spy = openapp::guarded_effect(move || {
            // Subscribe to `current`; after the first (registration) run,
            // any `set` re-runs this and records the fire.
            let _ = current.get();
            FIRED.store(true, Ordering::SeqCst);
        });
        // The registration run already set FIRED; reset so the assertion
        // proves the LATER `set_locale` fired it, not registration.
        FIRED.store(false, Ordering::SeqCst);

        // Resolve through the umbrella `tr!` macro against en-US.
        let en = openapp::tr!("greeting");
        assert_eq!(
            en, "Hello",
            "umbrella `tr!` must resolve `greeting` to the en-US catalog \
             value through the installed FluentTranslator"
        );

        // Flip the locale through the re-exported service surface. This
        // must `set` the `current` Signal (firing the spy) AND re-point
        // the translator's active bundle.
        service.set_locale(openapp::Locale::from_bcp47("fr-FR"));

        assert!(
            FIRED.load(Ordering::SeqCst),
            "LocaleService::set_locale must fire the `current` locale \
             Signal through the umbrella-re-exported surface (spy effect \
             driven by Signal::set) — a no-op set is band-aided RED here"
        );

        // Re-resolve: the SAME `tr!` call now yields the fr-FR rendering,
        // proving the translator actually re-ran against the new locale —
        // a painted-glyph change at the string layer.
        let fr = openapp::tr!("greeting");
        assert_eq!(
            fr, "Bonjour",
            "after set_locale(fr-FR) the umbrella `tr!` must re-resolve \
             `greeting` to the fr-FR catalog value (the translator re-ran \
             against the new `current` locale, not a cached en-US value)"
        );
        assert_ne!(
            en, fr,
            "the locale flip must change the resolved string end-to-end \
             through umbrella paths only (install_translator + \
             install_locale_service + tr! + LocaleService::set_locale)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────
// (c) PRELUDE REACHABILITY — the canonical i18n user surface resolves
// through `use openapp::prelude::*;` alone.
// ───────────────────────────────────────────────────────────────────────

/// The i18n user surface (`tr!`, `Locale`, `Translator`, `LocaleService`,
/// `install_translator`, the `number`/`date`/`bidi` formatter+bidi
/// modules) reaches via the prelude glob.
#[test]
fn umbrella_i18n_prelude_reachable() {
    use openapp::prelude::*;

    // Compile-only smoke: each name must resolve through the prelude. The
    // body never runs.
    fn _smoke() {
        // `Locale` (the geo carrier, re-exported into the prelude).
        let _l: Locale = Locale::EN_US;

        // The translator trait + reference impl + install fns.
        let _: fn(Rc<dyn Translator>) = install_translator;
        let _: fn(LocaleService) = install_locale_service;
        fn _takes_translator(_: &dyn Translator) {}
        fn _takes_fluent(_: &FluentTranslator) {}

        // The `tr!` macro reaches through the prelude (it is `#[macro_
        // export]`ed and re-exported at the umbrella root, so the glob
        // makes it nameable unqualified in app bodies).
        if false {
            let _ = tr!("greeting");
        }
    }
    let _: fn() = _smoke;

    // The formatter + bidi modules are reachable through the umbrella
    // root (modules are not pulled by a `*` glob, so name them via the
    // crate path — still umbrella-only, no sub-crate import).
    fn _modules_reachable() {
        // Card `w7-05`: every value is formatted through the one door.
        let _ = openapp::format::value as fn(_, _) -> _;
        let _ = openapp::number::plural_category as fn(_, _) -> _;
        let _ = openapp::date::zoned_date_time as fn(_, _) -> _;
        fn _takes_layout_direction(_: openapp::LayoutDirection) {}
    }
    let _ = _modules_reachable as fn();
}
