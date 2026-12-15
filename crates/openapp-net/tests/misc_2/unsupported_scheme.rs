//! Phase 7.4 · C2 WITNESS W3 — a non-`http`/`https`/`file` scheme is rejected.
//!
//! `fetch_blocking` routes anything outside the three known schemes to
//! `NetError::UnsupportedScheme`, carrying the offending scheme. No spawner, no
//! sockets — the routing `match` is exercised directly.

use openapp_net::{fetch_blocking, NetError, Request};

#[test]
fn ftp_is_unsupported() {
    let err = fetch_blocking(&Request::get("ftp://host/path")).expect_err("ftp must be rejected");
    match err {
        NetError::UnsupportedScheme { scheme } => assert_eq!(scheme, "ftp"),
        other => panic!("expected UnsupportedScheme {{ scheme: \"ftp\" }}, got {other:?}"),
    }
}

#[test]
fn a_bogus_url_is_invalid_url() {
    // Not a scheme error — an unparseable URL surfaces as InvalidUrl at dispatch
    // (the builder itself never fails).
    let err =
        fetch_blocking(&Request::get("not a url at all")).expect_err("bogus url must be rejected");
    assert!(
        matches!(err, NetError::InvalidUrl { .. }),
        "an unparseable url must map to NetError::InvalidUrl, got {err:?}"
    );
}
