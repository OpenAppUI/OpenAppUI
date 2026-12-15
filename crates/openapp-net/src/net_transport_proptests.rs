//! Pure-compute property / fuzz suite for the net-transport core.
//!
//! Compiled IN-CRATE (a `#[cfg(test)]` child module of `ureq_client`) so it
//! exercises the REAL production symbols — `super::is_connect_kind`,
//! `super::would_exceed`, `crate::NetError::variant_name`,
//! `crate::Response::is_success` — never a local copy of the logic.
//!
//! `proptest` is deliberately NOT pulled in (it is not an `openapp-net`
//! dev-dependency, and this module does not add it). The pure
//! invariants are instead covered by EXHAUSTIVE enumeration where the domain is
//! finite (`is_success` over the full `u16` range) and by a deterministic LCG
//! fuzz plus explicit boundary/edge cases where it is not (`would_exceed`).
//! Determinism makes every failure reproducible without a saved seed.

use std::io::ErrorKind;

use super::{effective_redirect_limit, is_connect_kind, would_exceed};
use crate::{NetError, Request, Response};

/// A tiny deterministic LCG (Numerical-Recipes constants) — reproducible fuzz
/// without a `rand`/`proptest` edge.
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    /// A `usize` in `[0, 65536]` (the response read-chunk domain, inclusive).
    fn next_n(&mut self) -> usize {
        (self.next_u64() % 65537) as usize
    }
}

// ----------------------------------------------------------------------------
// is_connect_kind — totality (no panic) + exact membership.
// ----------------------------------------------------------------------------

/// The EXACT set that must classify as connect-establishment (matches the
/// production `matches!` arm). These four are the whole `true` domain.
const CONNECT_KINDS: &[ErrorKind] = &[
    ErrorKind::ConnectionRefused,
    ErrorKind::HostUnreachable,
    ErrorKind::NetworkUnreachable,
    ErrorKind::AddrNotAvailable,
];

/// A broad set of rock-stable NON-connect kinds — every one must be `false`.
/// Includes `InvalidData` (the TLS-handshake caveat) and `TimedOut`
/// (a deadline, classified as `Timeout` upstream, never `Connect`).
const NON_CONNECT_KINDS: &[ErrorKind] = &[
    ErrorKind::NotFound,
    ErrorKind::PermissionDenied,
    ErrorKind::ConnectionReset,
    ErrorKind::ConnectionAborted,
    ErrorKind::NotConnected,
    ErrorKind::AddrInUse,
    ErrorKind::BrokenPipe,
    ErrorKind::AlreadyExists,
    ErrorKind::WouldBlock,
    ErrorKind::InvalidInput,
    ErrorKind::InvalidData,
    ErrorKind::TimedOut,
    ErrorKind::WriteZero,
    ErrorKind::Interrupted,
    ErrorKind::Unsupported,
    ErrorKind::UnexpectedEof,
    ErrorKind::OutOfMemory,
    ErrorKind::Other,
];

#[test]
fn is_connect_kind_classifies_exactly_the_connect_set() {
    // Every connect-establishment kind → true.
    for &kind in CONNECT_KINDS {
        assert!(
            is_connect_kind(kind),
            "{kind:?} must classify as a connect failure"
        );
    }
    // Every other kind → false (and the call never panics — the production
    // `matches!` is total by construction, catch-all `false`).
    for &kind in NON_CONNECT_KINDS {
        assert!(
            !is_connect_kind(kind),
            "{kind:?} must NOT classify as a connect failure"
        );
    }
    // Disjointness sanity: the two sets share nothing.
    for &c in CONNECT_KINDS {
        assert!(
            !NON_CONNECT_KINDS.contains(&c),
            "the connect / non-connect enumerations must be disjoint"
        );
    }
}

// ----------------------------------------------------------------------------
// would_exceed — strict cap predicate: no overflow, boundary-exact, monotone.
// ----------------------------------------------------------------------------

