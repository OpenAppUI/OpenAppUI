//! AIRTIGHT integration coverage (H1 airtight-hardening phase) for the
//! `openapp-platform-services` **mime** module
//! (`crates/openapp-platform-services/src/mime.rs`).
//!
//! Module under test: the `MimeService` trait + the `MimeType` newtype +
//! `MockMimeService` (__test-support) + `NoopMimeService` (non-macOS fallback).
//!
//! # Scope (the pure-Rust, non-macOS-cfg surface)
//!
//! Mime is the ONE non-reactive service of the six (no `Signal<T>` stream —
//! DECISIONS.md D2 has no Mime entry), so there is no signal-seam to drive
//! here; the band-aid-immune (AP#15) observables are instead the production
//! **query-spy buffers** (`MockMimeService::queries()` / `queried_mimes()`) —
//! real `Rc<RefCell<Vec<..>>>` the trait dispatch PUSHES into BEFORE its table
//! lookup — plus the returned `Option` and the spy ordering. A hardcoded-return
//! stub of any dispatch fails the corresponding spy-leg assertion.
//!
//! The `#[cfg(target_os = "macos")]` FFI bodies (`MacosMimeService`) live in
//! `src/macos/mime.rs` — a DIFFERENT file — and CANNOT be exercised headlessly;
//! this file covers ONLY the trait / newtype / Mock / Noop pure-Rust surface.
//!
//! This file deliberately does NOT duplicate any `#[test]` name from the shipped
//! `tests/seam_p5ps_mime_mock_backend_lookup.rs` (which owns
//! `mock_backend_lookup_records_query_and_path_derives_same_mime`); every test
//! below carries an `am_` (airtight-mime) prefix to avoid collisions, and the
//! file-internal helper is `am_make_seeded_mock`.

#![forbid(unsafe_code)]

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use openapp_platform_services::{MimeService, MimeType, MockMimeService, NoopMimeService};

// ─────────────────────────────────────────────────────────────────────
// File-internal helper (am_-prefixed to avoid cross-file name collisions)
// ─────────────────────────────────────────────────────────────────────

/// A `MockMimeService` seeded with a representative `ext → MimeType` table:
/// `png → image/png`, `txt → text/plain`, `json → application/json`.
fn am_make_seeded_mock() -> MockMimeService {
    let mut mock = MockMimeService::new();
    mock.insert("png", MimeType::from("image/png"));
    mock.insert("txt", MimeType::from("text/plain"));
    mock.insert("json", MimeType::from("application/json"));
    mock
}

// ─────────────────────────────────────────────────────────────────────
// MimeType newtype — constructors, as_str, Display, FromStr (Infallible)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mimetype_from_str_ref_constructs_and_reads_back_via_as_str() {
    let m = MimeType::from("image/png");
    assert_eq!(
        m.as_str(),
        "image/png",
        "From<&str> must wrap the string verbatim and as_str() reads it back"
    );
}

#[test]
fn am_mimetype_from_owned_string_constructs_and_reads_back_via_as_str() {
    let owned: String = String::from("text/plain");
    let m = MimeType::from(owned);
    assert_eq!(
        m.as_str(),
        "text/plain",
        "From<String> must move the owned string in unchanged"
    );
}

#[test]
fn am_mimetype_from_str_and_from_string_yield_equal_values() {
    // The two `From` impls must produce identical, equal `MimeType`s.
    let from_ref = MimeType::from("application/json");
    let from_owned = MimeType::from(String::from("application/json"));
    assert_eq!(
        from_ref, from_owned,
        "From<&str> and From<String> over the same bytes must be PartialEq-equal"
    );
}

#[test]
fn am_mimetype_fromstr_is_infallible_and_accepts_any_string() {
    // FromStr::Err is std::convert::Infallible — `.parse().unwrap()` is the
    // documented witness idiom (no fallible branch).
    let m: MimeType = "image/png".parse().unwrap();
    assert_eq!(m.as_str(), "image/png");

    // Bind the result type explicitly to pin Err == Infallible at compile time.
    let parsed: Result<MimeType, Infallible> = MimeType::from_str("application/octet-stream");
    let m2 = parsed.expect("FromStr for MimeType is Infallible — never Err");
    assert_eq!(m2.as_str(), "application/octet-stream");
}

