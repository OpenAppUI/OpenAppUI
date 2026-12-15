//! phase7.4 C5 — W2: state transition `Loading -> Ready` carrying the DECODED
//! pixel dimensions of the fetched image.
//!
//! RED-for-the-right-reason (AP#18, `arrive_decode_set`): neuter `arrive` to
//! skip the `sig.set` (leave `Loading`) and the state never leaves `Loading`,
//! so the decoded-dimension read fails. The assertion reads real decoded
//! `img.width()/height()`, not a state-only flag — band-aid-immune against a
//! bare state flip.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

#[test]
fn loading_then_ready_with_decoded_dims() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        const W: u32 = 5;
        const H: u32 = 9;
        let png = sample_png_bytes(W, H, [200, 50, 50, 255]);
        let _calls = install_fake_client(move |_req| ok_body(png.clone()));

        let src = ImageSource::Url(url::Url::parse("https://img.example/dims.png").expect("url"));
        assert!(
            matches!(url_image_state(&src), UrlImageState::Loading),
            "a freshly-kicked load starts Loading (arrival is deferred to a drain)"
        );

        openapp_async::drain_main_thread_queue();
        match url_image_state(&src) {
            UrlImageState::Ready(img) => assert_eq!(
                (img.width(), img.height()),
                (W, H),
                "Ready carries the main-thread-decoded fixture dimensions"
            ),
            other => panic!("expected Ready after the drain, got {other:?}"),
        }
    });
}
