//! Phase 7.4 · C2 WITNESS W4 — `http(s)` with nothing installed → `NoClient`.
//!
//! With no `install_http_client` call and the `ureq` feature off, an
//! `http`/`https` transfer resolves `NetError::NoClient` (the installed-or-None
//! resolution). Its OWN test binary → a fresh, empty client `OnceLock`.
//!
//! `NoClient` is reachable ONLY with the bundled reference client compiled out:
//! with the `ureq` feature on (the default), `resolve_client` engages the lazy
//! default instead, so this witness is gated `cfg(not(feature = "ureq"))` and
//! runs under `--no-default-features`. The feature-on lazy-default path is
//! witnessed by the `net_ureq_*` loopback suite (C3).
use openapp_net::{fetch_blocking, NetError, Request};

#[test]
fn http_with_no_client_installed_is_no_client() {
    let err =
        fetch_blocking(&Request::get("http://host/path")).expect_err("no client → must error");
    assert!(
        matches!(err, NetError::NoClient),
        "http with nothing installed must map to NetError::NoClient, got {err:?}"
    );
}

#[test]
fn https_with_no_client_installed_is_no_client() {
    let err =
        fetch_blocking(&Request::get("https://host/path")).expect_err("no client → must error");
    assert!(
        matches!(err, NetError::NoClient),
        "https with nothing installed must map to NetError::NoClient, got {err:?}"
    );
}