#[test]
fn am_mimetype_fromstr_accepts_even_an_empty_or_non_rfc_string() {
    // The newtype is an opaque carrier, NOT an RFC-4288 validator — any string
    // (incl. empty / nonsense) parses successfully.
    let empty: MimeType = "".parse().unwrap();
    assert_eq!(
        empty.as_str(),
        "",
        "empty string is an accepted carrier value"
    );

    let junk: MimeType = "not a mime type at all".parse().unwrap();
    assert_eq!(junk.as_str(), "not a mime type at all");
}

#[test]
fn am_mimetype_fromstr_equals_from_ref_for_same_bytes() {
    let via_parse: MimeType = "text/html".parse().unwrap();
    let via_from = MimeType::from("text/html");
    assert_eq!(
        via_parse, via_from,
        "FromStr and From<&str> over the same bytes must be equal"
    );
}

#[test]
fn am_mimetype_display_writes_the_underlying_string() {
    let m = MimeType::from("image/svg+xml");
    // Display delegates to f.write_str(&self.0) — the formatted string is the
    // raw MIME string (no quoting, no "MimeType(..)" debug wrapper).
    assert_eq!(
        format!("{m}"),
        "image/svg+xml",
        "Display must emit the bare MIME string"
    );
    assert_eq!(
        m.to_string(),
        "image/svg+xml",
        "ToString (blanket impl over Display) agrees with Display"
    );
}

#[test]
fn am_mimetype_display_differs_from_debug_form() {
    let m = MimeType::from("image/png");
    let display = format!("{m}");
    let debug = format!("{m:?}");
    assert_eq!(display, "image/png");
    // Debug derive prints the tuple-struct form; it must NOT equal the bare
    // Display string (proves Display is a hand-written impl, not the derive).
    assert_ne!(
        display, debug,
        "Display (bare string) must differ from the derived Debug (tuple form)"
    );
    assert!(
        debug.contains("MimeType"),
        "derived Debug names the type: {debug}"
    );
    assert!(
        debug.contains("image/png"),
        "derived Debug carries the wrapped value: {debug}"
    );
}

#[test]
fn am_mimetype_display_roundtrips_through_fromstr() {
    // Display then re-parse must yield an equal value (opaque carrier identity).
    let original = MimeType::from("application/vnd.api+json");
    let rendered = original.to_string();
    let reparsed: MimeType = rendered.parse().unwrap();
    assert_eq!(
        original, reparsed,
        "Display → FromStr roundtrip must preserve the value"
    );
}

// ─────────────────────────────────────────────────────────────────────
// MimeType derives — Clone, PartialEq/Eq, Hash (HashMap insert + lookup)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mimetype_clone_is_equal_to_original() {
    let m = MimeType::from("image/png");
    let c = m.clone();
    assert_eq!(m, c, "Clone must produce an equal value");
    assert_eq!(c.as_str(), "image/png", "the clone carries the same string");
}

#[test]
fn am_mimetype_partial_eq_distinguishes_distinct_values() {
    let a = MimeType::from("image/png");
    let b = MimeType::from("image/jpeg");
    assert_ne!(a, b, "different MIME strings must compare not-equal");
    // Eq reflexivity.
    assert_eq!(a, a.clone());
}

#[test]
fn am_mimetype_is_usable_as_a_hashmap_key_insert_and_lookup() {
    // Prove Hash + Eq together: insert under a MimeType key, look it up with an
    // independently-constructed equal key.
    let mut table: HashMap<MimeType, PathBuf> = HashMap::new();
    table.insert(
        MimeType::from("image/png"),
        PathBuf::from("/Applications/Preview.app"),
    );
    table.insert(
        MimeType::from("text/plain"),
        PathBuf::from("/Applications/TextEdit.app"),
    );

    let looked_up = table.get(&MimeType::from("image/png"));
    assert_eq!(
        looked_up,
        Some(&PathBuf::from("/Applications/Preview.app")),
        "a fresh equal MimeType key must hash+eq to the inserted entry"
    );

    let miss = table.get(&MimeType::from("application/json"));
    assert!(
        miss.is_none(),
        "an un-inserted key misses (proves the map is keyed by value, not present-by-default)"
    );
    assert_eq!(table.len(), 2, "two distinct keys are stored");
}

