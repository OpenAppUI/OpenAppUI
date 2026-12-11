//! Header transfer + case-insensitive lookup, end-to-end over a real ureq
//! response: the transport copies response headers into the owned `Response`,
//! and `Response::header` matches ASCII-case-insensitively.
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn a_transferred_header_is_found_regardless_of_case() {
    let server = LoopbackServer::canned(200, &[("Content-Type", "text/plain")], b"ok");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect("Ok");

    assert_eq!(
        resp.header("content-type"),
        Some("text/plain"),
        "lower-case lookup finds the transferred header"
    );
    assert_eq!(
        resp.header("CONTENT-TYPE"),
        Some("text/plain"),
        "upper-case lookup finds the same header (case-insensitive)"
    );
}
