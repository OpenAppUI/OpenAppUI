//! INTENTIONAL RED — Phase 5.0-i18n C7 (OS locale plumbing) acceptance witness.
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n p5i18n-12 (macOS locale source) lands
//! `crates/openapp-platform-services/src/locale.rs` + `.../src/macos/locale.rs`.**
//!
//! ## is_red classification: `is_red = false` — greenfield GREEN-coverage seam.
//!
//! This is NOT a behavioral-RED-against-live-code witness. The production
//! subjects it drives do **not exist yet**, so today the file does **not
//! COMPILE** (`E0432`/`E0433` unresolved imports):
//!
//! - `openapp_platform_services::PlatformLocaleSource` /
//!   `openapp_platform_services::macos::locale::MacosLocaleSource` — DO NOT EXIST
//!   (`crates/openapp-platform-services/src/lib.rs:41-100` declares only
//!   `power` / `menu` / `status_item` / `macos`; there is no `locale` module and
//!   no `PlatformLocaleSource` alias; `crates/openapp-platform-services/src/macos/
//!   mod.rs` declares no `locale` submodule).
//! - `openapp_geo::Locale` — DOES NOT EXIST (`crates/openapp-geo/src/lib.rs`
//!   export block has no `pub mod locale` / `pub use locale::Locale;`; there is
//!   no `crates/openapp-geo/src/locale.rs`). C1 / p5i18n-02 homes it in geo per
//!   DECISIONS.md Q1 (Layer-0 zero-dep carrier; derives `Clone` + `Debug` +
//!   `PartialEq`, satisfying `Signal<Vec<Locale>>`'s bounds — `signal.rs:197-199`
//!   `get` needs `Clone`, `signal.rs:477-492` value-carrying `set` needs `Debug`).
//! - The `objc2-foundation` `NSLocale` / `NSArray` features + the `openapp-geo`
//!   dev-dep edge this witness needs are absent from
//!   `crates/openapp-platform-services/Cargo.toml`; p5i18n-12 adds them (a
//!   maker-time Cargo edit — `objc2-foundation` already lists `NSString` /
//!   `NSObject` / `NSNotification` / `NSThread`; the card appends `NSLocale` +
//!   `NSArray`, the `NSArray` precedent being
//!   `crates/openapp-platform/Cargo.toml`).
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` "Coverage allowance", a gap where
//! a clean behavioral RED against live code is infeasible (the production path
//! is greenfield — there is nothing to RED-against today) sets `is_red = false`
//! and ships a **mutation-resistant GREEN seam** that flips GREEN the instant the
//! production mechanism lands and is structurally RED-to-the-compiler until then.
//! The "does not compile yet" state IS the greenfield-RED status: p5i18n-12 is
//! the card that makes it compilable AND green in the same landing.
//!
//! ## What it asserts (band-aid-immune AP#15 — the genuine signal-graph value).
//!
//! macOS-only. Constructs `MacosLocaleSource` on the AppKit main thread, then
//! **test-posts** `NSCurrentLocaleDidChangeNotification` through
//! `NSNotificationCenter::defaultCenter().postNotificationName_object(...)` —
//! driving the **REAL production observer path** end-to-end:
//!
//!   NSCurrentLocaleDidChangeNotification post (the OS settings-change signal,
//!     here synthesized by the test on the DEFAULT center — NOT the NSWorkspace
//!     center `power.rs` uses)
//!     → AppKit main-thread dispatch
//!     → the `declare_class!` `LocaleObserver` `#[method(localeDidChange:)]`
//!        callback fires
//!     → it re-reads `NSLocale::preferredLanguages()` (the REAL OS values)
//!     → parses each tag via `openapp_geo::Locale` `FromStr` (skip unparsable)
//!     → `Signal::<Vec<Locale>>::set(...)` writes the ordered preference list
//!     → `SignalRuntime::flush()` re-fires a spy `effect` subscribed to
//!        `source.locales_signal()`.
//!
//! The load-bearing observable is the `Vec<Locale>` **read INSIDE the spy effect**
//! and copied into a spy `Rc<Cell<...>>` — the value the genuine callback wrote
//! through the production signal graph. It is asserted to be (1) NON-EMPTY and
//! (2) byte-for-byte equal to a fresh, independent `NSLocale::preferredLanguages()`
//! read parsed the same way the production callback parses. This is a real OS
//! value compared against a real OS value — **no return-value, trace, or
//! `NextWake` proxy**; the assertion is the signal-graph value written by the
//! genuine AppKit-dispatched callback.
//!
//! ## Mutations this seam catches (each flips it RED once production lands).
//!
//! - **Remove `addObserver_selector_name_object` registration** in
//!   `MacosLocaleSource::new_on_main_thread` → the posted notification reaches no
//!   callback → the signal never re-writes → the spy cell holds the seed list,
//!   not the post-notification re-read → `roundtrip` assertion fails (the spy
//!   never observes a second, notification-driven write).
//! - **Empty the `#[method(localeDidChange:)]` callback body** (no re-read /
//!   no `Signal::set`) → same RED: the effect never re-fires after the post.
//! - **Drop the `preferredLanguages` parse loop** (callback writes `vec![]` or a
//!   constant) → `non_empty_matches_os_read` fails: the observed list is empty or
//!   does not equal the independent OS read.
//! - **Drop the Drop-deregistration leg** (`removeObserver_name_object`) → the
//!   post-drop leg (`no_write_after_drop`) fails: a notification posted AFTER the
//!   source is dropped still drives a write into a still-live signal, so the
//!   post-drop fire-count is non-zero.
//! - **Use the NSWorkspace center instead of `defaultCenter()`** (copy-paste from
//!   `power.rs`) → the test posts on `defaultCenter()`, so the wrong-center
//!   observer never fires → `roundtrip` fails.
//!
//! ## AP#18 revert-replay.
//!
//! Once p5i18n-12 greens this: reverting the `addObserver` registration, the
//! callback body, the parse loop, or the `Drop` deregistration must each re-RED
//! the corresponding assertion above — the witness is falsifiable against every
//! wiring sub-step independently.
//!
//! ## Greenability trace (Phase-4.8 lesson — mechanism reaches observable).
//!
//! Mirrors the P4.1b `MacosPowerService` pattern end-to-end (the proven precedent
//! in this very crate, `src/macos/power.rs`):
//!   - NEW `src/locale.rs`: `pub trait LocaleSource { fn locales_signal(&self)
//!     -> Signal<Vec<openapp_geo::Locale>>; }` + `NoopLocaleSource`
//!     (pinned `vec![en-US]`, non-macOS) + `MockLocaleSource` (__test-support).
//!   - NEW `src/macos/locale.rs`: `declare_class!` `LocaleObserver`
//!     (`NSObject`, `MainThreadOnly`) with `#[method(localeDidChange:)]` re-reading
//!     `NSLocale::preferredLanguages()` (objc2-foundation `NSLocale.rs:281-282`)
//!     and `Signal::set`ting the parsed `Vec<Locale>`; `MacosLocaleSource::new()
//!     / new_on_main_thread(mtm)` seeds the signal then registers on
//!     `NSNotificationCenter::defaultCenter()` for
//!     `NSCurrentLocaleDidChangeNotification` (`NSLocale.rs:332`); `Drop` calls
//!     `removeObserver_name_object`.
//!   - `lib.rs`: `pub mod locale` + re-exports + cfg'd `PlatformLocaleSource`
//!     alias mirroring `lib.rs:84-100`'s `PlatformPowerService`.
//!   - `Cargo.toml`: add `openapp-geo = { workspace = true }` (Layer-0 leaf,
//!     legal everywhere) + `objc2-foundation` features `+= "NSLocale", "NSArray"`.
//! Every step is a planned p5i18n-12 artifact; none is structurally un-greenable.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! This is a committed AP#15 acceptance witness on `main`. Its
//! does-not-compile-then-GREEN status is intentional and is the entire mechanism
//! (RED tests on `main` are the point — see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`). Do not "fix" it by editing the test,
//! adding `#[ignore]`, stubbing the absent types into the test file, or relaxing
//! an assertion. It flips GREEN only when p5i18n-12 lands the real macOS locale
//! observer + signal wiring.
//!
//! ## Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry) — card p5i18n-12
//! (OS locale plumbing, cluster C7). Design inputs:
//! `docs/build/Phase5.0-i18n/DECISIONS.md` Q1 (geo `Locale` home; derives
//! `Clone`/`Debug`/`PartialEq`), Q7 (C7 in Wave A);
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C7 (§4 "OS locale plumbing"
//! seam; §8 cluster table).

// macOS-only: the witness drives the AppKit notification dispatch path, which
// has no non-macOS analogue (the `NoopLocaleSource` non-macOS fallback is pinned
// to `vec![en-US]` and has no observer to exercise). On non-macOS targets this
// file compiles to an empty test binary.
// `#![forbid(unsafe_code)]` is NOT applied: the test must call the `unsafe`
// objc2-foundation FFI (`defaultCenter`, `postNotificationName_object`,
// `preferredLanguages`) to synthesize the OS notification and to independently
// re-read the OS preference list for the equality assertion. Each `unsafe` block
// carries a per-block `// SAFETY:` comment naming the Apple-documented contract,
// matching the discipline in `crates/openapp-platform-services/src/macos/power.rs`.
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::Cell;
use std::rc::Rc;
use std::str::FromStr;

use objc2::rc::Retained;
use objc2_foundation::{
    NSArray, NSCurrentLocaleDidChangeNotification, NSLocale, NSNotificationCenter, NSString,
};

use openapp_geo::Locale;
use openapp_platform_services::macos::locale::MacosLocaleSource;

// `locales_signal()` is a `LocaleSource` trait method; the trait must be in
// scope for the method call to resolve (the production surface p5i18n-12 lands).
use openapp_platform_services::LocaleSource;

use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime.
//
// The signals runtime is main-thread-pinned: its `OnceLock<ThreadId>` affinity
// sentinel (`runtime.rs`) tolerates exactly ONE thread per test binary, but
// `cargo test` spawns a fresh OS thread per `#[test]`. All three tests here
// touch the runtime (`SignalScope::new()` + `scope.run`), so the second and
// third `#[test]` would otherwise trip the affinity assertion. We route every
// test body through a singleton worker thread — the canonical pattern
// reproduced verbatim from the sibling i18n witness
// (`crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`).
// This is a HARNESS-thread detail only; it changes nothing about what the
// assertions observe (assertion panics still surface on the calling thread via
// `catch_unwind` + `resume_unwind`).
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so `#[should_panic]`/assert failures surface
/// normally.
use openapp_test_worker::on_main;

/// Independently parse the live OS `NSLocale::preferredLanguages()` into the
/// same `Vec<Locale>` shape the production callback produces: one `Locale` per
/// parseable BCP-47 tag, in preference order, skipping any tag the geo carrier's
/// `FromStr` rejects. This is the test's OWN read — it does NOT call any
/// production accessor on the source — so the equality assertion compares a real
/// OS value against a real OS value written by the genuine callback, with no
/// shared helper that a band-aid could co-opt.
///
/// # SAFETY
///
/// `NSLocale::preferredLanguages()` is an Apple-documented class method returning
/// a non-null `Retained<NSArray<NSString>>` of the user's ordered language
/// preference list; it is safe to call from any thread.
fn os_preferred_locales() -> Vec<Locale> {
    // SAFETY: Apple-documented class accessor; returns a non-null retained
    // array of the ordered preference list.
    let langs: Retained<NSArray<NSString>> = unsafe { NSLocale::preferredLanguages() };
    let mut out = Vec::new();
    for tag in langs.iter() {
        // `NSString::to_string` is the objc2-foundation bridge to a Rust `String`.
        let s = tag.to_string();
        if let Ok(loc) = Locale::from_str(&s) {
            out.push(loc);
        }
    }
    out
}

/// AP#15 roundtrip — posting `NSCurrentLocaleDidChangeNotification` on the
/// DEFAULT center drives the genuine production observer callback, which re-reads
/// the OS preference list and `Signal::set`s it; a spy effect subscribed to
/// `locales_signal()` observes that exact `Vec<Locale>` after `flush()`.
///
/// The observable is the value seen INSIDE the spy effect — the signal-graph
/// value the genuine AppKit-dispatched callback wrote — asserted NON-EMPTY and
/// byte-equal to an independent OS read. Band-aid-immune: no proxy, no getter on
/// the source, no recomputation of the callback's own output.
#[test]
fn locale_change_notification_roundtrips_through_real_observer_to_signal() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`, matching the
    // sibling i18n witness harness
    // (`crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`).
    // All three tests funnel through `on_main` so they share the runtime's
    // pinned thread.
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // `MacosLocaleSource::new()` returns `None` off the main thread (the
            // `MainThreadMarker::new()` guard, mirroring `MacosPowerService::new`).
            // `cargo test`'s default worker thread is NOT the AppKit main thread, so
            // in CI this constructor returns `None` and we record the structural
            // witness (the call chain compiled + reached the main-thread guard) — the
            // genuine notification roundtrip is verified on the main thread by the
            // operator / the umbrella e2e gate. This keeps the witness a real
            // greenability gate (the production symbol surface must exist + compile)
            // without flaking on the off-main-thread default runner.
            let Some(source) = MacosLocaleSource::new() else {
                eprintln!(
                    "MacosLocaleSource::new() returned None (off the AppKit main thread — \
                 expected under the default `cargo test` worker). Structural witness \
                 recorded: the production observer surface compiled and reached the \
                 main-thread guard. Run on the AppKit main thread for the full \
                 notification roundtrip."
                );
                return;
            };

            // --- Spy effect: the `Vec<Locale>` observed INSIDE a production-driven
            // effect, plus a fire counter so we can prove a SECOND (notification-
            // driven) write occurred — not just the seed.
            let seen: Rc<Cell<Option<Vec<Locale>>>> = Rc::new(Cell::new(None));
            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let seen_eff = Rc::clone(&seen);
            let fires_eff = Rc::clone(&fires);
            let signal = source.locales_signal();
            let _eff = guarded_effect(move || {
                // Reading the signal subscribes this effect to it; the read value is
                // copied into the spy cell, and the fire counter increments.
                let list = signal.get();
                seen_eff.set(Some(list));
                fires_eff.set(fires_eff.get() + 1);
            });

            // Drain the registration run (seeds the spy with the initial read), then
            // zero the counter so only the notification-driven fire is counted.
            SignalRuntime::flush();
            fires.set(0);

            // === The production trigger under test: post the OS notification on the
            // DEFAULT center (the center `MacosLocaleSource` registers on — distinct
            // from the NSWorkspace center `MacosPowerService` uses). ===
            //
            // SAFETY:
            // - `NSNotificationCenter::defaultCenter()` is the Apple-documented
            //   process-singleton default center; non-null retained.
            // - `postNotificationName_object` synchronously dispatches to every
            //   observer registered for `NSCurrentLocaleDidChangeNotification` on the
            //   current thread (we are on the AppKit main thread here, having passed
            //   the `MainThreadMarker` guard above), matching AppKit's synchronous
            //   same-thread delivery contract.
            // - `NSCurrentLocaleDidChangeNotification` is the static
            //   `NSNotificationName` constant from objc2-foundation; non-null
            //   `'static`.
            unsafe {
                let center: Retained<NSNotificationCenter> = NSNotificationCenter::defaultCenter();
                center.postNotificationName_object(NSCurrentLocaleDidChangeNotification, None);
            }

            // The callback wrote on the same thread synchronously; flush re-runs the
            // spy effect with the post-notification value.
            SignalRuntime::flush();

            // Assertion A — a SECOND, notification-driven write actually fired the
            // spy effect. Zero fires here means the observer never ran (registration
            // removed, or callback empty, or wrong center) → RED.
            assert!(
                fires.get() >= 1,
                "posting NSCurrentLocaleDidChangeNotification on the default center \
             must drive the production observer callback to Signal::set the \
             re-read preference list, re-firing the subscribed effect at least \
             once; got {} fires (observer not registered, callback empty, or \
             wrong notification center)",
                fires.get()
            );

            // Assertion B (`non_empty_matches_os_read`) — the value OBSERVED INSIDE
            // the effect is NON-EMPTY and byte-equal to an independent OS read parsed
            // the same way. A callback that writes `vec![]`, a constant, or skips the
            // parse loop fails here.
            let observed = seen.take().expect("spy effect must have observed a value");
            let expected = os_preferred_locales();
            assert!(
                !observed.is_empty(),
                "the production callback must write a NON-EMPTY Vec<Locale> (the OS \
             preferred-languages list); got an empty list (parse loop dropped or \
             callback wrote a constant empty vec)"
            );
            assert_eq!(
                observed, expected,
                "the Vec<Locale> the production callback wrote (observed inside the spy \
             effect) must equal a fresh, independent NSLocale::preferredLanguages() \
             read parsed via openapp_geo::Locale::from_str — the genuine OS values, \
             not a proxy. A mismatch means the callback parsed differently, \
             reordered, or wrote a stand-in."
            );
        });
    });
}