#[test]
fn am_mimetype_equal_values_hash_equal() {
    // The Hash + Eq contract: a == b ⇒ hash(a) == hash(b).
    fn am_hash_of(m: &MimeType) -> u64 {
        let mut h = DefaultHasher::new();
        m.hash(&mut h);
        h.finish()
    }
    let a = MimeType::from("application/json");
    let b: MimeType = "application/json".parse().unwrap();
    assert_eq!(a, b);
    assert_eq!(
        am_hash_of(&a),
        am_hash_of(&b),
        "equal MimeType values must hash to the same value (Hash/Eq contract)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// MockMimeService — from_extension: hit, miss, ordered query-spy
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mock_from_extension_hit_returns_seeded_mime_and_records_query() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    assert!(
        spy.borrow().is_empty(),
        "spy starts empty before any dispatch"
    );

    let svc: &dyn MimeService = &mock;
    let got = svc.from_extension("png");
    assert_eq!(
        got,
        Some(MimeType::from("image/png")),
        "seeded ext must return its MimeType from the backend table"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec!["png".to_string()],
        "the production query-spy records the dispatched ext (AP#15 band-aid immunity)"
    );
}

#[test]
fn am_mock_from_extension_miss_returns_none_but_still_records_query() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();

    let svc: &dyn MimeService = &mock;
    let miss = svc.from_extension("does-not-exist");
    assert!(
        miss.is_none(),
        "an unseeded ext is a backend miss → None (negative path)"
    );
    // The spy push is UNCONDITIONAL (precedes the lookup), so a miss still
    // proves the dispatch ran — a hardcoded `None` stub that skips the push
    // would fail this leg.
    assert_eq!(
        spy.borrow().clone(),
        vec!["does-not-exist".to_string()],
        "the query-spy records the ext even on a table MISS"
    );
}

#[test]
fn am_mock_from_extension_multiple_calls_record_in_order() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    assert_eq!(svc.from_extension("png"), Some(MimeType::from("image/png")));
    assert_eq!(
        svc.from_extension("txt"),
        Some(MimeType::from("text/plain"))
    );
    assert_eq!(svc.from_extension("nope"), None);
    assert_eq!(
        svc.from_extension("json"),
        Some(MimeType::from("application/json"))
    );

    assert_eq!(
        spy.borrow().clone(),
        vec![
            "png".to_string(),
            "txt".to_string(),
            "nope".to_string(),
            "json".to_string(),
        ],
        "the query-spy records every dispatched ext in EXACT call order (hits and misses)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// MockMimeService — from_path: derive-then-delegate + the no-ext edge
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mock_from_path_derives_ext_and_routes_through_same_query_spy() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    let got = svc.from_path(Path::new("/some/dir/photo.png"));
    assert_eq!(
        got,
        Some(MimeType::from("image/png")),
        "from_path must derive \"png\" and delegate to from_extension"
    );
    // The DERIVED ext must land in the SAME `queries` spy from_extension uses —
    // this pins the derive-then-delegate contract (AP#18 revert-replay: a
    // from_path that ignores the path or returns a hardcoded value fails here).
    assert_eq!(
        spy.borrow().clone(),
        vec!["png".to_string()],
        "from_path's DERIVED ext routes through the same query-spy as from_extension"
    );
}

#[test]
fn am_mock_from_path_no_extension_returns_none_and_records_nothing() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    // A path with NO extension: `path.extension()` is None → from_path returns
    // None via the `?` short-circuit BEFORE any delegation, so the spy stays
    // empty (the derive failed, no ext was dispatched).
    let got = svc.from_path(Path::new("/some/dir/no_extension_here"));
    assert!(
        got.is_none(),
        "a path with no extension → None (the `path.extension()?` short-circuit)"
    );
    assert!(
        spy.borrow().is_empty(),
        "no ext was derived, so the query-spy must stay EMPTY (no delegation occurred)"
    );
}

