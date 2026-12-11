//! phase7.4 C6 — W-e. The `http(s)://` transport arm of the `Url` image
//! integration: an `Image::new(ImageSource::Url(http://127.0.0.1:PORT/…))`
//! paints REAL magenta pixels after the arrival drain, and the injected
//! `HttpClient` is hit EXACTLY ONCE across repeated frames (dedup — no
//! per-frame refetch).
//!
//! Transport: an injected [`url_widget_support::FakeClient`] (the R4-sanctioned
//! zero-socket `HttpClient` seam) serving the fixture PNG. The widget wiring is
//! client-agnostic — `fetch_blocking` routes an `http` scheme to whatever
//! `HttpClient` is installed — so the FakeClient exercises the exact same paint
//! → loader → `fetch_blocking` → client → decode → pixels path the reference
//! `ureq` client would, with no external host and no vacuous feature gate (the
//! real `ureq` transport is C3's; the `net-ureq` feature is not plumbed into
//! `openapp-widgets`, so a `#[cfg(feature = "net-ureq")]` gate here would
//! silently compile out — the with_theme lesson).
//!
//! RED-for-the-right-reason (pre-C6): identical to W-a over the http arm —
//! before C6 the `Url` never reaches the loader, so the center is never
//! magenta AND the client is never hit.
//!
//! AP#18: revert D6's `Url` branch → RED (center non-magenta, client never
//! hit). The `calls == 1` clause additionally guards against a per-frame
//! refetch regression.

#[allow(unused_imports)]
use crate::url_widget_support;

use std::sync::atomic::Ordering;

use url_widget_support::{
    install_fake_client, is_magenta, maybe_dump, ok_body, on_main, paint_and_read_center,
};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_widgets::{ImageFit, ImageWidget};

const SURFACE_W: i32 = 96;
const SURFACE_H: i32 = 96;
const IMAGE_BOUNDS: Rect = Rect {
    origin: Point::new(16.0, 16.0),
    size: Size {
        width: 64.0,
        height: 64.0,
    },
};

#[test]
fn image_url_http_paints_pixels_and_fetches_once() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        // Serve a solid-magenta PNG for every request (zero sockets). The atomic
        // counts each `execute` — the band-aid-immune dedup observable.
        let calls = install_fake_client(|_req| {
            let png =
                openapp_paint::test_support::fixtures::sample_png_bytes(8, 8, [255, 0, 255, 255]);
            ok_body(png)
        });

        let url = url::Url::parse("http://127.0.0.1:9/magenta.png").expect("valid http url");
        let img = ImageWidget::new(openapp_paint::ImageSource::Url(url))
            .fit(ImageFit::Cover)
            .width(64.0)
            .height(64.0);

        // First paint kicks the http fetch (noop spawn_blocking runs inline →
        // fetch_blocking → the installed FakeClient → posts arrive).
        let pre = paint_and_read_center(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
        assert!(
            !is_magenta(pre),
            "pre-arrival http Image frame must NOT show fixture pixels; got {pre:?}"
        );

        openapp_async::drain_main_thread_queue();

        // Repaint several times: Ready → magenta, and the client is NOT re-hit.
        let post = paint_and_read_center(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
        let _again = paint_and_read_center(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
        maybe_dump(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H, "we_http_post");
        assert!(
            is_magenta(post),
            "post-arrival http Image center must show the magenta fixture; got {post:?}"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "the http transport must be hit EXACTLY once across frames (dedup / no per-frame refetch)"
        );
    });
}

use openapp_widget::Sizable as _;
