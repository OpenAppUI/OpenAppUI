//! `NetError::Connect`: a TCP connection that never establishes (a `127.0.0.1`
//! port with no listener) surfaces as a connect-class transport failure.
//!
//! ureq 3.3.0 delivers a refused connection as `Error::Io(ConnectionRefused)`
//! (unversioned/transport/tcp.rs), so the transport's error map must classify
//! connection-establishment I/O failures as `Connect`, not the generic `Io`.
#[allow(unused_imports)]
use crate::common;

use std::net::TcpListener;

use openapp_net::{fetch_blocking, NetError, Request};

/// Reserve then immediately free an ephemeral `127.0.0.1` port, yielding a URL
/// whose port has no listener — a deterministic, hermetic connection refusal.
fn closed_loopback_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    let addr = listener.local_addr().expect("local_addr");
    drop(listener); // free the port; the immediate connect below is refused
    format!("http://{addr}/")
}

#[test]
fn a_refused_connection_maps_to_connect() {
    let req = Request::get(closed_loopback_url());

    let err = fetch_blocking(&req).expect_err("an unroutable port cannot complete");

    assert!(
        matches!(err, NetError::Connect { .. }),
        "a connection-establishment failure must map to Connect, got {err:?}"
    );
}
