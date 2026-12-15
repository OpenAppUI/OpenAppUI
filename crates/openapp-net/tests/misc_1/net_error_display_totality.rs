//! Phase 7.4 · covA — `NetError` `Display` TOTALITY over EVERY variant.
//!
//! Companion to the in-crate `variant_name` proptest (`net_transport_proptests.rs`,
//! a `#[cfg(test)]` child of `ureq_client`, reachable ONLY in-crate because
//! `variant_name` is `pub(crate)`). This external witness pins the OTHER half of
//! the taxonomy's rendering contract — the PUBLIC `Display` — which the in-crate
//! suite does not touch:
//!
//!   * every variant renders a NON-EMPTY message (no `Display` arm can regress to
//!     an empty string), and
//!   * every PAYLOAD-bearing variant's `Display` CARRIES its payload verbatim —
//!     the deliberate inverse of `variant_name` (which strips the payload for the
//!     trace ring). `Display` is the app-side `to_string()`, so a caller logging
//!     `err` must see WHICH url / scheme / message / cap failed.
//!
//! Band-aid-immune: it asserts the real `to_string()` of the production
//! `NetError`, with unique sentinel payloads a constant-return band-aid could not
//! reproduce. Hermetic (pure value construction — no sockets, no async, no I/O),
//! and feature-agnostic (`error.rs` is not feature-gated), so it runs under both
//! `--no-default-features` and the default `ureq` build.
//!
//! `#[non_exhaustive]` forbids an exhaustive external `match`, so totality here is
//! by ENUMERATION of every variant that exists today; a new variant lands with
//! its own arm alongside the in-crate golden-token pin.

use openapp_net::NetError;

/// Distinctive sentinels no `Display` template string contains, so a
/// `contains` check proves the payload was interpolated, not incidentally echoed.
const URL: &str = "SENTINEL_URL_a17c93";
const MSG: &str = "SENTINEL_MSG_b28d04";
const SCHEME: &str = "SENTINEL_SCHEME_ztp";
const HOST: &str = "SENTINEL_HOST_q7r9";
const LIMIT: u64 = 8_675_309;

#[test]
fn every_variant_display_is_non_empty() {
    // One instance of EVERY variant (the payload contents are irrelevant here —
    // this arm pins only non-emptiness, incl. the payload-free variants).
    let all: Vec<NetError> = vec![
        NetError::InvalidUrl {
            url: URL.to_string(),
            message: MSG.to_string(),
        },
        NetError::InvalidRequest {
            message: MSG.to_string(),
        },
        NetError::UnsupportedScheme {
            scheme: SCHEME.to_string(),
        },
        NetError::Connect {
            message: MSG.to_string(),
        },
        NetError::Timeout,
        NetError::Io {
            message: MSG.to_string(),
        },
        NetError::TooLarge { limit: LIMIT },
        NetError::Protocol {
            message: MSG.to_string(),
        },
        NetError::NoClient,
        NetError::Encoding {
            message: MSG.to_string(),
        },
        // Phase 7.4 security variants (SEC-3 / SEC-5 / SEC-4).
        NetError::InsecureRedirect {
            message: MSG.to_string(),
        },
        NetError::Cancelled,
        NetError::BlockedByPolicy {
            host: HOST.to_string(),
        },
    ];

    for err in &all {
        let shown = err.to_string();
        assert!(
            !shown.trim().is_empty(),
            "NetError::{err:?} rendered an empty Display",
        );
        // The Debug form is likewise a real, non-empty rendering — cheap sanity
        // that both derived/handwritten renderings exist for every variant.
        assert!(
            !format!("{err:?}").trim().is_empty(),
            "NetError::{err:?} rendered an empty Debug",
        );
    }
}

#[test]
fn payload_bearing_variants_carry_their_payload_in_display() {
    // Each payload-bearing variant → the substrings its Display MUST surface.
    // (`Display` is the app-side to_string; unlike `variant_name` it keeps the
    // payload so a logged error names WHAT failed.)
    let cases: Vec<(NetError, Vec<String>)> = vec![
        (
            NetError::InvalidUrl {
                url: URL.to_string(),
                message: MSG.to_string(),
            },
            vec![URL.to_string(), MSG.to_string()],
        ),
        (
            NetError::InvalidRequest {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        (
            NetError::UnsupportedScheme {
                scheme: SCHEME.to_string(),
            },
            vec![SCHEME.to_string()],
        ),
        (
            NetError::Connect {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        (
            NetError::Io {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        (NetError::TooLarge { limit: LIMIT }, vec![LIMIT.to_string()]),
        (
            NetError::Protocol {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        (
            NetError::Encoding {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        // SEC-3: the refused-downgrade description.
        (
            NetError::InsecureRedirect {
                message: MSG.to_string(),
            },
            vec![MSG.to_string()],
        ),
        // SEC-4: the blocked host (the ONE payload BlockedByPolicy carries — the
        // resolved IP is deliberately never carried, per the redaction contract).
        (
            NetError::BlockedByPolicy {
                host: HOST.to_string(),
            },
            vec![HOST.to_string()],
        ),
    ];

    for (err, needles) in &cases {
        let shown = err.to_string();
        for needle in needles {
            assert!(
                shown.contains(needle.as_str()),
                "NetError::{err:?} Display `{shown}` must carry its payload `{needle}`",
            );
        }
    }
}

#[test]
fn payload_free_variants_render_a_stable_nonempty_message() {
    // The payload-free variants carry no fields, so their Display is a fixed
    // human-readable message — pin that it is present and non-trivial (a real
    // sentence, not a placeholder token). `Cancelled` (SEC-5) joins the set.
    for err in [NetError::Timeout, NetError::NoClient, NetError::Cancelled] {
        let shown = err.to_string();
        assert!(
            shown.len() >= 4 && shown.chars().any(|c| c.is_ascii_alphabetic()),
            "payload-free NetError::{err:?} must render a real message, got `{shown}`",
        );
    }
}

#[test]
fn net_error_is_std_error() {
    // The taxonomy implements std::error::Error (source() defaults to None — no
    // wrapped cause is carried across the seam). Pins the `impl Error` exists so
    // `NetError` composes into `Box<dyn Error>` / `?` chains app-side.
    fn assert_error<E: std::error::Error>(_: &E) {}
    let err = NetError::Timeout;
    assert_error(&err);
    assert!(
        std::error::Error::source(&err).is_none(),
        "NetError carries no source cause (owned payloads only)",
    );
}
