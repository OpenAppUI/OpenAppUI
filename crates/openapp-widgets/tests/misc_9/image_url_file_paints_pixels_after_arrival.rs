//! phase7.4 C6 — W-a. An `Image::new(ImageSource::Url(file://…magenta.png))`
//! mounted through the openapp-widgets painted-pixel idiom paints REAL magenta
//! fixture pixels at its center AFTER the arrival drain, and paints NO fixture
//! pixels on the pre-drain frame.
//!
//! RED-for-the-right-reason (pre-C6): `Image::paint` routes every source
//! through `move || source.decode()`; the `Url` arm returns `Err(PendingAsync)`
//! → `draw_image_cached` draws the no-op broken-image surface → the center is
//! NEVER magenta, no matter how many drains run. This reads a REAL framebuffer
//! pixel, not a decode return value.
//!
//! AP#18 revert-replay: delete D6's `Url` → `url_image_state` branch so
//! `Image::paint` falls back to the `source.decode()` closure → the post-drain
//! center reverts to non-magenta → RED. (Attacks the exact production branch —
//! the loader read — not a proxy flag.)

#[allow(unused_imports)]
use crate::url_widget_support;

use url_widget_support::{
    is_magenta, maybe_dump, on_main, paint_and_read_center, write_magenta_png,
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
fn image_url_file_paints_real_pixels_after_arrival() {
    on_main(|| {
        // A deterministic, synchronous spawner: `noop_spawner`'s `spawn_blocking`
        // runs the loader's `fetch_blocking` INLINE (the reason C5 chose
        // `spawn_blocking` over the panicking `spawn_local`), then posts `arrive`
        // to the main-thread FIFO — so the arrival is deferred to the explicit
        // `drain_main_thread_queue()` below with NO sleep-race (flake discipline).
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "img.png", 8, 8);
        let img = ImageWidget::new(openapp_paint::ImageSource::Url(url))
            .fit(ImageFit::Cover)
            .width(64.0)
            .height(64.0);

        // Pre-arrival frame: the loader is Loading → the Image widget paints its
        // no-op broken-image placeholder → the center is NOT the fixture.
        let pre = paint_and_read_center(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
        maybe_dump(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H, "wa_image_pre");
        assert!(
            !is_magenta(pre),
            "pre-arrival Image frame must NOT show fixture pixels (loading); got {pre:?}"
        );

        // Drain the worker→main hop: decode-on-arrival sets Ready(img).
        openapp_async::drain_main_thread_queue();

        // Post-arrival frame: the loader is Ready → draw_image_cached renders the
        // decoded magenta handle → the center is the fixture color.
        let post = paint_and_read_center(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
        maybe_dump(&img, IMAGE_BOUNDS, SURFACE_W, SURFACE_H, "wa_image_post");
        assert!(
            is_magenta(post),
            "post-arrival Image center must show the magenta fixture; got {post:?}"
        );
        drop(dir);
    });
}

use openapp_widget::Sizable as _;
