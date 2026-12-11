//! phase7.4 C5 — W1: dedup. Two `url_image_state` calls with the SAME key
//! produce exactly ONE `HttpClient::execute`, and both handles alias one cell.
//!
//! RED-for-the-right-reason (AP#18, `dedup_map`): delete the map-presence
//! early-return in the internal `signal_for` (always insert + kick) and the shared
//! execute-count becomes 2 — a real `AtomicUsize` on the injected client, not a
//! return value or a trace proxy.

#[allow(unused_imports)]
use crate::loader_support;

use std::sync::atomic::Ordering;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{
    url_image_registry_len_for_test, url_image_state, UrlImageState,
};

#[test]
fn two_requests_same_key_fetch_once() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let png = sample_png_bytes(4, 6, [10, 20, 30, 255]);
        let calls = install_fake_client(move |_req| ok_body(png.clone()));

        let src = ImageSource::Url(url::Url::parse("https://img.example/a.png").expect("url"));
        let _ = url_image_state(&src); // request #1: mint + kick
        let _ = url_image_state(&src); // request #2: dedup on the content hash

        // Exactly one execute — the second request deduped on the content hash.
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "dedup: two requests for the same key must fetch exactly once"
        );
        // Structural: a single registry entry backs the shared key.
        assert_eq!(url_image_registry_len_for_test(), 1);

        // Both requests resolve the same cell: after the drain decodes+sets
        // Ready, a re-resolve reads Ready (a second, un-deduped signal would
        // stay Loading).
        openapp_async::drain_main_thread_queue();
        assert!(
            matches!(url_image_state(&src), UrlImageState::Ready(_)),
            "the shared cell is Ready after arrival"
        );
    });
}
