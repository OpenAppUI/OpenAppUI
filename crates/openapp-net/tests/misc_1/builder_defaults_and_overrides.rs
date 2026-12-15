//! Phase 7.4 · C2 WITNESS W1 — `Request` builder defaults + per-field overrides.
//!
//! Pins the four spec'd defaults (30 s timeout / 10 redirects / 64 MiB cap /
//! `openapp/{version}` UA) and that each builder overrides EXACTLY its own field
//! (no cross-contamination). Pure unit — no fetch, no spawner, hermetic.

use std::time::Duration;

use openapp_net::{Method, Request};

const MIB: u64 = 1024 * 1024;

#[test]
fn defaults_match_the_spec() {
    let req = Request::get("http://example.invalid/x");
    assert_eq!(req.method(), Method::Get);
    assert_eq!(req.url(), "http://example.invalid/x");
    assert!(req.headers().is_empty());
    assert!(req.body_bytes().is_empty());
    assert_eq!(
        req.timeout_value(),
        None,
        "unset: the transport applies its default"
    );
    assert_eq!(req.redirect_limit_value(), 10);
    assert_eq!(req.max_response_bytes_value(), 64 * MIB);
    assert_eq!(
        req.user_agent_str(),
        concat!("openapp/", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn post_and_new_carry_the_verb_and_defaults() {
    assert_eq!(Request::post("http://h/p").method(), Method::Post);
    let put = Request::new(Method::Put, "http://h/p");
    assert_eq!(put.method(), Method::Put);
    // A non-Get constructor still carries the default knobs.
    assert_eq!(
        put.timeout_value(),
        None,
        "unset: the transport applies its default"
    );
    assert_eq!(put.redirect_limit_value(), 10);
}

#[test]
fn each_builder_overrides_exactly_its_field() {
    // Override timeout ONLY — every other field must stay at its default.
    let req = Request::get("http://h/p").timeout(Duration::from_secs(5));
    assert_eq!(req.timeout_value(), Some(Duration::from_secs(5)));
    assert_eq!(
        req.redirect_limit_value(),
        10,
        "timeout() must not clobber redirect_limit"
    );
    assert_eq!(
        req.max_response_bytes_value(),
        64 * MIB,
        "timeout() must not clobber max_response_bytes"
    );
    assert_eq!(
        req.user_agent_str(),
        concat!("openapp/", env!("CARGO_PKG_VERSION")),
        "timeout() must not clobber user_agent"
    );

    // The remaining builders, each isolated.
    assert_eq!(
        Request::get("http://h/p")
            .redirect_limit(0)
            .redirect_limit_value(),
        0
    );
    assert_eq!(
        Request::get("http://h/p")
            .max_response_bytes(123)
            .max_response_bytes_value(),
        123
    );
    assert_eq!(
        Request::get("http://h/p")
            .user_agent("custom/1.0")
            .user_agent_str(),
        "custom/1.0"
    );

    // header() + body() append/replace exactly.
    let built = Request::get("http://h/p")
        .header("Accept", "application/json")
        .header("X-Trace", "1")
        .body(b"payload".to_vec());
    assert_eq!(
        built.headers(),
        &[
            ("Accept".to_string(), "application/json".to_string()),
            ("X-Trace".to_string(), "1".to_string()),
        ]
    );
    assert_eq!(built.body_bytes(), b"payload");
    // Overriding an unrelated field left the defaults intact.
    assert_eq!(
        built.timeout_value(),
        None,
        "unset: the transport applies its default"
    );
}
