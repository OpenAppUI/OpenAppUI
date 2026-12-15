//! **anti-vapor feature-coverage seam — `ureq` positive outcome.**
//!
//! The `ureq` feature activates the blocking HTTP transport
//! (`dep:ureq`). This seam pins the POSITIVE path — a real loopback
//! exchange resolving `Ok` with the delivered body — complementing the
//! transport-error/`Err` witnesses in `net_ureq_connect_unroutable_port.rs`
//! (the anti-vapor audit requires an `Ok(_)`-asserting integration test
//! per `dep:`-activating feature, named to the `seam_<feature>_*`
//! convention its scanner matches).

#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn seam_ureq_200_exchange_resolves_ok_with_body() {
    let server = LoopbackServer::canned(200, &[], b"hello");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req);
    assert!(
        resp.is_ok(),
        "a 200 loopback exchange must resolve Ok; got {resp:?}"
    );
    let resp = resp.unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp.is_success(), "200 is in the 2xx success range");
    assert_eq!(resp.body(), b"hello", "the body is delivered verbatim");
}
