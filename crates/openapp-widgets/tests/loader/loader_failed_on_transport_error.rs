//! phase7.4 C5 — W3: a transport error lands `Failed`, and a non-2xx completed
//! exchange ALSO lands `Failed("HTTP <status>")` (ARCH §13.5 decision 2 pinned
//! at the loader boundary: a completed HTTP exchange is `Ok(Response)`, so the
//! loader — not the transport — collapses a non-2xx status to a terminal
//! failure).
//!
//! RED-for-the-right-reason (AP#18, `transport_status_collapse`): revert the
//! worker `match` so `Err`/non-2xx map to `Ok(empty)` — decode then fails or
//! yields a state that is not `Failed`. Attacks the real transport-vs-status
//! collapse in the worker body, not a proxy.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{install_fake_client, on_main};
use openapp_net::{NetError, Response};
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

#[test]
fn transport_error_and_non_2xx_land_failed() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        // One injected client, dispatching on the URL: the `boom` path fails at
        // the transport; the `missing` path completes with a 404 whose body is a
        // VALID PNG — so the ONLY thing keeping it out of `Ready` is the loader's
        // non-2xx collapse (drop that guard in the AP#18 revert and it becomes
        // `Ready`, an unambiguous RED).
        let _calls = install_fake_client(|req| {
            if req.url().contains("boom") {
                Err(NetError::Connect {
                    message: "unroutable host (hermetic)".into(),
                })
            } else {
                Ok(Response::new(
                    404,
                    Vec::new(),
                    sample_png_bytes(2, 2, [9, 9, 9, 255]),
                ))
            }
        });

        let err_src =
            ImageSource::Url(url::Url::parse("https://img.example/boom.png").expect("url"));
        let http404_src =
            ImageSource::Url(url::Url::parse("https://img.example/missing.png").expect("url"));
        let _ = url_image_state(&err_src); // first touch: mint + kick
        let _ = url_image_state(&http404_src);

        openapp_async::drain_main_thread_queue();

        assert!(
            matches!(url_image_state(&err_src), UrlImageState::Failed(_)),
            "a transport Err resolves to Failed"
        );
        match url_image_state(&http404_src) {
            UrlImageState::Failed(msg) => assert!(
                msg.contains("404"),
                "a non-2xx completed exchange lands Failed carrying its status; got {msg:?}"
            ),
            other => panic!("expected Failed for the 404 exchange, got {other:?}"),
        }
    });
}
