//! K6′ WITNESS — `test_support::DenyNetworkClient` turns a missed mock-install
//! into a loud panic instead of a live network call.
//!
//! Installed at test start, the deny client makes any `http`/`https` transfer
//! panic naming the request — so a test that forgets to install a `MockClient`
//! fails loudly rather than silently engaging the real `ureq` default. nextest
//! runs one process per test → a fresh client `OnceLock` for this install.

use std::sync::Arc;

use openapp_net::test_support::DenyNetworkClient;
use openapp_net::{fetch_blocking, Request, RetryPolicy};

#[test]
#[should_panic(expected = "http://api.invalid/denied")]
fn deny_network_client_panics_naming_the_request() {
    let _ = openapp_net::install_http_client(Arc::new(DenyNetworkClient));
    // A transfer with no MockClient installed must panic loudly (naming the
    // request), never reach a real socket. `RetryPolicy::none()` keeps it a
    // single attempt.
    let _ = fetch_blocking(&Request::get("http://api.invalid/denied").retry(RetryPolicy::none()));
}
