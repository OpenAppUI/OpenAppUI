//! K3 witness — the umbrella `net-json` serde ext-traits
//! (`openapp::net::{RequestJsonExt, ResponseJsonExt}`; card api-root-only — was
//! `openapp::net_json::…`) round-trip a typed
//! request/response through the byte-oriented `openapp-net` core, hermetically,
//! via the landed `MockClient` (K6). Band-aid-immune: every assertion checks a
//! real observable — the bytes the app actually put on the wire, the typed value
//! it got back, the `content-type` header, and the error surface on failure.
use std::collections::HashMap;
use std::sync::Arc;

use openapp::net::{fetch_blocking, Request, Response};
use openapp::net::{RequestJsonExt, ResponseJsonExt};
use openapp_net::test_support::MockClient;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ReqBody {
    name: String,
    count: u32,
    tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RespBody {
    ok: bool,
    id: u64,
    echo: String,
}

/// 1 — ROUND-TRIP: `.json(&req)?` serializes + stamps the content-type header;
/// the canned JSON reply deserializes back into the typed value; the recorded
/// request carries exactly `serde_json::to_vec(&req)` and the header.
#[test]
fn json_round_trip_serializes_request_and_deserializes_response() {
    let req_val = ReqBody {
        name: "widget".into(),
        count: 3,
        tags: vec!["a".into(), "b".into()],
    };
    let expected = RespBody {
        ok: true,
        id: 42,
        echo: "widget".into(),
    };

    let mock = MockClient::new();
    mock.push_response(
        200,
        Vec::new(),
        serde_json::to_vec(&expected).expect("canned response serializes"),
    );
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    let request = Request::post("https://example.invalid/x")
        .json(&req_val)
        .expect("request serialization succeeds");
    let resp = fetch_blocking(&request).expect("mock transfer succeeds");

    // Response deserialization yields the exact typed value. Asserted in the
    // Ok(..)-shape the anti-vapor feature-coverage audit recognizes as the
    // `net-json` success-path witness.
    let got: Result<RespBody, _> = resp.json();
    assert!(got.is_ok(), "response deserializes: {got:?}");
    assert_eq!(got.unwrap(), expected);

    // The app put exactly the serde_json bytes of `req_val` on the wire.
    let recorded = mock.recorded();
    assert_eq!(recorded.len(), 1, "exactly one request issued");
    assert_eq!(
        recorded[0].body,
        serde_json::to_vec(&req_val).expect("req_val serializes"),
        "request body is the serde_json encoding of the value"
    );

    // ...and stamped `content-type: application/json`.
    assert!(
        recorded[0]
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v == "application/json"),
        "content-type: application/json header present, got {:?}",
        recorded[0].headers
    );
}

/// 2 — SERIALIZE-ERROR ARM: a map with non-string keys cannot be JSON-encoded,
/// so `.json(..)` yields `Err(JsonError)` with a non-empty Display and a
/// `source()`. No request is ever built or sent.
#[test]
fn json_serialize_error_surfaces_at_call_site() {
    let mut bad: HashMap<Vec<u8>, u32> = HashMap::new();
    bad.insert(vec![1, 2, 3], 9);

    let err = Request::post("https://example.invalid/x")
        .json(&bad)
        .expect_err("non-string map keys must fail serialization");

    let display = format!("{err}");
    assert!(!display.is_empty(), "Display is non-empty");
    assert!(
        display.contains("serialize"),
        "Display names the failing side, got: {display}"
    );

    use std::error::Error as _;
    assert!(
        err.source().is_some(),
        "source() exposes the underlying cause"
    );
}

/// 3 — DESERIALIZE-ERROR ARM: a non-JSON body makes `resp.json::<T>()` return
/// `Err(JsonError)`; the typed value is never produced and the Display names the
/// failure.
#[test]
fn json_deserialize_error_on_non_json_body() {
    let mock = MockClient::new();
    mock.push_response(200, Vec::new(), b"not json".to_vec());
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    let resp: Response =
        fetch_blocking(&Request::get("https://example.invalid/x")).expect("mock transfer succeeds");

    let result: Result<RespBody, _> = resp.json();
    let err = result.expect_err("non-JSON body must fail deserialization");

    let display = format!("{err}");
    assert!(
        display.contains("deserialize"),
        "Display names the failing side, got: {display}"
    );
    use std::error::Error as _;
    assert!(
        err.source().is_some(),
        "source() exposes the underlying cause"
    );
}

// 4 — SEALING is compile-time by construction: `RequestJsonExt` / `ResponseJsonExt`
// have a PRIVATE `sealed::Sealed` supertrait, so no downstream type can implement
// them. There is nothing to assert at runtime — a would-be `impl RequestJsonExt
// for LocalType` fails to compile because `sealed::Sealed` is unreachable. Noted
// per the card; no test body.
