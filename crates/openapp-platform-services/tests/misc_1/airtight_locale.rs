//! Airtight integration witness for `openapp_platform_services::locale`
//! (Phase 5.0-platform-services H1 hardening pass).
//!
//! Module under test: `crates/openapp-platform-services/src/locale.rs` — the
//! [`LocaleSource`] trait + the __test-support `MockLocaleSource` (driver + spy)
//! + the cross-platform [`NoopLocaleSource`] fallback (pinned to
//! `vec![Locale::EN_US]`). The macOS real impl (`src/macos/locale.rs`,
//! `MacosLocaleSource`) is `#[cfg(target_os="macos")]` FFI and cannot be driven
//! headlessly — out of scope here; this file targets the pure-Rust Mock / Noop /
//! trait / `Signal<Vec<Locale>>` surface.
//!
//! # AP#15 band-aid immunity
//!
//! Every reactive assertion reads the ordered `Vec<Locale>` payload OBSERVED
//! INSIDE a production `effect()` subscribed to `<source>.locales_signal()`,
//! after a real `MockLocaleSource::trigger` → `SignalRuntime::flush()`
//! round-trip — never a getter on the source, a return value, or a hand-rolled
//! bool. A `trigger` that drops `Signal::set`, decouples `locales_signal()` from
//! the written signal, or reorders/dedups the payload fails these assertions.
//! The `Vec<Locale>` signal carries **replacement** (overwrite) semantics — the
//! latest set wins — distinct from the discrete-event `Option<Url>` stream; the
//! coalescing tests below pin exactly that.
//!
//! # Why this file does not duplicate the shipped seam
//!
//! The existing `tests/seam_p5i18n_locale_source_mock_to_signal.rs` owns the
//! single test name `mock_locale_source_trigger_propagates_ordered_list_to_subscribed_effect`
//! (one fr-FR/en-US round-trip). This file extends coverage: every constructor,
//! `Default`, the trait method through generic + dyn dispatch, multi-locale and
//! primary-first ordering, replacement-overwrite semantics, intra-flush
//! coalescing (last-set-wins), the Noop pinned contract, and the `Locale`
//! payload derives the signal bound relies on (`Clone`/`Debug` for `get`/`set`).
//! Test fn names are all distinct and helper names are prefixed `lh_`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Locale;
use openapp_platform_services::{LocaleSource, MockLocaleSource, NoopLocaleSource};
use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockLocaleSource::new` routes through
// `h1loc_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1loc_on_main;

// ─────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────

/// Subscribe a production `effect` to `signal` that pushes a CLONE of every
/// observed ordered `Vec<Locale>` into a real `Rc<RefCell<Vec<Vec<Locale>>>>`
/// history (the AP#15 observable), flush once to capture the registration-run
/// baseline, and return both the history buffer AND the `EffectHandle`
/// keepalive token. Reading the signal inside the effect subscribes the effect
/// to it via signals dep-tracking — exactly the path the umbrella `WidgetApp`
/// locale bridge uses. The caller MUST hold the returned `EffectHandle` for as
/// long as it wants the effect live (its `Drop` disposes the effect), so a
/// trigger fired AFTER the baseline flush still re-runs the spy.
fn lh_spy_live(
    signal: Signal<Vec<Locale>>,
) -> (Rc<RefCell<Vec<Vec<Locale>>>>, openapp_signals::EffectHandle) {
    let history: Rc<RefCell<Vec<Vec<Locale>>>> = Rc::new(RefCell::new(Vec::new()));
    let history_eff = Rc::clone(&history);
    let eff = guarded_effect(move || {
        history_eff.borrow_mut().push(signal.get());
    });
    SignalRuntime::flush();
    (history, eff)
}

// ─────────────────────────────────────────────────────────────────────
// NoopLocaleSource — the non-macOS v0.1 fallback, pinned to vec![EN_US]
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_locale_source_new_signal_is_exactly_en_us_singleton() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = NoopLocaleSource::new();
            let list: Vec<Locale> = source.locales_signal().get();
            assert_eq!(
                list,
                vec![Locale::EN_US],
                "NoopLocaleSource::new must pin its signal to EXACTLY vec![Locale::EN_US] \
                 (the non-macOS v0.1 fallback — first = primary, length 1)"
            );
        });
    });
}