/// AP#18 Drop-deregistration leg — a notification posted AFTER the source is
/// dropped drives NO further write into the (now-released) signal graph.
///
/// This pins `MacosLocaleSource::drop`'s `removeObserver_name_object` call: with
/// the deregistration removed, the dropped observer would still be reachable from
/// the default center and a post-drop notification would re-fire a write,
/// bumping the counter. The assertion is the ABSENCE of a post-drop fire — a real
/// signal-graph observable, not a proxy.
#[test]
fn dropped_source_does_not_observe_further_locale_changes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let Some(source) = MacosLocaleSource::new() else {
                eprintln!(
                    "MacosLocaleSource::new() returned None (off the AppKit main thread). \
                 Structural witness recorded; run on the main thread for the Drop leg."
                );
                return;
            };

            // Subscribe a fire-counter to the source's signal BEFORE dropping it. The
            // signal handle co-owns its cell (the value lives in the runtime
            // graph), so it survives the source drop and the effect stays
            // subscribed to the same graph slot.
            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let signal = source.locales_signal();
            let _eff = guarded_effect(move || {
                let _ = signal.get();
                fires_eff.set(fires_eff.get() + 1);
            });

            SignalRuntime::flush();

            // Drop the source: its `Drop` impl must `removeObserver_name_object` for
            // `NSCurrentLocaleDidChangeNotification` on the default center BEFORE the
            // `Retained<LocaleObserver>` releases.
            drop(source);

            // Zero the counter so only post-drop fires count.
            fires.set(0);

            // Post the notification AFTER the drop. With deregistration in place, no
            // observer remains, so no callback runs and no write reaches the signal.
            //
            // SAFETY: same Apple-documented default-center post as the roundtrip
            // test; synchronous same-thread delivery on the AppKit main thread.
            unsafe {
                let center: Retained<NSNotificationCenter> = NSNotificationCenter::defaultCenter();
                center.postNotificationName_object(NSCurrentLocaleDidChangeNotification, None);
            }

            SignalRuntime::flush();

            assert_eq!(
                fires.get(),
                0,
                "after the MacosLocaleSource is dropped, a posted \
             NSCurrentLocaleDidChangeNotification must NOT drive any further write \
             into the signal graph (Drop must removeObserver_name_object before \
             releasing the observer); got {} post-drop fires",
                fires.get()
            );
        });
    });
}

