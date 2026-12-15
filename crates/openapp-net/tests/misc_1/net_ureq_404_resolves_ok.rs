//! ARCHITECTURE.md §13.5 decision 2: a completed HTTP exchange is NOT a
//! transport failure. A 404 resolves `Ok(Response)` with the real status — it
//! is application logic, not a `NetError`.
//!
//! This pins the load-bearing `http_status_as_error(false)` config line: ureq
//! 3.3.0 defaults that flag to `true`, so out of the box a 4xx/5xx returns
//! `Err(StatusCode)`. The transport MUST turn it off.
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn a_404_is_a_completed_exchange_not_a_transport_error() {
    let server = LoopbackServer::canned(404, &[], b"missing");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect("a 404 is a completed exchange → Ok");

    assert_eq!(resp.status(), 404);
    assert!(!resp.is_success(), "404 is not in the 2xx success range");
    assert_eq!(resp.body(), b"missing", "the error body is still delivered");
}