#[test]
fn would_exceed_is_boundary_exact_and_never_overflows() {
    // Explicit boundary cases (small, saturation-free): `acc + n == cap` is
    // ACCEPTED (strict `>`); one more byte crosses.
    assert!(!would_exceed(0, 0, 0), "0 + 0 does not exceed 0");
    assert!(would_exceed(0, 1, 0), "0 + 1 exceeds 0");
    assert!(
        !would_exceed(10, 5, 15),
        "acc + n == cap is accepted (strict >)"
    );
    assert!(would_exceed(10, 6, 15), "acc + n == cap + 1 exceeds");
    assert!(
        !would_exceed(15, 0, 15),
        "already-at-cap with 0 more is accepted"
    );
    assert!(
        would_exceed(16, 0, 15),
        "already-over-cap exceeds even with 0 more"
    );

    // Saturation corner: a running total near u64::MAX must not overflow-panic.
    // (Physically unreachable — a Vec len is ≤ isize::MAX — but the predicate
    // must still be total.) With a finite cap it reports "exceeded".
    assert!(
        would_exceed(u64::MAX, 65536, 0),
        "a saturating total exceeds any finite cap"
    );
    assert!(
        would_exceed(u64::MAX - 1, 65536, u64::MAX - 1),
        "saturation past the cap is still an exceed"
    );
    // cap == u64::MAX is effectively no-limit: saturating total never exceeds it.
    assert!(
        !would_exceed(u64::MAX, 65536, u64::MAX),
        "an unlimited cap (u64::MAX) is never exceeded"
    );
}

#[test]
fn would_exceed_fuzz_matches_exact_arithmetic_and_is_monotone() {
    let mut rng = Lcg(0x0DDB1A5E5BAD5EED);
    for _ in 0..200_000 {
        let acc = rng.next_u64();
        let cap = rng.next_u64();
        let n = rng.next_n();
        let got = would_exceed(acc, n, cap);

        // Independent oracle in u128 — the TRUE sum, computed a different way
        // than the production saturating_add. Only assert equality where the
        // true sum fits in u64 (no saturation); the saturation corner is the
        // physically-unreachable acc≈u64::MAX region, checked structurally
        // above.
        let true_sum = acc as u128 + n as u128;
        if true_sum <= u64::MAX as u128 {
            assert_eq!(
                got,
                true_sum > cap as u128,
                "would_exceed({acc}, {n}, {cap}) must equal the exact (acc+n) > cap"
            );
        } else {
            // Saturated: for any finite cap the total is treated as exceeding.
            if cap < u64::MAX {
                assert!(got, "a saturated total must exceed a finite cap");
            }
        }

        // Monotone non-decreasing in n: appending more bytes can only push the
        // total further over the cap, never back under.
        let more = n.saturating_add((rng.next_u64() % 65537) as usize);
        assert!(
            would_exceed(acc, more, cap) >= got,
            "would_exceed must be monotone non-decreasing in n \
             (acc={acc}, n={n}→{more}, cap={cap})"
        );
    }
}

// ----------------------------------------------------------------------------
// NetError::variant_name — the redaction invariant: the reported name is a
// non-empty, payload-INDEPENDENT static alphabetic token that never echoes the
// variant's payload strings.
// ----------------------------------------------------------------------------

/// Adversarial payloads, including the variant names themselves (to catch an
/// echo), delimiter/control chars that a leak would surface, unicode, empty,
/// and a long string.
fn adversarial_payloads() -> Vec<String> {
    vec![
        String::new(),
        "InvalidUrl".to_string(),
        "Connect".to_string(),
        "secret-token=abc123".to_string(),
        "café / naïve — ☃".to_string(),
        "line1\r\nline2".to_string(),
        ": {}[]()<>\"'`".to_string(),
        "0123456789".to_string(),
        "x".repeat(4096),
    ]
}