#[test]
fn noop_locale_source_default_matches_new_pinned_en_us() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = NoopLocaleSource::default();
            assert_eq!(
                source.locales_signal().get(),
                vec![Locale::EN_US],
                "NoopLocaleSource::default() must publish the same pinned vec![EN_US] as ::new()"
            );
        });
    });
}

#[test]
fn noop_locale_source_observed_inside_effect_is_en_us_and_never_changes() {
    h1loc_on_main(|| {
        // The pinned contract read through the PRODUCTION signal path: a subscribed
        // effect observes vec![EN_US] at registration, and a second flush (no writer
        // — Noop has no trigger) re-confirms it never drifts.
        let scope = SignalScope::new();
        scope.run(|| {
            let source = NoopLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US]],
                "the registration run of an effect on NoopLocaleSource must observe \
                 exactly one frame == vec![EN_US]"
            );

            // No producer exists for the Noop signal; a bare flush enqueues nothing,
            // so the effect does not re-fire and the history is unchanged.
            SignalRuntime::flush();
            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US]],
                "with no producer, NoopLocaleSource's signal must not re-fire the effect \
                 on a subsequent flush — the pinned vec![EN_US] is forever"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockLocaleSource — constructors + seeded baseline
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_locale_source_new_is_seeded_to_en_us_singleton() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            assert_eq!(
                source.locales_signal().get(),
                vec![Locale::EN_US],
                "MockLocaleSource::new must seed its inner signal to vec![Locale::EN_US] \
                 (mirrors NoopLocaleSource / MockPowerService's PowerState::Active seed)"
            );
        });
    });
}

#[test]
fn mock_locale_source_default_matches_new_seed() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::default();
            assert_eq!(
                source.locales_signal().get(),
                vec![Locale::EN_US],
                "MockLocaleSource::default() must seed the same vec![EN_US] as ::new()"
            );
        });
    });
}

#[test]
fn mock_locale_source_locales_signal_returns_the_same_signal_each_call() {
    h1loc_on_main(|| {
        // `locales_signal()` returns the inner `Signal` by value (it is `Copy`); two
        // calls must yield the SAME signal identity so a trigger writing through one
        // is observed through the other. We prove identity behaviorally: trigger via
        // the source, read via a signal captured from an EARLIER call.
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let first_handle = source.locales_signal();
            // A wholly independent later call.
            let second_handle = source.locales_signal();

            source.trigger(vec![Locale::FR]);
            // No effect/flush needed: a direct `get()` reads the latest set value.
            assert_eq!(
                first_handle.get(),
                vec![Locale::FR],
                "a Signal handle captured BEFORE trigger must read the written value — \
                 locales_signal() returns the one inner signal trigger writes"
            );
            assert_eq!(
                second_handle.get(),
                first_handle.get(),
                "every locales_signal() call returns the same inner signal (Copy id), \
                 so both handles read the identical value"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockLocaleSource — the trigger → flush → effect reactive seam (AP#15)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_trigger_single_locale_propagates_through_subscribed_effect() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            // Baseline: registration run observed the seeded singleton.
            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US]],
                "registration run must observe the seeded vec![EN_US] baseline"
            );

            source.trigger(vec![Locale::JA]);
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US], vec![Locale::JA]],
                "after trigger(vec![JA]) + flush, the effect must re-fire once and \
                 observe vec![JA] through the production Signal::set → flush path"
            );
        });
    });
}

#[test]
fn mock_trigger_preserves_exact_primary_first_ordering() {
    h1loc_on_main(|| {
        // The ordered preference list is written VERBATIM (no reorder/dedup/drop) —
        // primary-first is the RFC-4647 negotiation-input contract.
        let scope = SignalScope::new();
        scope.run(|| {
            let fr_fr: Locale = "fr-FR".parse().expect("fr-FR is a valid BCP-47 tag");
            let de: Locale = Locale::DE;
            let en_us: Locale = Locale::EN_US;

            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            let ordered = vec![fr_fr.clone(), de.clone(), en_us.clone()];
            source.trigger(ordered.clone());
            SignalRuntime::flush();

            let observed = history
                .borrow()
                .last()
                .cloned()
                .expect("at least one frame");
            assert_eq!(
                observed, ordered,
                "the effect must observe the EXACT ordered list [fr-FR, de, en-US] — \
                 primary first, no reorder/dedup/drop (a sort or reverse would fail here)"
            );
            // Pin element-by-position so a positional swap is caught explicitly.
            assert_eq!(observed[0], fr_fr, "index 0 (primary) must be fr-FR");
            assert_eq!(observed[1], de, "index 1 must be de");
            assert_eq!(observed[2], en_us, "index 2 must be en-US");
        });
    });
}