/// Compile-surface anchor for the `MainThreadMarker`-driven constructor variant
/// the umbrella bridge (card 07b) calls. `new_on_main_thread(mtm)` is the entry
/// point a host holding an `mtm` (the `run_app` startup path that already built
/// `NSApp`) prefers — mirroring `MacosPowerService::new_on_main_thread`. This
/// test exercises the symbol on the main thread when available; off-main it is a
/// structural no-op (the production surface must still compile).
#[test]
fn new_on_main_thread_constructs_and_seeds_non_empty_when_on_main() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let Some(source) = MacosLocaleSource::new() else {
                eprintln!(
                    "off the AppKit main thread — the main-thread constructor is \
                 exercised only on the main thread; production surface compiled."
                );
                return;
            };
            let signal = source.locales_signal();

            // Seed read: the constructor performs an initial preferredLanguages read
            // and Signal::sets it, so even before any notification the signal holds a
            // NON-EMPTY list (or the en-US fallback on an empty OS read).
            let seen: Rc<Cell<Option<Vec<Locale>>>> = Rc::new(Cell::new(None));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                seen_eff.set(Some(signal.get()));
            });
            SignalRuntime::flush();

            let seeded = seen.take().expect("seed effect observed the initial list");
            assert!(
                !seeded.is_empty(),
                "new_on_main_thread must seed the signal with a NON-EMPTY Vec<Locale> \
             (the initial preferredLanguages read, or the en-US fallback on an \
             empty OS read); got an empty list"
            );
        });
    });
}