/// Build a batch of string-payload-bearing variants from one payload.
fn string_variants(p: &str) -> Vec<NetError> {
    vec![
        NetError::InvalidUrl {
            url: p.to_string(),
            message: p.to_string(),
        },
        NetError::InvalidRequest {
            message: p.to_string(),
        },
        NetError::UnsupportedScheme {
            scheme: p.to_string(),
        },
        NetError::Connect {
            message: p.to_string(),
        },
        NetError::Io {
            message: p.to_string(),
        },
        NetError::Protocol {
            message: p.to_string(),
        },
        NetError::Encoding {
            message: p.to_string(),
        },
        // Phase 7.4 security variants that carry a string payload — the
        // redaction invariant (variant_name echoes NONE of the payload) is
        // CRITICAL here since these carry a host / a downgrade description.
        NetError::InsecureRedirect {
            message: p.to_string(),
        },
        NetError::BlockedByPolicy {
            host: p.to_string(),
        },
    ]
}

#[test]
fn variant_name_is_a_payload_free_static_token() {
    let payloads = adversarial_payloads();

    for p in &payloads {
        let named = string_variants(p);
        // A reference batch with a DISTINCT payload — the name must be the same
        // regardless of payload (payload-independence = the real redaction
        // guarantee: a name that echoed the payload would differ here).
        let reference = string_variants("REFERENCE_SENTINEL_PAYLOAD");

        for (v, r) in named.iter().zip(reference.iter()) {
            let name = v.variant_name();

            // Non-empty static token.
            assert!(!name.is_empty(), "variant_name must be non-empty");
            // Purely ASCII-alphabetic — structurally forbids any digit, space,
            // colon, CR/LF, quote, or unicode payload byte from appearing.
            assert!(
                name.chars().all(|c| c.is_ascii_alphabetic()),
                "variant_name `{name}` must be all ASCII-alphabetic (no payload chars)"
            );
            // Payload-independent.
            assert_eq!(
                name,
                r.variant_name(),
                "variant_name must not depend on the payload"
            );
            // Literal contract: every NON-alphabetic character of the payload is
            // absent from the name (redundant given all-alphabetic, but pins the
            // stated invariant directly).
            for pc in p.chars().filter(|c| !c.is_ascii_alphabetic()) {
                assert!(
                    !name.contains(pc),
                    "variant_name `{name}` leaked payload char {pc:?}"
                );
            }
        }
    }

    // The payload-free variants also report non-empty alphabetic tokens
    // (`Cancelled` is the SEC-5 payload-free addition).
    for v in [
        NetError::Timeout,
        NetError::NoClient,
        NetError::Cancelled,
        NetError::TooLarge { limit: 123456 },
    ] {
        let name = v.variant_name();
        assert!(!name.is_empty(), "variant_name must be non-empty");
        assert!(
            name.chars().all(|c| c.is_ascii_alphabetic()),
            "variant_name `{name}` must be all ASCII-alphabetic"
        );
    }
}

#[test]
fn variant_name_golden_tokens() {
    // Example-based pin of the exact tokens (a rename is a deliberate, visible
    // change — the trace ring keys off these).
    assert_eq!(
        NetError::InvalidUrl {
            url: String::new(),
            message: String::new()
        }
        .variant_name(),
        "InvalidUrl"
    );
    assert_eq!(
        NetError::InvalidRequest {
            message: String::new()
        }
        .variant_name(),
        "InvalidRequest"
    );
    assert_eq!(
        NetError::UnsupportedScheme {
            scheme: String::new()
        }
        .variant_name(),
        "UnsupportedScheme"
    );
    assert_eq!(
        NetError::Connect {
            message: String::new()
        }
        .variant_name(),
        "Connect"
    );
    assert_eq!(NetError::Timeout.variant_name(), "Timeout");
    assert_eq!(
        NetError::Io {
            message: String::new()
        }
        .variant_name(),
        "Io"
    );
    assert_eq!(NetError::TooLarge { limit: 0 }.variant_name(), "TooLarge");
    assert_eq!(
        NetError::Protocol {
            message: String::new()
        }
        .variant_name(),
        "Protocol"
    );
    assert_eq!(NetError::NoClient.variant_name(), "NoClient");
    assert_eq!(
        NetError::Encoding {
            message: String::new()
        }
        .variant_name(),
        "Encoding"
    );
    // Phase 7.4 security variants.
    assert_eq!(
        NetError::InsecureRedirect {
            message: String::new()
        }
        .variant_name(),
        "InsecureRedirect"
    );
    assert_eq!(NetError::Cancelled.variant_name(), "Cancelled");
    assert_eq!(
        NetError::BlockedByPolicy {
            host: String::new()
        }
        .variant_name(),
        "BlockedByPolicy"
    );
}

