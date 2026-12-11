//! covB — pure `Response` accessor coverage: `header` FIRST-match on duplicate
//! names, ASCII-case-insensitive lookup, and `into_body` byte-exact hand-off.
//!
//! These exercise the OWNED-data side of the transport seam (`Response::new` +
//! its accessors) with NO socket and NO transport client, so the whole file is
//! feature-independent — it compiles and runs under `--no-default-features`
//! (nothing here touches the `ureq` transport). Band-aid-immune: every assertion
//! reads the real production accessor (`Response::header` / `Response::body` /
//! `Response::into_body`) on a real `Response` — never a local reimplementation.

use openapp_net::Response;

/// Build the owned `Vec<(String, String)>` header list `Response::new` takes.
fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn header_returns_the_first_match_on_duplicate_names() {
    // Two headers whose names differ ONLY in case — the same field repeated.
    // `Response::header` must return the FIRST inserted value, not the last, and
    // must find it regardless of the queried case. A refactor that switched
    // `.find()` for a last-wins scan (`.rev().find()` / `.filter().last()`)
    // turns this RED.
    let resp = Response::new(
        200,
        headers(&[("Set-Cookie", "a=1"), ("set-cookie", "b=2")]),
        vec![],
    );

    assert_eq!(
        resp.header("set-cookie"),
        Some("a=1"),
        "duplicate header names must resolve to the FIRST inserted value"
    );
    // The same first-match answer regardless of the queried name's case.
    assert_eq!(
        resp.header("Set-Cookie"),
        Some("a=1"),
        "case-insensitive lookup must still return the first match"
    );
    assert_eq!(
        resp.header("SET-COOKIE"),
        Some("a=1"),
        "an all-caps query must still return the first match"
    );
}

#[test]
fn header_lookup_is_ascii_case_insensitive() {
    // A single header, queried under several casings — all must hit; an absent
    // name must miss. This pins the ASCII-case-insensitive contract on the pure
    // accessor (the loopback suite pins it end-to-end; this needs no socket).
    let resp = Response::new(200, headers(&[("Content-Type", "text/plain")]), vec![]);

    for query in [
        "content-type",
        "Content-Type",
        "CONTENT-TYPE",
        "cOnTeNt-TyPe",
    ] {
        assert_eq!(
            resp.header(query),
            Some("text/plain"),
            "case-insensitive lookup must find the header for query {query:?}"
        );
    }
    assert_eq!(
        resp.header("x-absent"),
        None,
        "a name that was never inserted must return None"
    );
}

#[test]
fn into_body_returns_the_owned_body_verbatim() {
    // A body that is NOT valid UTF-8 (a lone 0xFF, an interior NUL) proves the
    // hand-off is byte-exact — not a text round-trip that would mangle or reject
    // these bytes. `body()` (borrow) and `into_body()` (owning) must agree, and
    // `into_body` must yield exactly the bytes handed to `new`.
    let payload: Vec<u8> = vec![0xFF, 0x00, 0x01, b'h', b'i', 0x80];
    let resp = Response::new(200, vec![], payload.clone());

    assert_eq!(
        resp.body(),
        payload.as_slice(),
        "the borrowed body view must equal the constructed bytes"
    );
    // Consume the response; the owned buffer must be identical, byte for byte.
    let owned = resp.into_body();
    assert_eq!(
        owned, payload,
        "into_body must return the owned body buffer verbatim, byte-exact"
    );
}

#[test]
fn into_body_round_trips_an_empty_body() {
    // The degenerate case: an empty body survives the owning hand-off as an
    // empty buffer (not, say, a phantom byte).
    let resp = Response::new(204, vec![], vec![]);
    assert!(
        resp.into_body().is_empty(),
        "an empty body must round-trip through into_body as empty"
    );
}
