//! INTENTIONAL RED (greenfield) — Phase 5.0-platform-services service "mime"
//! (`MimeService` / `MimeType` / `NoopMimeService` surface witness).
//!
//! **EXPECTED TO FAIL until Phase 5.0-platform-services card p5ps-01 lands
//! `crates/openapp-platform-services/src/mime.rs` (the `MimeService` trait + the
//! `MimeType` newtype + `NoopMimeService`) and the `src/lib.rs` re-exports.**
//!
//! # is_red classification
//!
//! `is_red = false` (greenfield — **compile-then-behave**). Unlike the on-disk
//! source-presence guard `tests/spec_red_p5ps_url_service_surface.rs` (which
//! reads `src/url.rs` as text and asserts substrings, `is_red = true` until the
//! file exists), THIS witness LINKS the real `MimeService` / `MimeType` /
//! `NoopMimeService` types and exercises them — so it does not compile against
//! `main` today (the types do not exist), and card p5ps-01 makes it compile AND
//! green in one landing by wiring the real trait + newtype + Noop. The
//! `spec_red_` filename prefix follows the house surface-pinning convention
//! (mirroring `spec_red_p5i18n_locale_source_surface.rs`); it is NOT a
//! stripper-fed `is_red = true` source-substring guard.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! This witness pins the EXACT reconciled CRATES.md Crate 19 `:3350-3354` surface
//! (DECISIONS.md D1/D3) at the TYPE level — a stub that omits a method, uses a
//! wrong argument/return type, drops a derive, or makes `MimeService` non-object-
//! safe FAILS TO COMPILE here. The pinned surface is the three trait methods
//! `from_extension(&self, &str) -> Option<MimeType>`,
//! `from_path(&self, &Path) -> Option<MimeType>`, and
//! `default_app_for(&self, &MimeType) -> Option<PathBuf>` on
//! `pub trait MimeService: 'static`; the `pub struct MimeType` deriving
//! `Clone + Debug + PartialEq + Eq + Hash` with
//! `as_str`/`From<&str>`/`From<String>`/`Display`/`FromStr`; and object-safety
//! (`let _: &dyn MimeService = &NoopMimeService::new();`). Plus a behavioral
//! anchor on the production path: the `NoopMimeService` all-`None` contract
//! observed THROUGH `&dyn MimeService` dispatch (a Noop that returns `Some`
//! re-REDs this — AP#18 revert-replay).
//!
//! # AP#18 revert-replay
//!
//! Renaming `from_extension` / changing its return to `Option<String>` makes
//! this file fail to compile (the surface drift is caught); making
//! `NoopMimeService::from_extension` return `Some(..)` flips the behavioral
//! anchor RED. Reverting either re-greens.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! This is a committed AP#15 acceptance witness on `main`. Card p5ps-01 greens
//! it by landing the real wiring, not by editing the test.
//!
//! # Registry
//!
//! `docs/build/phase5.0-platform-services/INDEX.md` §6.B (Mime, card p5ps-01).
//! Binding decisions: `docs/build/phase5.0-platform-services/DECISIONS.md` D1
//! (CRATES.md authority + per-service Mime resolution), D3 (`MimeType` newtype),
//! D4 (no `Result` alias — Mime is `Option`-returning). Sibling shape: the url
//! surface guard `tests/spec_red_p5ps_url_service_surface.rs` + the locale
//! surface guard `tests/spec_red_p5i18n_locale_source_surface.rs`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::str::FromStr;

use openapp_platform_services::{MimeService, MimeType, NoopMimeService};

/// Surface + behavioral anchor: the real `MimeService` / `MimeType` /
/// `NoopMimeService` link (compile-time surface pin) AND the `NoopMimeService`
/// all-`None` contract holds THROUGH `&dyn MimeService` dynamic dispatch
/// (object-safety + behavior). A stub omitting a method / using a wrong type
/// fails to compile; a Noop that returns `Some` fails the behavioral anchor.
#[test]
fn mime_service_surface_links_and_noop_returns_none_through_dyn_dispatch() {
    // --- `MimeType` newtype surface (D3): the documented constructors +
    //     accessors compile and round-trip the wrapped RFC-4288 string.
    let from_ref: MimeType = MimeType::from("image/png");
    let from_owned: MimeType = MimeType::from(String::from("image/png"));
    let from_parse: MimeType = MimeType::from_str("image/png").expect("infallible");

    // `as_str` reads the wrapped string; `Display` writes it; the derives give
    // `PartialEq` / `Clone` / `Debug` / `Hash` (the last via using it in a set).
    assert_eq!(from_ref.as_str(), "image/png");
    assert_eq!(format!("{from_ref}"), "image/png");
    assert_eq!(from_ref, from_owned, "From<&str> and From<String> agree");
    assert_eq!(from_ref, from_parse, "From<&str> and FromStr agree");
    let _cloned: MimeType = from_ref.clone();
    let mut set = std::collections::HashSet::new();
    set.insert(from_ref.clone()); // requires Eq + Hash
    assert!(set.contains(&from_owned), "Eq + Hash derives are present");

    // --- Object-safety: `MimeService` coerces to `&dyn MimeService` (pinned by
    //     keeping every method `&self`, no generic / `Self: Sized` method).
    let noop = NoopMimeService::new();
    let svc: &dyn MimeService = &noop;

    // --- The behavioral anchor (production path): the Noop all-`None` contract
    //     observed through dyn dispatch. A Noop that returns `Some` re-REDs this.
    assert!(
        svc.from_extension("txt").is_none(),
        "NoopMimeService::from_extension must return None through &dyn MimeService \
         dispatch (the inert non-macOS contract — DECISIONS.md §Noop)"
    );
    assert!(
        svc.from_path(Path::new("a/b/c.txt")).is_none(),
        "NoopMimeService::from_path must return None through &dyn MimeService dispatch"
    );
    let mime = MimeType::from("text/plain");
    let _app: Option<PathBuf> = svc.default_app_for(&mime);
    assert!(
        svc.default_app_for(&mime).is_none(),
        "NoopMimeService::default_app_for must return None through &dyn MimeService dispatch"
    );
}
