//! INTENTIONAL RED — Phase5.0-platform-services service "url" (UrlService surface).
//!
//! EXPECTED TO FAIL until Phase5.0-platform-services cards **p5ps url-(a)/(b)1**
//! land `src/url.rs` (the `UrlService` trait + `NoopUrlService` non-macOS
//! fallback) + the `PlatformUrlService` cfg alias + the crate-root re-exports in
//! `src/lib.rs`.
//!
//! ## Gap (file:line)
//! `docs/CRATES.md` Crate 19 (~:3296-3431) lists `UrlService` among the seven
//! v0.1 trait shapes and `docs/PLATFORM_SERVICES.md:132-146` ("URL & Deep-Link
//! Handling") specifies the trait. The reconciled v0.1 surface
//! (`docs/build/phase5.0-platform-services/DECISIONS.md` §Url D2/D3/D8 lines
//! 114-122, 221, 268-269, 336-355) is:
//!   - `fn open(&self, url: &Url) -> Result<(), PlatformError>` (CRATES.md `&Url`
//!     = the `url::Url` type, D8 — NOT PS.md's `&str`);
//!   - `fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError>`
//!     (CRATES.md singular, NOT PS.md plural `register_schemes(&[&str])`);
//!   - `fn deep_links(&self) -> Event<Url>` (cross-cutting #1 —
//!     `Signal`, NOT PS.md's raw `on_deep_link(DeepLinkListener)` callback, D2).
//! No production wiring delivers this: `crates/openapp-platform-services/src/url.rs`
//! **does not exist** (re-derived `main`, 2026-06-16), and `src/lib.rs` declares
//! no `pub mod url`, no `UrlService` / `NoopUrlService` re-export, and no
//! `PlatformUrlService` alias (the shipped `lib.rs` exports only power / locale /
//! menu / status_item).
//!
//! ## Why this is RED (not a band-aid-able compile/setup error)
//! This is a **SOURCE-PRESENCE** guard, the established house shape for a
//! greenfield API surface that has no type to assert against yet (direct
//! precedent in THIS crate: `tests/spec_red_p5i18n_locale_source_surface.rs`,
//! and the earlier `tests/spec_red_arch_s11_platform_1.rs` /
//! `spec_red_arch_s11_platform_2.rs`). It uses only `std::fs` — it compiles
//! today with no new API named and no dev-dependency change. It is the public-
//! surface SHAPE guard authorable under planning-only constraints: every
//! *behavioral* observable for `url` (e.g. the `MockUrlService.trigger` →
//! `deep_links` → subscribed-effect seam, the macOS
//! `application:openURLs:` / `NSWorkspace::openURL` round-trip seam) requires
//! types that do not exist yet — the `UrlService` trait, `NoopUrlService`,
//! `MockUrlService`. The AP#15 behavioral weight for the deep-link signal WIRING
//! is carried by the per-card behavioral seams named in the cards; this witness
//! guards the SHAPE so the signature can't drift from the frozen surface.
//!
//! Per the AP#15 RED-witness idiom (`feedback_ap15_red_witness_idiom`), each
//! assertion strips line/block comments before matching, so a signature that
//! appears only inside a doc-comment (`//! ... fn open ...`) can NOT false-green
//! the guard — only a real `impl`/`trait`-level item satisfies it.
//!
//! A missing target file is read as the empty string here (NOT `.expect()`-ed),
//! so each assertion fails at its **genuine source-presence claim** ("the spec'd
//! symbol is absent"), never at a file-not-found panic. The absence of the file
//! IS the absence of the surface — exactly what the gap asserts.
//!
//! ## Production mechanism it greens on (AP#18 revert-replay)
//! Cards **p5ps url-(a)/(b)1** green this by landing the real symbols:
//! - `src/url.rs`: the `pub trait UrlService` with the three reconciled methods
//!   above, plus the `NoopUrlService` non-macOS fallback (deep-link signal seeded
//!   to `None`; `open` returns `Err(PlatformError::Unsupported { .. })`),
//!   mirroring `src/power.rs`'s `PowerService` / `NoopPowerService` shape and
//!   `src/locale.rs`'s `LocaleSource` / `NoopLocaleSource` shape.
//! - `src/lib.rs`: `pub mod url;`, the `pub use url::{UrlService, NoopUrlService};`
//!   crate-root re-exports, and a cfg'd `PlatformUrlService` type alias
//!   (macOS → `macos::url::MacosUrlService`, else → `NoopUrlService`), mirroring
//!   the `PlatformPowerService` alias at `src/lib.rs:113-123` and
//!   `PlatformLocaleSource` at `src/lib.rs:133-143`.
//! **Reverting that module / the lib.rs alias + re-exports re-REDs every
//! assertion below** (the substrings vanish with the symbols) — the AP#18
//! revert-replay property.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT
//! add `#[ignore]`, delete it, comment it out, or weaken/invert its assertions.
//! It is RED **by design** and flips GREEN ONLY when cards p5ps url-(a)/(b)1 land
//! the real production wiring. Its RED status is not a CI failure to "fix" by
//! editing the test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on
//! `main` are the point").
//!
//! ## Registry
//! `docs/build/phase5.0-platform-services/INDEX.md` (RED-test registry; service
//! "url", cards p5ps url-(a)/(b)1). Binding decisions:
//! `docs/build/phase5.0-platform-services/DECISIONS.md` §Url (D2/D3/D8) +
//! CRATES.md Crate 19 (frozen-surface authority).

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

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments from
/// source text so a spec'd signature that appears ONLY inside a doc-comment can
/// not false-green a source-presence guard (the AP#15 RED-witness idiom —
/// `feedback_ap15_red_witness_idiom`: assert the FULL spec'd signature against
/// the comment-stripped source). This is a deliberately conservative stripper:
/// it does not parse string/char literals (none of the asserted substrings can
/// legitimately occur inside a string literal in this source file), it only
/// needs to remove comment text so the only remaining occurrence of an asserted
/// signature is a real `trait`/`impl` item.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The comment-stripped contents of `src/url.rs` (empty string if the file does
/// not exist yet — the greenfield case this witness is RED for).
fn url_src_code() -> String {
    strip_comments(&read_crate_src("src/url.rs"))
}