// ----------------------------------------------------------------------------
// Response::is_success — totality over the FULL u16 domain.
// ----------------------------------------------------------------------------

#[test]
fn is_success_matches_the_2xx_range_over_all_u16() {
    for s in 0..=u16::MAX {
        let resp = Response::new(s, Vec::new(), Vec::new());
        assert_eq!(
            resp.is_success(),
            (200..300).contains(&s),
            "is_success({s}) must equal (200..300).contains"
        );
    }
}

// ----------------------------------------------------------------------------
// effective_redirect_limit — the SEC-8 credential-header redirect guard: a
// caller header outside the body / negotiation allow-list forces the follow-cap
// to 0; any other request keeps its cap.
// ----------------------------------------------------------------------------

#[test]
fn effective_redirect_limit_zeroes_only_when_a_caller_header_is_present() {
    // Header-free → the configured cap passes through untouched (default and a
    // range of explicit values).
    for cap in [0u32, 1, 5, 10, 100, u32::MAX] {
        let req = Request::get("https://example.com").redirect_limit(cap);
        assert_eq!(
            effective_redirect_limit(&req),
            cap,
            "a header-free request keeps its redirect_limit ({cap})"
        );
    }

    // The default builder (no explicit redirect_limit, no header) keeps the
    // crate default — the header-free image-load path is unaffected.
    assert_eq!(
        effective_redirect_limit(&Request::get("https://example.com")),
        10,
        "the header-free default follows up to the default cap"
    );

    // Any caller header outside the body / negotiation allow-list → 0,
    // regardless of the requested cap or the header's name/casing (the guard
    // classifies no unknown header as safe).
    for name in [
        "x-api-key",
        "Authorization",
        "X-Auth-Token",
        "x-content-type",
        "acceptable",
    ] {
        let req = Request::get("https://example.com")
            .header(name, "value")
            .redirect_limit(10);
        assert_eq!(
            effective_redirect_limit(&req),
            0,
            "a `{name}` header must force the redirect cap to 0"
        );
    }

    // The body / negotiation headers (`json()` adds `content-type`) keep the
    // cap, in any casing — alone, or together; with a credential beside them
    // the cap is 0 again.
    for name in [
        "content-type",
        "Content-Type",
        "accept",
        "ACCEPT",
        "accept-language",
    ] {
        let req = Request::get("https://example.com")
            .header(name, "v")
            .redirect_limit(7);
        assert_eq!(
            effective_redirect_limit(&req),
            7,
            "`{name}` is not a credential"
        );
    }
    let req = Request::get("https://example.com")
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("x-api-key", "secret");
    assert_eq!(
        effective_redirect_limit(&req),
        0,
        "a credential beside them still stops redirects"
    );

    // Even an explicit high cap is overridden the instant a header is attached.
    let req = Request::get("https://example.com")
        .redirect_limit(50)
        .header("x-api-key", "secret");
    assert_eq!(
        effective_redirect_limit(&req),
        0,
        "a header overrides an explicit non-zero redirect_limit"
    );

    // Multiple headers still map to 0 (not, e.g., a per-header decrement).
    let req = Request::get("https://example.com")
        .header("accept", "*/*")
        .header("x-api-key", "secret");
    assert_eq!(effective_redirect_limit(&req), 0, "multiple headers → 0");
}