#[test]
fn mock_trigger_replacement_semantics_overwrite_not_append() {
    h1loc_on_main(|| {
        // A `Vec<Locale>` signal carries REPLACEMENT (overwrite) semantics: each
        // observed frame is the WHOLE new list, NOT the prior list with the new one
        // appended. This distinguishes the locale signal from the discrete-event
        // Url stream (which a Vec accumulator concatenates).
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            source.trigger(vec![Locale::FR, Locale::EN_US]);
            SignalRuntime::flush();
            source.trigger(vec![Locale::JA]); // shorter list — overwrites entirely
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![
                    vec![Locale::EN_US],             // baseline
                    vec![Locale::FR, Locale::EN_US], // first trigger (whole list)
                    vec![Locale::JA],                // second trigger OVERWRITES (not appended)
                ],
                "each observed frame is the whole replacement list; the second \
                 trigger(vec![JA]) overwrites the [FR, EN_US] frame rather than \
                 appending — Vec<Locale> is replacement, not a discrete stream"
            );
        });
    });
}

#[test]
fn mock_trigger_empty_list_overwrites_to_empty_vec() {
    h1loc_on_main(|| {
        // The mock writes the list verbatim — an empty Vec is delivered as an empty
        // Vec (the macOS impl's `vec![EN_US]` empty-fallback lives in the FFI body,
        // NOT in the mock; the mock must NOT silently substitute).
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            source.trigger(Vec::new());
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US], Vec::<Locale>::new()],
                "trigger(empty) writes the empty Vec VERBATIM — the mock does not \
                 apply the macOS empty→en-US fallback (that is the FFI body's job)"
            );
        });
    });
}

#[test]
fn mock_trigger_with_duplicate_locales_is_not_deduped() {
    h1loc_on_main(|| {
        // Verbatim write — duplicate tags survive (dedup is NOT the mock's job).
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            source.trigger(vec![Locale::EN_US, Locale::EN_US, Locale::FR]);
            SignalRuntime::flush();

            assert_eq!(
                history.borrow().last().cloned().unwrap(),
                vec![Locale::EN_US, Locale::EN_US, Locale::FR],
                "duplicate locales are written verbatim — the mock applies no dedup"
            );
        });
    });
}

#[test]
fn mock_multiple_trigger_flush_cycles_observe_each_distinct_list_in_order() {
    h1loc_on_main(|| {
        // One-set-per-flush contract: a flush BETWEEN each emit means every distinct
        // list is observed in order. (The intra-flush coalescing case is pinned
        // separately below.)
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            for list in [
                vec![Locale::FR],
                vec![Locale::DE, Locale::EN_US],
                vec![Locale::JA, Locale::AR, Locale::EN_US],
            ] {
                source.trigger(list);
                SignalRuntime::flush();
            }

            assert_eq!(
                *history.borrow(),
                vec![
                    vec![Locale::EN_US],
                    vec![Locale::FR],
                    vec![Locale::DE, Locale::EN_US],
                    vec![Locale::JA, Locale::AR, Locale::EN_US],
                ],
                "with a flush between each trigger, every distinct ordered list is \
                 observed in emission order"
            );
        });
    });
}

#[test]
fn mock_two_triggers_before_one_flush_coalesce_to_last_set_wins() {
    h1loc_on_main(|| {
        // Replacement/coalescing contract: two `Signal::set`s WITHOUT a flush
        // between them coalesce to the LAST value before the next flush — the effect
        // fires once and observes only the latest list. This is the inverse of the
        // discrete Url stream (where dropping the flush would drop a link).
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            source.trigger(vec![Locale::FR]);
            source.trigger(vec![Locale::DE, Locale::EN_US]); // no flush between
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![
                    vec![Locale::EN_US],             // baseline
                    vec![Locale::DE, Locale::EN_US], // ONLY the last set is observed
                ],
                "two sets before one flush coalesce — the effect fires once and \
                 observes only the LAST list [DE, EN_US]; the intermediate [FR] is \
                 dropped (Signal::set coalesces to latest before flush)"
            );
        });
    });
}