#[test]
fn am_mock_from_path_dotfile_with_no_real_extension_returns_none() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    // `Path::extension()` treats a leading-dot file with no further dot (e.g.
    // ".bashrc") as having NO extension → None, nothing recorded.
    let got = svc.from_path(Path::new("/home/user/.bashrc"));
    assert!(
        got.is_none(),
        "a leading-dot file with no further dot has no extension → None"
    );
    assert!(
        spy.borrow().is_empty(),
        "no extension derived from a bare dotfile → spy stays empty"
    );
}

#[test]
fn am_mock_from_path_uses_only_last_extension_component() {
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    // `path.extension()` returns only the final component after the last dot —
    // for "archive.tar.gz" that is "gz" (unseeded here → miss, but recorded).
    let got = svc.from_path(Path::new("archive.tar.gz"));
    assert!(
        got.is_none(),
        "the derived ext is the LAST component (\"gz\"), which is unseeded → None"
    );
    assert_eq!(
        spy.borrow().clone(),
        vec!["gz".to_string()],
        "from_path derives + dispatches only the LAST extension component (\"gz\")"
    );
}

#[test]
fn am_mock_from_path_then_from_extension_share_one_ordered_spy() {
    // Cross-method ordering: from_path's derived ext and a direct from_extension
    // call accumulate into the SAME spy, in interleaved call order.
    let mock = am_make_seeded_mock();
    let spy = mock.queries();
    let svc: &dyn MimeService = &mock;

    assert_eq!(
        svc.from_extension("txt"),
        Some(MimeType::from("text/plain"))
    );
    assert_eq!(
        svc.from_path(Path::new("a/b/c.png")),
        Some(MimeType::from("image/png"))
    );
    assert_eq!(svc.from_path(Path::new("noext")), None);
    assert_eq!(
        svc.from_extension("json"),
        Some(MimeType::from("application/json"))
    );

    assert_eq!(
        spy.borrow().clone(),
        vec![
            "txt".to_string(), // direct from_extension
            "png".to_string(), // derived by from_path("a/b/c.png")
            // from_path("noext") derives nothing → records nothing
            "json".to_string(), // direct from_extension
        ],
        "from_path-derived exts and direct from_extension calls share one ordered spy"
    );
}

// ─────────────────────────────────────────────────────────────────────
// MockMimeService — default_app_for: hit, miss, ordered MIME query-spy
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mock_default_app_for_hit_returns_seeded_path_and_records_mime() {
    let mut mock = MockMimeService::new();
    let app = PathBuf::from("/Applications/Preview.app");
    mock.seed_default_app(MimeType::from("image/png"), app.clone());

    let mime_spy = mock.queried_mimes();
    assert!(
        mime_spy.borrow().is_empty(),
        "the MIME query-spy starts empty before any default_app_for dispatch"
    );

    let svc: &dyn MimeService = &mock;
    let got = svc.default_app_for(&MimeType::from("image/png"));
    assert_eq!(
        got,
        Some(app),
        "default_app_for must return the seeded app PathBuf from the app_table"
    );
    assert_eq!(
        mime_spy.borrow().clone(),
        vec![MimeType::from("image/png")],
        "the production MIME query-spy records the queried MimeType (AP#15)"
    );
}

#[test]
fn am_mock_default_app_for_miss_returns_none_but_still_records_mime() {
    // Empty app_table (the p5ps-01 default state before any seed) → every lookup
    // misses, but the spy still records the dispatched MimeType.
    let mock = MockMimeService::new();
    let mime_spy = mock.queried_mimes();

    let svc: &dyn MimeService = &mock;
    let got = svc.default_app_for(&MimeType::from("application/json"));
    assert!(
        got.is_none(),
        "an unseeded MIME type is an app_table miss → None (negative path)"
    );
    assert_eq!(
        mime_spy.borrow().clone(),
        vec![MimeType::from("application/json")],
        "the MIME query-spy records the queried type even on a table MISS \
         (the push is unconditional, precedes the lookup)"
    );
}