/// The comment-stripped contents of `src/lib.rs`.
fn lib_src_code() -> String {
    strip_comments(&read_crate_src("src/lib.rs"))
}

// SPEC-RED (a): `pub trait UrlService` is declared in src/url.rs.
//
// CRATES.md Crate 19 + PS.md §4 + DECISIONS.md §Url. The trait is the public
// surface anchor; today `src/url.rs` does not exist, so the (comment-stripped)
// substring is absent. Greens when card p5ps url-(a) lands the trait.
#[test]
fn url_service_trait_is_declared_per_crate19() {
    let src = url_src_code();
    assert!(
        src.contains("pub trait UrlService"),
        "Phase5.0-platform-services service `url` (CRATES.md Crate 19 + PS.md §4) requires a \
         `pub trait UrlService` in `src/url.rs`, mirroring `PowerService` (src/power.rs:107) and \
         `LocaleSource` (src/locale.rs:72). `src/url.rs` does not exist / the trait is absent \
         today (checked comment-stripped). Land card p5ps url-(a)."
    );
}

// SPEC-RED (b): `fn open(&self, url: &Url) -> Result<(), PlatformError>`.
//
// DECISIONS.md §Url D2/D8 (lines 114-122, 268-269): `open` takes `&Url`
// (CRATES.md, the `url::Url` type), NOT `&str` (PS.md), and returns
// `Result<(), PlatformError>`. The FULL signature is asserted comment-stripped
// so a doc-comment mention can't false-green it.
#[test]
fn url_service_open_takes_url_and_returns_platform_error_per_decisions_d2_d8() {
    let src = url_src_code();
    assert!(
        src.contains("fn open(&self, url: &Url) -> Result<(), PlatformError>"),
        "Phase5.0-platform-services service `url` (DECISIONS.md §Url D2/D8) requires \
         `fn open(&self, url: &Url) -> Result<(), PlatformError>` on the `UrlService` trait in \
         `src/url.rs` — `&Url` is the workspace `url::Url` type (CRATES.md), NOT PS.md's `&str`. \
         The signature is absent today (checked comment-stripped). Land card p5ps url-(a)."
    );
}

// SPEC-RED (c): `fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError>`.
//
// DECISIONS.md §Url (lines 121-122): SINGULAR `register_scheme(&str)` per
// CRATES.md, NOT the PS.md plural `register_schemes(&[&str])`. Full signature
// asserted comment-stripped.
#[test]
fn url_service_register_scheme_is_singular_per_decisions_d2() {
    let src = url_src_code();
    assert!(
        src.contains("fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError>"),
        "Phase5.0-platform-services service `url` (DECISIONS.md §Url) requires the SINGULAR \
         `fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError>` on \
         `UrlService` in `src/url.rs` (CRATES.md singular form, NOT PS.md's plural \
         `register_schemes(&[&str])`). Absent today (checked comment-stripped). \
         Land card p5ps url-(a)."
    );
}