#[test]
fn mock_redundant_trigger_of_same_list_still_fires_effect() {
    h1loc_on_main(|| {
        // Triggering the SAME list twice (with a flush between) still drives the
        // effect each time — the signal `set` enqueues unconditionally; the mock
        // does not short-circuit equal values.
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());

            source.trigger(vec![Locale::FR]);
            SignalRuntime::flush();
            source.trigger(vec![Locale::FR]);
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![vec![Locale::EN_US], vec![Locale::FR], vec![Locale::FR]],
                "re-triggering the same [FR] list (flush between) re-fires the effect \
                 each time — set enqueues unconditionally"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// LocaleSource trait — generic + dyn dispatch over both impls
// ─────────────────────────────────────────────────────────────────────

/// Generic consumer over the [`LocaleSource`] trait — proves both impls satisfy
/// the trait method through static dispatch (the bound the umbrella bridge uses).
fn lh_read_via_generic<S: LocaleSource>(source: &S) -> Vec<Locale> {
    source.locales_signal().get()
}

#[test]
fn locale_source_trait_static_dispatch_over_mock_and_noop() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let noop = NoopLocaleSource::new();
            let mock = MockLocaleSource::new();
            assert_eq!(
                lh_read_via_generic(&noop),
                vec![Locale::EN_US],
                "NoopLocaleSource satisfies LocaleSource via static dispatch"
            );
            assert_eq!(
                lh_read_via_generic(&mock),
                vec![Locale::EN_US],
                "MockLocaleSource satisfies LocaleSource via static dispatch (seeded)"
            );

            mock.trigger(vec![Locale::AR]);
            assert_eq!(
                lh_read_via_generic(&mock),
                vec![Locale::AR],
                "the generic reader sees the post-trigger list (same inner signal)"
            );
        });
    });
}

#[test]
fn locale_source_trait_dyn_dispatch_over_both_impls() {
    h1loc_on_main(|| {
        // `LocaleSource` must be object-safe (single `&self` method, no generics) so
        // the umbrella can hold a `Box<dyn LocaleSource>` per-platform.
        let scope = SignalScope::new();
        scope.run(|| {
            let sources: Vec<Box<dyn LocaleSource>> = vec![
                Box::new(NoopLocaleSource::new()),
                Box::new(MockLocaleSource::new()),
            ];
            for source in &sources {
                assert_eq!(
                    source.locales_signal().get(),
                    vec![Locale::EN_US],
                    "every LocaleSource impl observed through dyn dispatch starts at vec![EN_US]"
                );
            }
        });
    });
}