#[test]
fn am_mock_default_app_for_records_multiple_mimes_in_order() {
    let mut mock = MockMimeService::new();
    mock.seed_default_app(
        MimeType::from("image/png"),
        PathBuf::from("/Applications/Preview.app"),
    );
    mock.seed_default_app(
        MimeType::from("text/plain"),
        PathBuf::from("/Applications/TextEdit.app"),
    );
    let mime_spy = mock.queried_mimes();
    let svc: &dyn MimeService = &mock;

    assert_eq!(
        svc.default_app_for(&MimeType::from("text/plain")),
        Some(PathBuf::from("/Applications/TextEdit.app"))
    );
    assert_eq!(svc.default_app_for(&MimeType::from("no/such-type")), None);
    assert_eq!(
        svc.default_app_for(&MimeType::from("image/png")),
        Some(PathBuf::from("/Applications/Preview.app"))
    );

    assert_eq!(
        mime_spy.borrow().clone(),
        vec![
            MimeType::from("text/plain"),
            MimeType::from("no/such-type"),
            MimeType::from("image/png"),
        ],
        "the MIME query-spy records every queried MimeType in EXACT call order (hits + misses)"
    );
}

#[test]
fn am_mock_ext_spy_and_mime_spy_are_independent_buffers() {
    // from_extension feeds `queries()`; default_app_for feeds `queried_mimes()` —
    // the two spies are SEPARATE and must not cross-contaminate.
    let mut mock = am_make_seeded_mock();
    mock.seed_default_app(
        MimeType::from("image/png"),
        PathBuf::from("/Applications/Preview.app"),
    );
    let ext_spy = mock.queries();
    let mime_spy = mock.queried_mimes();
    let svc: &dyn MimeService = &mock;

    let _ = svc.from_extension("png");
    let _ = svc.default_app_for(&MimeType::from("image/png"));

    assert_eq!(
        ext_spy.borrow().clone(),
        vec!["png".to_string()],
        "the ext spy holds ONLY the from_extension query"
    );
    assert_eq!(
        mime_spy.borrow().clone(),
        vec![MimeType::from("image/png")],
        "the MIME spy holds ONLY the default_app_for query"
    );
}

// ─────────────────────────────────────────────────────────────────────
// MockMimeService — spy handle aliasing + constructors
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_mock_queries_handle_is_a_clone_observing_the_same_buffer() {
    // queries() returns an Rc clone of the SAME inner buffer the dispatch
    // mutates — two independent handles see the same recorded calls.
    let mock = am_make_seeded_mock();
    let handle_a = mock.queries();
    let handle_b = mock.queries();
    let svc: &dyn MimeService = &mock;

    let _ = svc.from_extension("png");

    assert_eq!(
        handle_a.borrow().clone(),
        vec!["png".to_string()],
        "handle_a observes the recorded query"
    );
    assert_eq!(
        handle_b.borrow().clone(),
        vec!["png".to_string()],
        "handle_b (a second clone) observes the SAME buffer — they are not separate Vecs"
    );
}

#[test]
fn am_mock_queried_mimes_handle_is_a_clone_observing_the_same_buffer() {
    let mock = MockMimeService::new();
    let handle_a = mock.queried_mimes();
    let handle_b = mock.queried_mimes();
    let svc: &dyn MimeService = &mock;

    let _ = svc.default_app_for(&MimeType::from("text/plain"));

    assert_eq!(
        handle_a.borrow().clone(),
        vec![MimeType::from("text/plain")]
    );
    assert_eq!(
        handle_b.borrow().clone(),
        vec![MimeType::from("text/plain")],
        "a second queried_mimes() clone observes the SAME buffer"
    );
}

#[test]
fn am_mock_new_starts_with_empty_tables_and_empty_spies() {
    let mock = MockMimeService::new();
    let svc: &dyn MimeService = &mock;

    // Empty backend table → every from_extension misses.
    assert!(
        svc.from_extension("png").is_none(),
        "a fresh mock has an empty backend table → from_extension misses"
    );
    // Empty app_table → every default_app_for misses.
    assert!(
        svc.default_app_for(&MimeType::from("image/png")).is_none(),
        "a fresh mock has an empty app_table → default_app_for misses"
    );
    // But both spies recorded the (missed) queries.
    assert_eq!(mock.queries().borrow().clone(), vec!["png".to_string()]);
    assert_eq!(
        mock.queried_mimes().borrow().clone(),
        vec![MimeType::from("image/png")]
    );
}

