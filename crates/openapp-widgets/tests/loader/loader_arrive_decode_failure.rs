//! phase7.4 airtight covC — coverage: the `arrive` DECODE-FAILURE arm.
//!
//! `url_image_loader::arrive` (url_image_loader.rs) has TWO paths into
//! [`UrlImageState::Failed`]:
//!
//! ```ignore
//! let state = match out {
//!     Ok(bytes) => match Image::from_encoded_bytes(&bytes) {
//!         Ok(img) => UrlImageState::Ready(img),
//!         Err(e)  => UrlImageState::Failed(e.to_string()),   // <- DECODE-failure arm
//!     },
//!     Err(msg) => UrlImageState::Failed(msg),                //  transport-error arm
//! };
//! ```
//!
//! The existing witnesses (`loader_failed_on_transport_error.rs`) cover the
//! `Err(msg)` **transport** arm (a `Connect` error / a non-2xx status collapse).
//! This file covers the DISTINCT decode-failure arm: a fetch that COMPLETES
//! `Ok` with a `200 OK` body whose bytes then fail to decode. That is the ONLY
//! surviving route to `Failed` when the transport succeeded, so a `Failed`
//! result off a `200 OK` garbage body unambiguously exercises the decode arm.
//!
//! ## Band-aid-immune / production-symbol
//!
//! Reads the REAL widget-visible observable — `url_image_state(..)`
//! resolving through the production kick → `main_thread_post(arrive)` → decode
//! pipeline — never a source string, never a local reimplementation. Both a
//! FAKE `HttpClient` (worker fetch source) and a `file://` temp file (native
//! fetch source) drive the arm, so the decode boundary is pinned from BOTH
//! `fetch_blocking` inputs.
//!
//! The `good`-control arm (identical `200 OK` transport, VALID png → `Ready`)
//! isolates the differentiator to the DECODE step: same success transport,
//! garbage vs valid bytes ⇒ `Failed` vs `Ready`. This makes the "it is the
//! decode arm, not a transport collapse" conclusion airtight without asserting
//! on any error message string.
//!
//! ## AP#18 revert-replay
//!
//! Change `arrive`'s decode-failure arm `Err(e) => UrlImageState::Failed(..)`
//! to leave the state `Loading` (or map to `Ready` of a placeholder) and the
//! garbage arms stop resolving to `Failed` → RED. The assertion reads the real
//! `Signal` state produced by the production `arrive`, not a proxy.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_net::Response;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

/// Bytes that are decidedly NOT an encoded image — `skia_safe::Image::from_encoded`
/// returns `None` for them, so `Image::from_encoded_bytes` yields
/// `ImageDecodeError::Decode` and `arrive` takes the decode-failure arm.
const GARBAGE: &[u8] = b"this is plainly not a PNG/JPEG/WebP payload -- decode must fail";

#[test]
fn decode_failure_via_http_ok_garbage_lands_failed() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());

        // ONE injected client, dispatching on the URL. BOTH arms complete the
        // transport with a `200 OK` (`is_success()` true), so neither takes the
        // `Err(msg)` transport arm — the good body decodes to `Ready`, the
        // garbage body fails to decode to `Failed`. The ONLY differentiator is
        // the decode step in `arrive`.
        let _calls = install_fake_client(|req| {
            if req.url().contains("garbage") {
                Ok(Response::new(200, Vec::new(), GARBAGE.to_vec()))
            } else {
                ok_body(sample_png_bytes(3, 4, [7, 8, 9, 255]))
            }
        });

        let bad_src =
            ImageSource::Url(url::Url::parse("https://img.example/garbage.png").expect("url"));
        let good_src =
            ImageSource::Url(url::Url::parse("https://img.example/valid.png").expect("url"));
        let _ = url_image_state(&bad_src); // first touch: mint + kick
        let _ = url_image_state(&good_src);

        openapp_async::drain_main_thread_queue();

        // The decode-failure arm: a completed `200 OK` exchange whose body is
        // NOT decodable lands `Failed` (distinct from the transport-error arm,
        // which never runs here because the transport succeeded).
        assert!(
            matches!(url_image_state(&bad_src), UrlImageState::Failed(_)),
            "a 200-OK body that fails to decode must resolve to Failed via arrive's \
             decode-failure arm; got {:?}",
            url_image_state(&bad_src)
        );

        // CONTROL: the SAME success transport with a valid png resolves Ready —
        // proving the `Failed` above is the DECODE step, not a transport collapse.
        assert!(
            matches!(url_image_state(&good_src), UrlImageState::Ready(_)),
            "the valid-png control over the identical 200-OK transport must be Ready; \
             got {:?}",
            url_image_state(&good_src)
        );
    });
}

#[test]
fn decode_failure_via_file_scheme_garbage_lands_failed() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        // NO http client is needed: a `file://` source resolves natively through
        // `fetch_blocking`'s file scheme, returning `Ok(bytes)` — so a garbage
        // file also drives the decode-failure arm, from the OTHER fetch source.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("garbage.bin");
        std::fs::write(&path, GARBAGE).expect("write garbage temp file");
        let url = url::Url::from_file_path(&path).expect("temp path is absolute");
        let src = ImageSource::Url(url);

        let _ = url_image_state(&src); // first touch: mint + kick
        openapp_async::drain_main_thread_queue();

        match url_image_state(&src) {
            UrlImageState::Failed(_) => { /* decode-failure arm reached natively */ }
            other => {
                panic!("a file:// body of garbage bytes must decode-fail to Failed; got {other:?}")
            }
        }
        drop(dir);
    });
}
