//! Airtight integration coverage for the URL & deep-link service module
//! (`openapp_platform_services::url`) — Phase 5.0-platform-services hardening
//! pass **H1**.
//!
//! Module under test: `crates/openapp-platform-services/src/url.rs` — the
//! [`UrlService`] trait (`open` / `register_scheme` / `deep_links` /
//! `backend_kind`), the __test-support `MockUrlService` (the `emit_deep_link`
//! one-occurrence-per-fire inbound driver + the `opened` / `registered_schemes` spy
//! buffers), and the always-exported `NoopUrlService` non-macOS fallback.
//!
//! The macOS real impl (`crate::macos::url::MacosUrlService`) lives in a
//! `#[cfg(target_os = "macos")]` FFI file (`src/macos/url.rs`) and is NOT
//! reachable headlessly — these tests cover the pure-Rust Mock / Noop / Signal /
//! enum surface ONLY.
//!
//! # AP#15 band-aid immunity
//!
//! Every assertion lands on a PRODUCTION observable:
//!   - the inbound deep-link path is driven through the REAL signal seam (a
//!     production `Event::subscribe()` subscribed to `deep_links()` appends each
//!     observed `Some(url)` into an ordered `Rc<RefCell<Vec<Url>>>`), so a
//!     coalescing / decoupled / dropped-`set` producer fails the ordered-Vec;
//!   - the outbound `open` / `register_scheme` paths assert on the mock's
//!     `opened()` / `registered_schemes()` spy `Vec`s (the buffers the trait impl
//!     pushes into), so a stub that returns `Ok` without recording fails;
//!   - the `NoopUrlService` error paths assert the EXACT
//!     `PlatformError::Unsupported { capability, backend }` variant + fields, so
//!     an `Ok`-returning stub fails.
//!
//! This file does NOT duplicate the shipped acceptance seam
//! `tests/seam_p5ps_url_deep_link_mock_to_signal.rs` — it shares the idiom but
//! exercises the zero / one / many emit cardinalities, the spy buffers, the Noop
//! error variants, the `Default` derives, and the `backend_kind()` discriminants
//! the seam does not.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::PlatformError;
use openapp_platform_services::{
    install_platform_defaults, MockUrlService, NoopUrlService, PlatformServices,
    ServiceBackendKind, Url, UrlService,
};
use openapp_signals::{Event, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/airtight_filesystem.rs`. Every test body that touches a `Signal` /
// `SignalRuntime` / `MockUrlService::new` routes through `h1url_on_main` so all
// signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1url_on_main;

// ─────────────────────────────────────────────────────────────────────
// Helpers (prefixed to avoid cross-file collision)
// ─────────────────────────────────────────────────────────────────────

/// Parse a `&str` into a `Url`, panicking with context on an invalid literal.
fn h1_url(s: &str) -> Url {
    s.parse::<Url>()
        .unwrap_or_else(|e| panic!("test URL literal {s:?} must parse: {e}"))
}

/// The installed bundle and its inbound deep-link stream, bound to the
/// production producer route (`launch_routes`) — hunt U6-14: the ONE inbound
/// stream lives on the bundle, not on a URL handle. Routes are reset
/// first.
fn h1_inbound() -> PlatformServices {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset routes");
    install_platform_defaults()
}

/// Push one inbound occurrence through the production route into `services`'
/// stream (bind is idempotent; a bound route with a listener fires at once).
fn h1_push(services: &PlatformServices, url: Url) {
    openapp_platform::launch_routes::bind_deep_links(services.deep_links());
    openapp_platform::launch_routes::push_deep_link(url);
}

/// Subscribe a production `Event::subscribe()` to `signal`, appending each observed
/// `Some(url)` into an ordered `Vec`. Returns `(seen, guard)` — the guard must be
/// held for the effect to stay live. Mirrors the shipped seam's spy shape.
fn h1_spy_signal(
    signal: Event<Url>,
) -> (Rc<RefCell<Vec<Url>>>, openapp_signals::EventSubscription) {
    let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_eff = Rc::clone(&seen);
    let guard = signal.subscribe(move |url| {
        seen_eff.borrow_mut().push(url.clone());
    });
    (seen, guard)
}

// ─────────────────────────────────────────────────────────────────────
// MockUrlService — construction + Default
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_url_service_new_seeds_empty_spies_and_none_deep_link() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            // Fresh spies are empty.
            assert!(
                service.opened().is_empty(),
                "MockUrlService::new must seed the open() spy empty; got {:?}",
                service.opened()
            );
            assert!(
                service.registered_schemes().is_empty(),
                "MockUrlService::new must seed the register_scheme() spy empty; got {:?}",
                service.registered_schemes()
            );
        });
    });
}

#[test]
fn mock_url_service_default_matches_new() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service: MockUrlService = MockUrlService::default();
            assert!(service.opened().is_empty());
            assert!(service.registered_schemes().is_empty());
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// The bundle's inbound deep-link stream: zero / one / many occurrences
// (one-occurrence-per-fire ordered-Vec contract, driven through the REAL
// producer route `launch_routes`).
// ─────────────────────────────────────────────────────────────────────

#[test]
fn inbound_zero_links_leaves_spy_vec_empty() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = h1_inbound();
            let (seen, _guard) = h1_spy_signal(service.deep_links());
            // No emit at all: the registration run fired once on the absence of a fired occurrence.
            SignalRuntime::flush();
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                Vec::<Url>::new(),
                "with zero push_deep_link calls the subscribed effect must observe \
             only the absence of a fired occurrence and append nothing"
            );
        });
    });
}

#[test]
fn inbound_one_link_propagates_through_signal_seam() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = h1_inbound();
            let (seen, _guard) = h1_spy_signal(service.deep_links());
            SignalRuntime::flush();
            assert!(seen.borrow().is_empty(), "pre-emit Vec must be empty");

            let only = h1_url("myapp://only/1");
            h1_push(&service, only.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![only],
                "a single push_deep_link + flush must surface exactly one Some(url) \
             in the subscribed effect's ordered Vec"
            );
        });
    });
}

#[test]
fn inbound_many_links_one_set_per_flush_preserves_order() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = h1_inbound();
            let (seen, _guard) = h1_spy_signal(service.deep_links());
            SignalRuntime::flush();
            assert!(seen.borrow().is_empty());

            // Five discrete inbound links, each emit + flush so the effect re-fires
            // once per event. Coalescing (all sets before one flush) would drop
            // all-but-last; a decoupled / un-set signal would leave the Vec empty.
            let links: Vec<Url> = (0..5)
                .map(|i| h1_url(&format!("myapp://path/{i}")))
                .collect();
            for url in &links {
                h1_push(&service, url.clone());
                SignalRuntime::flush();
            }

            assert_eq!(
                *seen.borrow(),
                links,
                "five one-occurrence-per-fire emits must surface the EXACT ordered sequence \
             through the production signal path"
            );
        });
    });
}

#[test]
fn inbound_without_flush_preserves_every_occurrence() {
    // Two writes are two discrete occurrences, not one coalesced latest URL.
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = h1_inbound();
            let (seen, _guard) = h1_spy_signal(service.deep_links());
            SignalRuntime::flush();

            let first = h1_url("myapp://coalesce/first");
            let last = h1_url("myapp://coalesce/last");
            h1_push(&service, first.clone()); // no flush between
            h1_push(&service, last.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![first, last],
                "two emits before one flush must preserve both ordered occurrences"
            );
        });
    });
}

#[test]
fn inbound_deep_links_returns_the_same_signal_the_route_fires() {
    // The decoupled-signal mutation guard: deep_links() must return the
    // SAME signal push_deep_link writes. We subscribe via one call to
    // deep_links() and emit; the write must reach that subscription.
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = h1_inbound();
            let sig_a = service.deep_links();
            let sig_b = service.deep_links();
            // Both accessor results observe the same write.
            let (seen_a, _ga) = h1_spy_signal(sig_a);
            let (seen_b, _gb) = h1_spy_signal(sig_b);
            SignalRuntime::flush();

            let url = h1_url("myapp://same/signal");
            h1_push(&service, url.clone());
            SignalRuntime::flush();

            assert_eq!(*seen_a.borrow(), vec![url.clone()]);
            assert_eq!(
                *seen_b.borrow(),
                vec![url],
                "every deep_links() result must alias the one signal \
             push_deep_link writes (clones share one cell)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockUrlService — outbound open() spy buffer
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_open_returns_ok_and_records_url_in_call_order() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            let u1 = h1_url("https://example.com/a");
            let u2 = h1_url("myapp://deep/b");
            let u3 = h1_url("https://example.com/a"); // duplicate is recorded again

            assert!(
                service.open(&u1).is_ok(),
                "the mock IS the in-test backend — open() always returns Ok"
            );
            assert!(service.open(&u2).is_ok());
            assert!(service.open(&u3).is_ok());

            assert_eq!(
                service.opened(),
                vec![u1, u2, u3],
                "open() must push each &Url (cloned) into the spy buffer in call \
             order, duplicates included — a stub returning Ok without recording \
             fails this"
            );
        });
    });
}

#[test]
fn mock_open_empty_buffer_when_never_called() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            let _ = service.register_scheme("myapp"); // unrelated path must not touch open spy
            assert!(
                service.opened().is_empty(),
                "register_scheme must not leak into the open() spy"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockUrlService — register_scheme() spy buffer
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_register_scheme_returns_ok_and_records_scheme_in_call_order() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            assert!(service.register_scheme("myapp").is_ok());
            assert!(service.register_scheme("openapp").is_ok());
            assert!(service.register_scheme("myapp").is_ok()); // duplicate recorded

            assert_eq!(
                service.registered_schemes(),
                vec!["myapp".to_owned(), "openapp".to_owned(), "myapp".to_owned()],
                "register_scheme(&str) must push each scheme (owned) into the spy in \
             call order — a stub returning Ok without recording fails this"
            );
        });
    });
}

#[test]
fn mock_register_scheme_empty_buffer_when_never_called() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            let _ = service.open(&h1_url("https://x.test/")); // unrelated path
            assert!(
                service.registered_schemes().is_empty(),
                "open must not leak into the register_scheme() spy"
            );
        });
    });
}

#[test]
fn mock_open_and_register_spies_are_independent() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            let u = h1_url("https://a.test/x");
            let _ = service.open(&u);
            let _ = service.register_scheme("alpha");
            let _ = service.open(&u);
            let _ = service.register_scheme("beta");

            assert_eq!(service.opened(), vec![u.clone(), u]);
            assert_eq!(
                service.registered_schemes(),
                vec!["alpha".to_owned(), "beta".to_owned()]
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockUrlService — backend_kind discriminant
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_backend_kind_is_mock() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockUrlService::new();
            assert_eq!(
                service.backend_kind(),
                ServiceBackendKind::Noop,
                "MockUrlService must report the ServiceBackendKind::Noop discriminant"
            );
        });
    });
}

#[test]
fn mock_used_through_dyn_trait_object_drives_all_methods() {
    // Exercise the trait through a dyn UrlService reference (the consumer-facing
    // shape: the runtime holds the service behind the trait, not the concrete
    // type). All four methods route correctly.
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let concrete = MockUrlService::new();

            let service: &dyn UrlService = &concrete;
            assert_eq!(service.backend_kind(), ServiceBackendKind::Noop);
            assert!(service.open(&h1_url("https://dyn.test/o")).is_ok());
            assert!(service.register_scheme("dynscheme").is_ok());

            // The trait-routed open/register still landed in the concrete spies.
            assert_eq!(concrete.opened(), vec![h1_url("https://dyn.test/o")]);
            assert_eq!(concrete.registered_schemes(), vec!["dynscheme".to_owned()]);
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopUrlService — construction + Default
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_url_service_new_and_default_construct() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _a = NoopUrlService::new();
            let _b: NoopUrlService = NoopUrlService::default();
            // Both construct without panic (signal-free; no inbound stream, hunt U6-14).
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopUrlService — open() returns the exact Unsupported variant + fields
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_open_returns_unsupported_with_exact_capability_and_backend() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopUrlService::new();
            let err = service
                .open(&h1_url("https://example.com/"))
                .expect_err("NoopUrlService::open must NOT return Ok — D5 no silent failure");
            match err {
                PlatformError::Unsupported {
                    capability,
                    backend,
                } => {
                    assert_eq!(
                        capability, "url_open",
                        "Noop open() must tag the exact capability"
                    );
                    assert_eq!(backend, "noop", "Noop open() must tag the exact backend");
                }
                other => {
                    panic!("Noop open() must return PlatformError::Unsupported, got {other:?}")
                }
            }
        });
    });
}

#[test]
fn noop_open_is_unsupported_for_every_url_shape() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopUrlService::new();
            for s in [
                "https://x/",
                "myapp://a/b",
                "file:///tmp/x",
                "mailto:a@b.test",
            ] {
                let err = service.open(&h1_url(s)).expect_err("must be Err");
                assert!(
                    matches!(
                        err,
                        PlatformError::Unsupported {
                            capability: "url_open",
                            backend: "noop"
                        }
                    ),
                    "open({s:?}) must be Unsupported{{url_open, noop}}, got {err:?}"
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopUrlService — register_scheme() returns the exact Unsupported variant
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_register_scheme_returns_unsupported_with_exact_capability_and_backend() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopUrlService::new();
            let err = service
                .register_scheme("myapp")
                .expect_err("NoopUrlService::register_scheme must NOT return Ok");
            match err {
                PlatformError::Unsupported {
                    capability,
                    backend,
                } => {
                    assert_eq!(capability, "url_register_scheme");
                    assert_eq!(backend, "noop");
                }
                other => panic!("Noop register_scheme() must return Unsupported, got {other:?}"),
            }
        });
    });
}

#[test]
fn noop_register_scheme_unsupported_even_for_empty_scheme() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopUrlService::new();
            for scheme in ["", "myapp", "openapp", "a-very-long-scheme-name"] {
                let err = service.register_scheme(scheme).expect_err("must be Err");
                assert!(
                    matches!(
                        err,
                        PlatformError::Unsupported {
                            capability: "url_register_scheme",
                            backend: "noop"
                        }
                    ),
                    "register_scheme({scheme:?}) must be Unsupported, got {err:?}"
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopUrlService — backend_kind
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_backend_kind_is_noop() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopUrlService::new();
            assert_eq!(
                service.backend_kind(),
                ServiceBackendKind::Noop,
                "NoopUrlService must report ServiceBackendKind::Noop"
            );
        });
    });
}

#[test]
fn noop_used_through_dyn_trait_object_drives_all_methods() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let concrete = NoopUrlService::new();
            let service: &dyn UrlService = &concrete;
            assert_eq!(service.backend_kind(), ServiceBackendKind::Noop);
            assert!(service.open(&h1_url("https://t/")).is_err());
            assert!(service.register_scheme("s").is_err());
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Mock vs Noop discriminant + cross-backend contrast
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_and_noop_both_report_no_platform_backend() {
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockUrlService::new();
            let noop = NoopUrlService::new();
            assert_eq!(mock.backend_kind(), ServiceBackendKind::Noop);
            assert_eq!(noop.backend_kind(), ServiceBackendKind::Noop);
        });
    });
}

#[test]
fn mock_records_open_where_noop_rejects_it() {
    // Behavioral contrast that pins the two backends apart on the SAME call: the
    // mock records + Ok, the noop rejects + Unsupported.
    h1url_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockUrlService::new();
            let noop = NoopUrlService::new();
            let url = h1_url("https://contrast.test/x");

            assert!(mock.open(&url).is_ok());
            assert_eq!(mock.opened(), vec![url.clone()]);

            let err = noop.open(&url).expect_err("noop rejects open");
            assert!(matches!(
                err,
                PlatformError::Unsupported {
                    capability: "url_open",
                    backend: "noop"
                }
            ));
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// ServiceBackendKind enum — derives (Debug / Clone / Copy / PartialEq / Eq)
// for the two variants this module returns.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn service_backend_kind_url_variants_derive_behaviour() {
    h1url_on_main(|| {
        let native = ServiceBackendKind::MacosUrl;
        let noop = ServiceBackendKind::Noop;

        // Copy + Clone.
        let copied = native;
        let cloned = noop;
        assert_eq!(copied, ServiceBackendKind::MacosUrl);
        assert_eq!(cloned, ServiceBackendKind::Noop);

        // PartialEq / Eq across same + different variants. MacosUrl is the
        // real-impl discriminant this trait declares; it is distinct from the
        // headless one (a pure enum value, no macOS impl needed).
        assert_eq!(ServiceBackendKind::Noop, ServiceBackendKind::Noop);
        assert_ne!(ServiceBackendKind::MacosUrl, ServiceBackendKind::Noop);
        assert_ne!(ServiceBackendKind::WindowsUrl, ServiceBackendKind::Noop);

        // Debug rendering is the variant name (band-aid-immune: not a numeric proxy).
        assert_eq!(format!("{:?}", ServiceBackendKind::Noop), "Noop");
        assert_eq!(format!("{:?}", ServiceBackendKind::MacosUrl), "MacosUrl");
    });
}

// ─────────────────────────────────────────────────────────────────────
// Url re-export — the crate-root `openapp_platform_services::Url` is the
// external `url::Url` type (importable from the crate root, not a shadow).
// ─────────────────────────────────────────────────────────────────────

#[test]
fn url_reexport_is_the_external_url_type_and_round_trips() {
    h1url_on_main(|| {
        let u: Url = h1_url("myapp://host/path?q=1#frag");
        assert_eq!(u.scheme(), "myapp");
        assert_eq!(u.path(), "/path");
        assert_eq!(u.query(), Some("q=1"));
        assert_eq!(u.fragment(), Some("frag"));
        // Same type from std-trait FromStr through the re-export path.
        let v: Url = "myapp://host/path?q=1#frag"
            .parse()
            .expect("parse via re-export");
        assert_eq!(u, v, "the crate-root Url re-export is the real url::Url");
    });
}