#[test]
fn am_mock_default_constructor_equals_new() {
    // Default::default() routes to new() — an empty, fresh mock.
    let mock = MockMimeService::default();
    let svc: &dyn MimeService = &mock;
    assert!(
        svc.from_extension("png").is_none(),
        "Default-constructed mock has an empty backend (same as new())"
    );
    assert_eq!(
        mock.queries().borrow().clone(),
        vec!["png".to_string()],
        "the Default-constructed mock's spy records dispatches exactly like new()"
    );
}

#[test]
fn am_mock_insert_overwrites_an_existing_ext_mapping() {
    // A second insert for the same ext replaces the mapping (HashMap semantics).
    let mut mock = MockMimeService::new();
    mock.insert("dat", MimeType::from("application/octet-stream"));
    mock.insert("dat", MimeType::from("text/plain"));
    let svc: &dyn MimeService = &mock;
    assert_eq!(
        svc.from_extension("dat"),
        Some(MimeType::from("text/plain")),
        "the later insert for the same ext wins"
    );
}

#[test]
fn am_mock_seed_default_app_overwrites_an_existing_mime_mapping() {
    let mut mock = MockMimeService::new();
    mock.seed_default_app(MimeType::from("image/png"), PathBuf::from("/Apps/Old.app"));
    mock.seed_default_app(MimeType::from("image/png"), PathBuf::from("/Apps/New.app"));
    let svc: &dyn MimeService = &mock;
    assert_eq!(
        svc.default_app_for(&MimeType::from("image/png")),
        Some(PathBuf::from("/Apps/New.app")),
        "the later seed for the same MIME type wins"
    );
}

// ─────────────────────────────────────────────────────────────────────
// NoopMimeService — every method is the inert None contract
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_noop_from_extension_always_none() {
    let noop = NoopMimeService::new();
    let svc: &dyn MimeService = &noop;
    assert!(
        svc.from_extension("png").is_none(),
        "Noop from_extension is inert → None even for a 'known' extension"
    );
    assert!(
        svc.from_extension("").is_none(),
        "Noop from_extension('') is inert → None"
    );
}

#[test]
fn am_noop_from_path_always_none() {
    let noop = NoopMimeService::new();
    let svc: &dyn MimeService = &noop;
    assert!(
        svc.from_path(Path::new("/some/file.png")).is_none(),
        "Noop from_path is inert → None even with a valid extension"
    );
    assert!(
        svc.from_path(Path::new("/some/no_ext")).is_none(),
        "Noop from_path is inert → None for a path with no extension too"
    );
}

#[test]
fn am_noop_default_app_for_always_none() {
    let noop = NoopMimeService::new();
    let svc: &dyn MimeService = &noop;
    assert!(
        svc.default_app_for(&MimeType::from("image/png")).is_none(),
        "Noop default_app_for is inert → None (Option-returning, no Unsupported error: D4)"
    );
}

#[test]
fn am_noop_default_constructor_equals_new() {
    // Default::default() routes to new(); both are the same inert service.
    // The explicit `::default()` is the POINT of this test (it witnesses the
    // `Default` derive on the unit struct); keep the constructor call.
    #[allow(clippy::default_constructed_unit_structs)]
    let noop = NoopMimeService::default();
    let svc: &dyn MimeService = &noop;
    assert!(svc.from_extension("png").is_none());
    assert!(svc.from_path(Path::new("x.txt")).is_none());
    assert!(svc.default_app_for(&MimeType::from("text/plain")).is_none());
}

// ─────────────────────────────────────────────────────────────────────
// Object-safety / cross-backend discrimination
// ─────────────────────────────────────────────────────────────────────

#[test]
fn am_services_are_object_safe_as_boxed_dyn() {
    // Box<dyn MimeService> proves object-safety (every method is &self, no
    // Self: Sized); collecting heterogeneous backends proves dynamic dispatch.
    let services: Vec<Box<dyn MimeService>> = vec![
        Box::new(am_make_seeded_mock()),
        Box::new(NoopMimeService::new()),
    ];

    // The Mock looks up its seeded table; the Noop is inert — both reached via
    // the same &dyn vtable.
    assert_eq!(
        services[0].from_extension("png"),
        Some(MimeType::from("image/png")),
        "Mock backend resolves the seeded ext through dyn dispatch"
    );
    assert!(
        services[1].from_extension("png").is_none(),
        "Noop backend is inert through the same dyn dispatch"
    );
}