// SPEC-RED (d): `fn deep_links(&self) -> Event<Url>`.
//
// DECISIONS.md §Url D2 (lines 119-120, 221): the inbound deep-link stream is a
// `Event<Url>` (cross-cutting #1 — `Signal`, NOT a raw
// `on_deep_link(DeepLinkListener)` callback), mirroring how `PowerService`
// publishes `Signal<PowerState>` and `LocaleSource` publishes
// `Signal<Vec<Locale>>`. Full signature asserted comment-stripped.
//
// Re-pointed (heat 1 lane D, hunt U6-14): the stream is an `Event<Url>` still,
// but it is owned by the installed bundle (`PlatformServices::deep_links` in
// `src/platform_defaults.rs`, surfaced as `WidgetApp::deep_links`), not by the
// app-constructible `UrlService` trait — conf_h1_one_inbound_deep_link_door
// pins its absence from the trait.
#[test]
fn url_service_deep_links_returns_signal_option_url_per_decisions_d2() {
    let src = strip_comments(&read_crate_src("src/platform_defaults.rs"));
    assert!(
        src.contains("pub fn deep_links(&self) -> openapp_signals::Event<crate::Url>"),
        "Phase5.0-platform-services service `url` (DECISIONS.md §Url D2, cross-cutting #1) \
         requires the inbound deep-link stream as a reactive `Event<Url>` (NOT PS.md's raw \
         `on_deep_link(DeepLinkListener)` callback) — owned by the installed bundle \
         (`PlatformServices::deep_links`, hunt U6-14). Absent (checked comment-stripped)."
    );
}

// SPEC-RED (e): `NoopUrlService` non-macOS fallback in src/url.rs.
//
// DECISIONS.md §Noop (lines 349-355): a `Noop<Svc>` always-exported fallback,
// like `NoopPowerService` / `NoopLocaleSource`. `NoopUrlService::open` errors
// `Unsupported`; its `deep_links` is seeded to `None`. The type name is
// asserted comment-stripped.
#[test]
fn noop_url_service_exists_per_decisions_noop_rule() {
    let src = url_src_code();
    assert!(
        src.contains("NoopUrlService"),
        "Phase5.0-platform-services service `url` (DECISIONS.md §Noop) requires a \
         `NoopUrlService` non-macOS fallback in `src/url.rs` (deep-link signal seeded to \
         `None`; `open` returns `Err(PlatformError::Unsupported {{ .. }})`), mirroring \
         `NoopPowerService` (src/power.rs:203) / `NoopLocaleSource` (src/locale.rs:169). \
         Absent today (checked comment-stripped). Land card p5ps url-(b)1."
    );
}

// SPEC-RED (f): lib.rs declares a `PlatformUrlService` cfg alias.
//
// DECISIONS.md §Platform alias (lines 336-347): one `Platform<Svc>` cfg alias
// per service (macOS → `MacosUrlService`, else → `NoopUrlService`), mirroring
// `PlatformPowerService` (lib.rs:113-123) / `PlatformLocaleSource`
// (lib.rs:133-143). Asserted comment-stripped against `src/lib.rs`.
// Re-pointed (card api-host-neutral): the selector is the `PlatformUrlService`
// newtype in `src/host_services.rs`, re-exported at the crate root; was a cfg'd
// type alias in `src/lib.rs`.
#[test]
fn host_services_declares_the_platform_url_service_newtype_per_decisions_platform_rule() {
    let src = strip_comments(&read_crate_src("src/host_services.rs"));
    assert!(
        src.contains("pub struct PlatformUrlService"),
        "Phase5.0-platform-services service `url` (DECISIONS.md §Platform alias) requires \
         the `PlatformUrlService` selector (macOS → `MacosUrlService`, Windows → \
         `WindowsUrlService`, Linux → `LinuxUrlService`, else → `NoopUrlService`) as ONE \
         newtype in `src/host_services.rs`, the same type on every host (policy P4). The \
         shipped `host_services.rs` declares no such newtype (checked comment-stripped)."
    );
    assert!(
        lib_src_code().contains("PlatformUrlService"),
        "the newtype must be re-exported at the crate root (checked comment-stripped)"
    );
}

// SPEC-RED (g): lib.rs re-exports the `UrlService` + `NoopUrlService` surface.
//
// DECISIONS.md §Noop (line 354 "Each `Noop*` is `pub use`'d at the crate root
// unconditionally") + the shipped power/locale re-export precedent
// (lib.rs:71/79). The crate root must surface `UrlService` and `NoopUrlService`
// via a `pub use url::{ .. }`. Asserted comment-stripped against `src/lib.rs`.
#[test]
fn lib_reexports_url_service_surface_per_crate_root_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod url");
    let reexports_trait = src.contains("UrlService");
    let reexports_noop = src.contains("NoopUrlService");
    assert!(
        has_mod && reexports_trait && reexports_noop,
        "Phase5.0-platform-services service `url` (DECISIONS.md §Noop + power/locale re-export \
         precedent at lib.rs:55-79) requires `src/lib.rs` to `pub mod url;` and `pub use` the \
         `UrlService` trait + `NoopUrlService` fallback at the crate root, mirroring \
         `pub use power::{{NoopPowerService, PowerService, ..}}` (lib.rs:71) / \
         `pub use locale::{{LocaleSource, NoopLocaleSource}}` (lib.rs:79). Today: \
         pub-mod-url={has_mod}, names-UrlService={reexports_trait}, \
         names-NoopUrlService={reexports_noop} (checked comment-stripped). \
         Land cards p5ps url-(a)/(b)1."
    );
}
