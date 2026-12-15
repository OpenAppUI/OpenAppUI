//! K6′ WITNESS — `test_support::MockClient` is a scripted, request-recording
//! `HttpClient` double.
//!
//! Drives `fetch_blocking` over `http` through an installed `MockClient` and
//! asserts REAL observable behaviour: the canned `Response` comes back with full
//! fidelity, the exact `Request` the app built is mitschnitt-recorded (method /
//! url / header / body), canned outcomes are consumed FIFO, and an exhausted
//! queue panics naming the unexpected request. Zero sockets, no `ureq`. nextest
//! runs one process per test, so each test's `install_http_client` lands in a
//! fresh, per-test client `OnceLock`.

use std::sync::Arc;

use openapp_net::test_support::MockClient;
use openapp_net::{fetch_blocking, Method, NetError, Request, RetryPolicy};

#[test]
fn mock_client_records_request_and_returns_canned_response() {
    let mock = MockClient::new();
    mock.push_response(
        200,
        vec![("Content-Type".to_string(), "application/json".to_string())],
        b"{\"ok\":true}".to_vec(),
    );
    // The kept `clone` is the assertion handle — it shares the `Arc` inner with
    // the installed copy, so it sees the recorded requests.
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    let resp = fetch_blocking(
        &Request::post("http://api.invalid/v1/things")
            .header("X-Key", "secret")
            .body(b"payload".to_vec()),
    )
    .expect("mock returns the canned Ok");

    // Canned response fidelity.
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.header("content-type"), Some("application/json"));
    assert_eq!(resp.body(), b"{\"ok\":true}");

    // Load-bearing recorded-request assertion: the mock captured the EXACT
    // request the app built.
    let recorded = mock.recorded();
    assert_eq!(recorded.len(), 1, "exactly one request should be recorded");
    let seen = &recorded[0];
    assert_eq!(seen.method, Method::Post);
    assert_eq!(seen.url, "http://api.invalid/v1/things");
    assert!(
        seen.headers
            .iter()
            .any(|(k, v)| k == "X-Key" && v == "secret"),
        "recorded headers must include the pushed header, got {:?}",
        seen.headers
    );
    assert_eq!(seen.body, b"payload");

    // The queue drained.
    assert_eq!(mock.remaining(), 0);
}

#[test]
fn canned_outcomes_are_consumed_fifo() {
    let mock = MockClient::new();
    mock.push_response(200, Vec::new(), b"first".to_vec());
    mock.push_error(NetError::Timeout);
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    // `RetryPolicy::none()` on both fetches so the crate's retry loop cannot
    // consume a second canned outcome: with the default policy a transient
    // `Timeout` on an idempotent GET would pop the NEXT queued outcome as a retry
    // attempt, scrambling the FIFO ordering this test asserts.
    let first = fetch_blocking(&Request::get("http://api.invalid/a").retry(RetryPolicy::none()))
        .expect("first canned outcome is Ok 200");
    assert_eq!(first.status(), 200);
    assert_eq!(first.body(), b"first");

    let second = fetch_blocking(&Request::get("http://api.invalid/b").retry(RetryPolicy::none()))
        .expect_err("second canned outcome is Err(Timeout)");
    assert!(
        matches!(second, NetError::Timeout),
        "second outcome must be the queued Timeout, got {second:?}"
    );

    assert_eq!(mock.remaining(), 0);
    let recorded = mock.recorded();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].url, "http://api.invalid/a");
    assert_eq!(recorded[1].url, "http://api.invalid/b");
}

#[test]
#[should_panic(expected = "http://api.invalid/empty")]
fn empty_queue_panics_naming_the_request() {
    let mock = MockClient::new();
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));
    // No canned outcomes pushed → the mock must panic, naming the unexpected
    // request (method + url) rather than silently falling through.
    let _ = fetch_blocking(&Request::get("http://api.invalid/empty").retry(RetryPolicy::none()));
}
