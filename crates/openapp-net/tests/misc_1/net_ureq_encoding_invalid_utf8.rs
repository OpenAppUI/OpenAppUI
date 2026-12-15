//! `NetError::Encoding` via `Response::text()`. The transport buffers the raw
//! body bytes VERBATIM; a strict UTF-8 view of an invalid-UTF-8 body fails.
//!
//! Guards two properties at once: the raw buffer is preserved byte-for-byte
//! (`body()`), and `text()` is strict (no lossy `?`-replacement that would let a
//! non-UTF-8 body decode "successfully").
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, NetError, Request};

#[test]
fn an_invalid_utf8_body_round_trips_raw_and_text_fails() {
    let raw = &[0xFFu8, 0xFE, 0x00];
    let server = LoopbackServer::canned(200, &[], raw);
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect("Ok");

    assert_eq!(resp.body(), raw, "the raw bytes are buffered verbatim");
    assert!(
        matches!(resp.text(), Err(NetError::Encoding { .. })),
        "a strict UTF-8 view of an invalid body must fail with Encoding"
    );
}
