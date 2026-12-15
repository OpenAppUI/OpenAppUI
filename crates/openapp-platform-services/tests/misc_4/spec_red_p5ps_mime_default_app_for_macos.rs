//! INTENTIONAL — greenfield, authored at execution. Phase 5.0-platform-services
//! card **p5ps-02** ("Mime `default_app_for` + macOS resolution") acceptance
//! witness — the TWO-leg `MimeService::default_app_for` proof.
//!
//! # Why greenfield / authored-at-execution (`is_red = false`, compile-then-behave)
//!
//! `MimeType` / `MimeService` / `MockMimeService` are authored by card p5ps-01;
//! `default_app_for`'s BODIES (the mock `app_table` + the `queried_mime`
//! query-spy + the `MacosMimeService` resolution-A body) do NOT exist until THIS
//! card lands. There is no API to compile a behavioral RED witness against before
//! this card — so the witness is authored AT EXECUTION against the real bodies
//! this card writes, `is_red = false`: before this card the spy/seed assertions
//! cannot even compile (`MockMimeService::seed_default_app` / `queried_mimes` are
//! absent); after it they assert the genuine downstream effect. This mirrors the
//! shipped greenfield template `tests/seam_p5i18n_locale_source_mock_to_signal.rs`
//! and the §6.B registry row for this file (`INDEX.md:360`).
//!
//! # Two legs (per the §6.B registry observable, `INDEX.md:360`)
//!
//! 1. **Mock leg — CI** (`#[cfg(target_os = "macos")]`, runs in CI on the macOS
//!    runner; the gate for the concern). `MockMimeService` seeded
//!    `seed_default_app(MimeType::from("text/plain"),
//!    PathBuf::from("/System/Applications/TextEdit.app"))`, driven THROUGH
//!    `&dyn MimeService`. Asserts (a) `default_app_for(&MimeType::from(
//!    "text/plain"))` returns the seeded `Some(PathBuf)`; AND (b) the production
//!    query-spy `queried_mime` recorded EXACTLY `[MimeType("text/plain")]` — the
//!    real argument the trait dispatch recorded.
//!    **Band-aid-immune (AP#15):** the observable is the mutated spy `Vec` + the
//!    returned value (both genuine downstream state). A hardcoded-return stub
//!    fails leg (b) (it never recorded the argument); a wrong-table lookup fails
//!    leg (a).
//!
//! 2. **Real macOS leg — MANUAL** (`#[cfg(all(target_os = "macos", feature =
//!    "manual-tests"))]` + `#[ignore]`, NEVER CI — DECISIONS.md D9).
//!    `MacosMimeService::new()` → `default_app_for(&MimeType::from("text/plain"))`
//!    returns a `Some(PathBuf)` whose path **ends in `.app`** — a REAL
//!    LaunchServices/NSWorkspace resolution to the system's default text handler.
//!    **Band-aid-immune:** a real filesystem app-bundle path, NOT a return-value
//!    proxy / bool / trace.
//!
//! # AP#18 revert-replay (proves the witness is load-bearing)
//!
//! - Mock leg (b): revert the `queried_mime.borrow_mut().push(mime.clone())`
//!   record line in `MockMimeService::default_app_for` → the spy stays empty →
//!   leg (b) `queried_mime == [MimeType("text/plain")]` FAILS. Restore → GREEN.
//! - Mock leg (a): replace the `app_table` lookup with a hardcoded
//!   `Some(PathBuf::from("/wrong"))` → leg (a) fails. Restore → GREEN.
//! - Real leg: stub `MacosMimeService::default_app_for` to `None` (resolution C)
//!   → the manual leg's `.app`-ending assertion FAILS. Restore the resolution-(A)
//!   body → GREEN.
//!
//! # DO NOT delete. DO NOT `#[ignore]` (beyond the documented manual gate). DO
//! NOT weaken/invert the assertions. Card p5ps-02 greens it by landing the real
//! wiring, not by editing the test.
//!
//! # Registry
//!
//! `docs/build/phase5.0-platform-services/INDEX.md` §6.B (Mime, card p5ps-02).
//! Binding decisions: `DECISIONS.md` D1 (CRATES.md authority + `default_app_for`
//! `-> Option<PathBuf>`), D3 (`MimeType` newtype), D9 (manual-test gating), OQ7
//! (resolution **A** — synth file URL + `URLForApplicationToOpenURL:`).

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────────
// Mock leg — CI (macOS). `MockMimeService` is platform-independent, but the
// concern (default-app resolution) is macOS-scoped, so the CI gate is macOS per
// the §4 leg-1 spec (`#[cfg(target_os = "macos")]`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn mock_default_app_for_returns_seeded_path_and_records_queried_mime() {
    use std::path::PathBuf;

    use openapp_platform_services::{MimeService, MimeType, MockMimeService};

    // Seed the `mime → PathBuf` default-app table via the p5ps-02 test-driver.
    let mut mock = MockMimeService::new();
    let text_plain = MimeType::from("text/plain");
    let textedit = PathBuf::from("/System/Applications/TextEdit.app");
    mock.seed_default_app(text_plain.clone(), textedit.clone());

    // Hold a clone of the production MIME query-spy alongside the service — this
    // is the band-aid-immune observable the trait dispatch mutates.
    let spy = mock.queried_mimes();
    assert!(
        spy.borrow().is_empty(),
        "the MIME query-spy starts empty (no default_app_for dispatch yet)"
    );

    // Query THROUGH `&dyn MimeService` (object-safety + the real trait dispatch).
    let svc: &dyn MimeService = &mock;

    // === Leg (a): default_app_for returns the seeded path =====================
    let app = svc.default_app_for(&MimeType::from("text/plain"));
    assert_eq!(
        app,
        Some(textedit.clone()),
        "default_app_for(text/plain) must return the seeded \
         Some(PathBuf(\"/System/Applications/TextEdit.app\")) — the app_table \
         lookup. A wrong-table lookup or hardcoded path fails here."
    );

    // === Leg (b): the production spy recorded EXACTLY the queried MimeType =====
    assert_eq!(
        spy.borrow().clone(),
        vec![text_plain.clone()],
        "the production query-spy must record EXACTLY [MimeType(\"text/plain\")] \
         after default_app_for(text/plain) — a hardcoded-return stub that skips \
         the queried_mime.push fails here (AP#15 band-aid immunity / AP#18)"
    );

    // === Sanity: an unseeded MIME is a miss (None) but STILL records the query
    //             (the dispatch ran) — pins that the spy push is unconditional,
    //             not gated on a table hit (record-then-lookup ordering). =======
    let miss = svc.default_app_for(&MimeType::from("application/x-unknown"));
    assert!(
        miss.is_none(),
        "default_app_for(application/x-unknown) is an app_table miss → None"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec![text_plain, MimeType::from("application/x-unknown")],
        "the query-spy records the queried MIME even on a table MISS — the push \
         is unconditional (it precedes the lookup), so a miss still proves the \
         production dispatch ran (record-then-lookup order)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Real macOS leg: read-only LaunchServices resolution on the weekly macos-14
// runner. The returned .app path and its existence are machine-checked.
#[cfg(all(target_os = "macos", feature = "manual-tests"))]
#[test]
fn macos_default_app_for_resolves_a_real_app_bundle_path() {
    use openapp_platform_services::macos::mime::MacosMimeService;
    use openapp_platform_services::{MimeService, MimeType};

    let svc = MacosMimeService::new();

    // The real resolution-(A) path: text/plain → UTType → preferredFilenameExtension
    // → synth "a.<ext>" file URL → NSWorkspace::URLForApplicationToOpenURL: →
    // the system's default text-handler app bundle URL → PathBuf.
    let app = svc.default_app_for(&MimeType::from("text/plain"));

    let path = app.expect(
        "default_app_for(text/plain) must resolve the system's default text \
         handler to Some(PathBuf) on a real macOS box (a registered handler \
         always exists for text/plain). A None here means resolution (A) is \
         broken or stubbed (resolution C).",
    );

    // Band-aid-immune: a REAL filesystem app-bundle path, not a return-value
    // proxy. macOS app bundles are directories whose path ends in ".app".
    assert!(
        path.extension().is_some_and(|e| e == "app"),
        "the resolved default-app path must end in `.app` (a real app bundle) — \
         got {path:?}"
    );
    assert!(
        path.exists(),
        "the resolved default-app bundle must exist on disk — got {path:?}"
    );
}
