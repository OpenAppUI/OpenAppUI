//! p74h-05 — a valid-UTF-8, non-visible-ASCII response header value is
//! RECOVERED into the owned `Response`, not silently dropped.
//!
//! `HeaderValue::to_str()` returns `Err` for any byte outside visible ASCII, so
//! the pre-fix `filter_map(|(k, v)| v.to_str().ok()...)` collapsed a valid
//! obs-text value like `café` (bytes `… 66 C3 A9`) to `None`, deleting the
//! WHOLE `(name, value)` pair. A lossy decode of the raw value bytes preserves
//! the pair and its recoverable content.
//!
//! Band-aid-immune: the witness asserts the RECOVERED VALUE (`"café"`) via the
//! production `Response::header` accessor — not mere presence — alongside a
//! plain-ASCII control that must be untouched. A fix that returned the header
//! but mangled the value (or that only kept ASCII headers) fails.
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn a_nonascii_utf8_header_value_is_recovered_not_dropped() {
    // `café` is valid UTF-8 (`63 61 66 C3 A9`) but not visible-ASCII, so
    // `HeaderValue::to_str()` rejects it. The canned server writes it verbatim.
    let server = LoopbackServer::canned(200, &[("X-Ascii", "plain"), ("X-Note", "café")], b"body");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect("a completed exchange resolves Ok");

    // The plain-ASCII control survives (guards against a fix that drops all).
    assert_eq!(
        resp.header("x-ascii"),
        Some("plain"),
        "the ASCII header must round-trip unchanged"
    );
    // The recoverable UTF-8 value is preserved verbatim — the exact bug: this
    // was `None` before the lossy-recover fix.
    assert_eq!(
        resp.header("x-note"),
        Some("café"),
        "a valid-UTF-8 obs-text header value must be recovered, not dropped"
    );
}
