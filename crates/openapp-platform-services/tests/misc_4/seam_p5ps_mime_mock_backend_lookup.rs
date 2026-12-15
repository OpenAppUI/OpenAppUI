//! INTENTIONAL RED (greenfield) — Phase 5.0-platform-services service "mime"
//! (`MockMimeService` backend-lookup + query-spy acceptance seam).
//!
//! **EXPECTED TO FAIL until Phase 5.0-platform-services card p5ps-01 lands
//! `crates/openapp-platform-services/src/mime.rs` — the `MimeService` trait, the
//! `MimeType` newtype, and the `MockMimeService` with its seeded `ext → MimeType`
//! backend table + query-spy + the `from_extension` / `from_path` trait-table
//! dispatch — plus the `src/lib.rs` re-exports.**
//!
//! Today this file does NOT COMPILE: `openapp_platform_services::MimeService`,
//! `MimeType`, and `MockMimeService` do not exist. Card p5ps-01 makes it compile
//! AND green in one landing by wiring the real mock-backed trait dispatch — the
//! "does not compile yet" state IS the greenfield-RED status.
//!
//! # is_red classification
//!
//! `is_red = false` (greenfield — **compile-then-behave**), mirroring the shipped
//! template `tests/seam_p5i18n_locale_source_mock_to_signal.rs`. This is a
//! mutation-resistant GREEN coverage seam p5ps-01 greens by landing the real
//! wiring, not by editing the test. Committed un-`#[ignore]`'d so the maker has
//! an executable target.
//!
//! # Why the assertion is band-aid-immune (the genuine downstream observable, AP#15)
//!
//! Mime is the ONLY non-reactive service (no `Signal<T>` — DECISIONS.md D2 has no
//! Mime entry), so the band-aid-immune observable is NOT an effect-read signal
//! value but the **`MockMimeService` query-spy** — a real
//! `Rc<RefCell<Vec<String>>>` the production `MimeService::from_extension`
//! dispatch PUSHES the queried extension into (in call order) BEFORE the table
//! lookup. The witness reads this production buffer, never a return-value proxy:
//!
//!   1. `from_extension("png")` returns `Some(MimeType("image/png"))` (the seeded
//!      table lookup) AND the spy `Vec` recorded EXACTLY `["png"]` — a
//!      hardcoded-return stub that skips the spy push fails the spy leg.
//!   2. `from_path("a/b/c.png")` derives `"png"` and yields the SAME `MimeType`,
//!      and the spy now records `["png", "png"]` (the second from the path
//!      derivation) — a `from_path` that does not derive-then-delegate (e.g.
//!      ignores the path, or returns a hardcoded value) fails the ordering leg.
//!
//! Both legs read the production spy state the trait method mutates + the
//! path → ext → lookup ordering, never a getter / bool flag / trace proxy.
//!
//! # The mutation that flips this seam RED (AP#18 revert-replay)
//!
//!   1. **Delete the `self.queries.borrow_mut().push(..)` line** in
//!      `MockMimeService::from_extension`: the spy `Vec` no longer records the
//!      dispatched ext → leg (b) `assert_eq!(spy, ["png", "png"])` FAILS.
//!   2. **Make `from_path` ignore the path** (e.g. call `from_extension("")` or
//!      return `None`): the path → ext → lookup ordering breaks → the
//!      same-`MimeType`/ordering legs FAIL.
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
//! (CRATES.md authority + per-service Mime resolution), D2 (Mime has NO entry —
//! non-reactive), D3 (`MimeType` newtype). Sibling shape: the locale mock→signal
//! seam `tests/seam_p5i18n_locale_source_mock_to_signal.rs` (a `Signal` seam;
//! this one is its non-reactive analogue with a query-spy instead of an effect).

#![forbid(unsafe_code)]

use std::path::Path;

use openapp_platform_services::{MimeService, MimeType, MockMimeService};

/// Coverage-shaped GREEN seam — the MIME lookup flows through the PRODUCTION mock
/// dispatch: a seeded `ext → MimeType` backend table + a query-spy that records
/// every dispatched extension. The witness asserts BOTH the returned `Option`
/// AND the production spy buffer + the path → ext → lookup ordering — never a
/// return-value-only proxy.
#[test]
fn mock_backend_lookup_records_query_and_path_derives_same_mime() {
    // Production mock, seeded `"png" → "image/png"` via the `insert` test-driver
    // (cf. `MockPowerService::trigger`, but a table insert not a `Signal::set`).
    let mut mock = MockMimeService::new();
    mock.insert("png", MimeType::from("image/png"));

    // Hold a clone of the production query-spy handle alongside the service —
    // this is the band-aid-immune observable the trait dispatch mutates.
    let spy = mock.queries();
    assert!(
        spy.borrow().is_empty(),
        "the query-spy starts empty (no dispatch has run yet)"
    );

    // Query through `&dyn MimeService` (object-safety + the real trait dispatch).
    let svc: &dyn MimeService = &mock;

    // === Leg (a): from_extension returns the seeded MIME AND records the ext ===
    let by_ext = svc.from_extension("png");
    assert_eq!(
        by_ext,
        Some(MimeType::from("image/png")),
        "from_extension(\"png\") must return the seeded Some(MimeType(\"image/png\")) \
         (the backend-table lookup)"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec!["png".to_string()],
        "the production query-spy must record EXACTLY [\"png\"] after \
         from_extension(\"png\") — a hardcoded-return stub that skips the spy \
         push fails here (AP#15 band-aid immunity)"
    );

    // === Leg (b): from_path derives the ext, yields the SAME MimeType, and
    //              routes the derived ext through the same query-spy ==========
    let by_path = svc.from_path(Path::new("a/b/c.png"));
    assert_eq!(
        by_path,
        Some(MimeType::from("image/png")),
        "from_path(\"a/b/c.png\") must derive \"png\" and yield the SAME \
         MimeType(\"image/png\") (pins path → ext → lookup delegation)"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec!["png".to_string(), "png".to_string()],
        "the query-spy must now record [\"png\", \"png\"] — the second \"png\" is \
         the extension from_path DERIVED and DELEGATED to from_extension. A \
         from_path that ignores the path / returns a hardcoded value (no \
         derive-then-delegate) fails this ordering leg (AP#18 revert-replay)"
    );

    // === Sanity: an unseeded extension is a miss (None) but STILL records the
    //             query (the dispatch ran) — pins that the spy push is
    //             unconditional, not gated on a table hit. ====================
    let miss = svc.from_extension("unknownext");
    assert!(
        miss.is_none(),
        "from_extension(\"unknownext\") is a backend miss → None"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec![
            "png".to_string(),
            "png".to_string(),
            "unknownext".to_string()
        ],
        "the query-spy records the queried ext even on a table MISS — the spy \
         push is unconditional (it precedes the lookup), so a miss still proves \
         the production dispatch ran"
    );
}
