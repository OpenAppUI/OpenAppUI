//! INTENTIONAL RED — Phase5.0-i18n entry C7 (OS locale plumbing).
//!
//! EXPECTED TO FAIL until Phase5.0-i18n card **p5i18n-12** lands the
//! `LocaleSource` trait + the macOS `NSCurrentLocaleDidChangeNotification`
//! observer + the `PlatformLocaleSource` cfg alias in this crate.
//!
//! ## Gap (file:line)
//! `docs/PLATFORM_SERVICES.md:289` documents the lifecycle variant
//! `LocaleChanged(Locale)` — "User's locale or input language changed." No
//! production wiring delivers it: there are **zero** `preferredLanguages` /
//! `NSCurrentLocaleDidChangeNotification` hits anywhere in the workspace
//! (re-derived `main`, 2026-06-10; see `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md`
//! §4 "OS locale plumbing" row), `crates/openapp-platform-services/src/locale.rs`
//! and `crates/openapp-platform-services/src/macos/locale.rs` **do not exist**,
//! and `src/lib.rs` declares no `PlatformLocaleSource` alias.
//!
//! ## Why this is RED (not a band-aid-able compile/setup error)
//! This is a **SOURCE-PRESENCE** guard, the established house shape for a
//! greenfield API surface that has no type to assert against yet (precedent in
//! THIS crate: `tests/spec_red_arch_s11_platform_1.rs` /
//! `spec_red_arch_s11_platform_2.rs`). It uses only `std::fs` — it compiles
//! today with no new API named and no dev-dependency change. It is the ONLY
//! RED authorable under planning-only constraints for C7: every *behavioral*
//! observable (post `NSCurrentLocaleDidChangeNotification` on `defaultCenter`
//! → observer callback → `preferredLanguages` re-read → `Signal::set(Vec<Locale>)`
//! → umbrella bridge effect → `LocaleService` negotiation → active-locale write)
//! requires types that do not exist yet — the `LocaleSource` trait, and even
//! `openapp_geo::Locale` (C1-pending). The AP#15 behavioral weight for C7 is
//! carried inside card p5i18n-12 by its three in-card mutation-resistant seams
//! (the MockLocaleSource trigger seam, the macOS observer round-trip seam, and
//! the umbrella bridge-effect seam), per the plan.
//!
//! A missing target file is read as the empty string here (NOT `.expect()`-ed),
//! so each assertion fails at its **genuine source-presence claim** ("the spec'd
//! symbol is absent"), never at a file-not-found panic. The absence of the file
//! IS the absence of the plumbing — exactly what the gap asserts.
//!
//! ## Production mechanism it greens on (AP#18 revert-replay)
//! Card **p5i18n-12** greens this by landing the real symbols:
//! - `src/locale.rs`: the `LocaleSource` trait with
//!   `fn locales_signal(&self) -> Signal<Vec<openapp_geo::Locale>>` (the ordered
//!   OS preference list; first = primary), mirroring `src/power.rs`'s
//!   `PowerService::state_signal`.
//! - `src/macos/locale.rs`: a `LocaleObserver` (NSObject subclass) registered for
//!   `NSCurrentLocaleDidChangeNotification` on
//!   `NSNotificationCenter::defaultCenter()` (CRITICALLY the **default** center,
//!   not the `NSWorkspace` center `power.rs` uses), whose callback re-reads
//!   `NSLocale::preferredLanguages()`.
//! - `src/lib.rs`: a cfg'd `PlatformLocaleSource` type alias mirroring the
//!   `PlatformPowerService` alias at `src/lib.rs:90-100`.
//! **Reverting that module / the lib.rs alias re-REDs every assertion below**
//! (the substrings vanish with the symbols) — the AP#18 revert-replay property.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT
//! add `#[ignore]`, delete it, comment it out, or weaken/invert its assertions.
//! It is RED **by design** and flips GREEN ONLY when card p5i18n-12 lands the
//! real production wiring. Its RED status is not a CI failure to "fix" by editing
//! the test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main`
//! are the point").
//!
//! ## Registry
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry; card p5i18n-12).
//! Binding decisions: `docs/build/Phase5.0-i18n/DECISIONS.md` +
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` §4 / §8 (cluster C7).

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does
/// not exist yet. A missing target file is itself the absence the gap asserts,
/// so we map it to `""` rather than `.expect()`-ing — that keeps every failure
/// at the genuine source-presence assertion (the substring is absent), never at
/// a file-not-found setup panic.
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

// SPEC-RED (a): `LocaleSource` trait surface in src/locale.rs —
// PLATFORM_SERVICES.md:289 + BLAST_RADIUS §8 C7 / §4 "OS locale plumbing".
//
// The C7 plan mirrors P4.1b's `PowerService` end-to-end:
//     pub trait LocaleSource {
//         fn locales_signal(&self) -> Signal<Vec<openapp_geo::Locale>>;
//     }
// The payload is the ordered OS preference list (first = primary); the runtime/
// umbrella subscribes to it exactly as it subscribes to `PowerService::state_signal`.
// Today `src/locale.rs` does not exist, so the substring is absent. This greens
// when p5i18n-12 lands the trait with this method surface.
#[test]
fn locale_source_trait_exposes_locales_signal_per_c7() {
    let src = read_crate_src("src/locale.rs");
    assert!(
        src.contains("fn locales_signal(&self) -> Signal<Vec<"),
        "Phase5.0-i18n C7 (PLATFORM_SERVICES.md:289 `LocaleChanged(Locale)`) requires a \
         `LocaleSource` trait in `src/locale.rs` exposing \
         `fn locales_signal(&self) -> Signal<Vec<openapp_geo::Locale>>` — the ordered OS \
         preference list, mirroring `PowerService::state_signal` (src/power.rs:107-112). \
         `src/locale.rs` does not exist / the method is absent today. Land card p5i18n-12."
    );
}

// SPEC-RED (b1): macOS observer registers `NSCurrentLocaleDidChangeNotification`
// on the DEFAULT notification center — src/macos/locale.rs.
//
// Mirrors `src/macos/power.rs:209-290` (the `addObserver_selector_name_object`
// registration) but, CRITICALLY, on `NSNotificationCenter::defaultCenter()` —
// NOT the `NSWorkspace` notification center power.rs uses. The observer name is
// the static `NSCurrentLocaleDidChangeNotification` constant. Zero such hits
// exist in the workspace today (re-derived `main`). Greens when p5i18n-12 lands
// the macOS observer module.
#[test]
fn macos_locale_observer_registers_current_locale_notification_per_c7() {
    let src = read_crate_src("src/macos/locale.rs");
    assert!(
        src.contains("NSCurrentLocaleDidChangeNotification"),
        "Phase5.0-i18n C7 requires the macOS `LocaleObserver` in `src/macos/locale.rs` to \
         register `NSCurrentLocaleDidChangeNotification` (mirroring the \
         `addObserver_selector_name_object` pattern at src/macos/power.rs:209-290, but on \
         the DEFAULT center, not the NSWorkspace center). No `NSCurrentLocaleDidChange` hit \
         exists anywhere in the workspace today. Land card p5i18n-12."
    );
    assert!(
        src.contains("defaultCenter"),
        "Phase5.0-i18n C7 requires the macOS locale observer to register on \
         `NSNotificationCenter::defaultCenter()` (the DEFAULT center — locale-change \
         notifications are NOT delivered on the NSWorkspace center that power.rs uses). \
         `src/macos/locale.rs` does not name `defaultCenter` today. Land card p5i18n-12."
    );
}

// SPEC-RED (b2): macOS observer re-reads `preferredLanguages` —
// src/macos/locale.rs.
//
// The observer callback re-reads `NSLocale::preferredLanguages()` (objc2-foundation
// generated NSLocale surface), parses each BCP-47 tag via `openapp_geo::Locale`'s
// FromStr, and `Signal::set`s the resulting `Vec<Locale>`. The `preferredLanguages`
// read is the OS data source for the ordered preference list. Absent today.
#[test]
fn macos_locale_observer_reads_preferred_languages_per_c7() {
    let src = read_crate_src("src/macos/locale.rs");
    assert!(
        src.contains("preferredLanguages"),
        "Phase5.0-i18n C7 requires the macOS locale observer in `src/macos/locale.rs` to \
         re-read `NSLocale::preferredLanguages()` in its change callback (and in the \
         initial seed) — this is the OS source for the ordered locale preference list that \
         feeds `Signal::set(Vec<Locale>)`. No `preferredLanguages` hit exists in the \
         workspace today. Land card p5i18n-12."
    );
}

// SPEC-RED (c): lib.rs declares a `PlatformLocaleSource` cfg alias —
// mirroring the `PlatformPowerService` alias at src/lib.rs:90-100.
//
// User code constructs the platform-specific locale source through this alias
// (macOS → `MacosLocaleSource`; non-macOS v0.1 → `NoopLocaleSource` pinned to
// en-US) without naming `#[cfg]` branches, exactly as it does for power. The
// alias is absent in the shipped 8-export `lib.rs` today.
// Re-pointed (card api-host-neutral): the selector is the `PlatformLocaleSource`
// newtype in `src/host_services.rs`, re-exported at the crate root; was a cfg'd
// type alias in `src/lib.rs`.
#[test]
fn host_services_declares_the_platform_locale_source_newtype_per_c7() {
    let src = read_crate_src("src/host_services.rs");
    assert!(
        src.contains("pub struct PlatformLocaleSource"),
        "Phase5.0-i18n C7 requires the `PlatformLocaleSource` selector (macOS → \
         `MacosLocaleSource`, Windows → `WindowsLocaleSource`, Linux → `LinuxLocaleSource`, \
         else → `NoopLocaleSource`) as ONE newtype in `src/host_services.rs`, the same type \
         on every host (policy P4). The shipped `host_services.rs` declares no such newtype."
    );
    assert!(
        read_crate_src("src/lib.rs").contains("PlatformLocaleSource"),
        "the newtype must be re-exported at the crate root"
    );
}