#[test]
fn locale_source_dyn_mock_trigger_drives_subscribed_effect() {
    h1loc_on_main(|| {
        // Drive the trait through a concrete handle while observing the inner signal
        // — proves the dyn-held source's trigger reaches a subscribed effect.
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockLocaleSource::new();
            let signal = (&mock as &dyn LocaleSource).locales_signal();

            let seen: Rc<Cell<Option<Vec<Locale>>>> = Rc::new(Cell::new(None));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                seen_eff.set(Some(signal.get()));
            });
            SignalRuntime::flush();
            assert_eq!(
                seen.take(),
                Some(vec![Locale::EN_US]),
                "baseline observed through the dyn-obtained signal"
            );

            mock.trigger(vec![Locale::JA, Locale::EN_US]);
            SignalRuntime::flush();
            assert_eq!(
                seen.take(),
                Some(vec![Locale::JA, Locale::EN_US]),
                "the dyn-obtained signal observes the post-trigger ordered list"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Locale payload derives the Signal<Vec<Locale>> bound relies on
// ─────────────────────────────────────────────────────────────────────

#[test]
fn locale_clone_and_eq_underpin_signal_get_set_bounds() {
    h1loc_on_main(|| {
        // `Signal::get` needs `T: Clone`, `Signal::set` needs `T: Debug`; the
        // payload list equality the assertions above rely on is `Locale: PartialEq`.
        // Pin those derives directly so a derive removal surfaces here too.
        let a = Locale::FR;
        let b = a.clone();
        assert_eq!(
            a, b,
            "Locale: Clone + PartialEq — the signal payload contract"
        );
        assert_ne!(Locale::FR, Locale::DE, "distinct locales compare unequal");
        // Debug is exercised (Signal::set requires it).
        let dbg = format!("{:?}", Locale::EN_US);
        assert!(
            dbg.contains("en-US") || dbg.contains("Locale"),
            "Locale: Debug must render something identifying (got {dbg:?})"
        );
    });
}

#[test]
fn locale_default_is_en_us_matching_the_seed() {
    h1loc_on_main(|| {
        assert_eq!(
            Locale::default(),
            Locale::EN_US,
            "Locale::default() == EN_US — the value Mock/Noop seed their signals with"
        );
    });
}

#[test]
fn locale_constants_carry_expected_bcp47_tags() {
    h1loc_on_main(|| {
        // The five shipped const locales the lists above use, read back via the
        // accessors — confirms the payload elements are the canonical tags.
        assert_eq!(Locale::EN_US.as_bcp47(), "en-US");
        assert_eq!(Locale::EN_US.language(), "en");
        assert_eq!(Locale::EN_US.region(), "US");
        assert_eq!(Locale::EN_US.script(), "");
        assert_eq!(Locale::FR.as_bcp47(), "fr");
        assert_eq!(Locale::DE.as_bcp47(), "de");
        assert_eq!(Locale::JA.as_bcp47(), "ja");
        assert_eq!(Locale::AR.as_bcp47(), "ar");
    });
}

#[test]
fn locale_parse_roundtrips_through_a_triggered_list() {
    h1loc_on_main(|| {
        // A parsed locale (`"fr-FR"`) survives a trigger→flush→effect round-trip
        // byte-identically (Display == as_bcp47), proving the payload is not mangled.
        let scope = SignalScope::new();
        scope.run(|| {
            let fr_fr: Locale = "fr-FR".parse().expect("fr-FR parses");
            assert_eq!(fr_fr.as_bcp47(), "fr-FR");
            assert_eq!(
                format!("{fr_fr}"),
                "fr-FR",
                "Display round-trips the canonical tag"
            );

            let source = MockLocaleSource::new();
            let (history, _eff) = lh_spy_live(source.locales_signal());
            source.trigger(vec![fr_fr.clone()]);
            SignalRuntime::flush();

            let observed = history.borrow().last().cloned().unwrap();
            assert_eq!(observed, vec![fr_fr]);
            assert_eq!(
                observed[0].as_bcp47(),
                "fr-FR",
                "the parsed locale survives the signal round-trip byte-identically"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Isolation — distinct sources own distinct signals
// ─────────────────────────────────────────────────────────────────────

#[test]
fn two_mock_sources_have_independent_signals() {
    h1loc_on_main(|| {
        // Each `MockLocaleSource::new` allocates its OWN inner signal; triggering one
        // must NOT move the other off its seed.
        let scope = SignalScope::new();
        scope.run(|| {
            let a = MockLocaleSource::new();
            let b = MockLocaleSource::new();

            a.trigger(vec![Locale::AR]);

            assert_eq!(
                a.locales_signal().get(),
                vec![Locale::AR],
                "source A reflects its own trigger"
            );
            assert_eq!(
                b.locales_signal().get(),
                vec![Locale::EN_US],
                "source B is independent — still on its seeded vec![EN_US]"
            );
        });
    });
}

#[test]
fn noop_and_mock_signals_are_independent() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let noop = NoopLocaleSource::new();
            let mock = MockLocaleSource::new();

            mock.trigger(vec![Locale::DE]);

            assert_eq!(
                mock.locales_signal().get(),
                vec![Locale::DE],
                "the mock moved off its seed"
            );
            assert_eq!(
                noop.locales_signal().get(),
                vec![Locale::EN_US],
                "the Noop signal is wholly independent and still pinned to vec![EN_US]"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// The region setting (card `w5-87`) — Mock trigger_region → flush → effect;
// Noop reports none
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_trigger_region_propagates_through_subscribed_effect() {
    h1loc_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = MockLocaleSource::new();
            let region = source.region_signal();
            let history: Rc<RefCell<Vec<Option<String>>>> = Rc::new(RefCell::new(Vec::new()));
            let history_eff = Rc::clone(&history);
            let _eff = guarded_effect(move || history_eff.borrow_mut().push(region.get()));
            SignalRuntime::flush();

            source.trigger_region(Some("CH".to_owned()));
            SignalRuntime::flush();
            source.trigger_region(None);
            SignalRuntime::flush();

            assert_eq!(
                *history.borrow(),
                vec![None, Some("CH".to_owned()), None],
                "the mock is seeded with no region; trigger_region(Some(CH)) then \
                 trigger_region(None) must each re-fire a subscribed effect through the \
                 production Signal::set → flush path"
            );
            assert_eq!(
                NoopLocaleSource::new().region_signal().peek(),
                None,
                "the Noop source reports no region"
            );
        });
    });
}
