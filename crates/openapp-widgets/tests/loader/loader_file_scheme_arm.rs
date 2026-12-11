//! phase7.4 C5 — W6: the `file://` arm. A `file://` `Url`, with NO
//! `HttpClient` in the graph, routes through `fetch_blocking`'s native file
//! scheme (ARCH §13.5 decision 5) and the loader decodes it on the main thread:
//! `Loading -> Ready` carrying the fixture dimensions.
//!
//! RED-for-the-right-reason (AP#18, `arrive_decode`): neuter `arrive`'s decode
//! (skip `sig.set`, as W2) and the state never leaves `Loading`. The
//! `file://`->bytes routing itself is net's `file_scheme`; this witness pins
//! that the loader CONSUMES it and decodes the bytes on the main thread.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{on_main, write_temp_png};
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

#[test]
fn file_scheme_loads_and_decodes_client_free() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        // Deliberately NO `install_http_client` — file:// must resolve natively,
        // with no client in the graph.
        const W: u32 = 7;
        const H: u32 = 2;
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_temp_png(dir.path(), "file.png", W, H, [12, 34, 56, 255]);
        let src = ImageSource::Url(url);

        // First touch mints + kicks; the returned state is the Loading fallback.
        assert!(
            matches!(url_image_state(&src), UrlImageState::Loading),
            "starts Loading before the arrival drain"
        );

        openapp_async::drain_main_thread_queue();
        match url_image_state(&src) {
            UrlImageState::Ready(img) => assert_eq!(
                (img.width(), img.height()),
                (W, H),
                "the file:// bytes decode on the main thread to the fixture dims"
            ),
            other => panic!("expected Ready after the drain, got {other:?}"),
        }
        drop(dir);
    });
}
