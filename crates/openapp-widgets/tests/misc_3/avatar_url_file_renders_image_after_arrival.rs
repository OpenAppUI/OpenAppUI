//! phase7.4 C6 — W-b. `avatar("Alice Cooper").image(ImageSource::Url(file://…
//! magenta.png))` renders the magenta IMAGE at the avatar center after the
//! arrival drain — NOT the deterministic hash-of-name initials background.
//!
//! RED-for-the-right-reason (pre-C6): `Avatar::image()` eager-decodes the `Url`
//! → `PendingAsync` → `decode_status = Some(false)` → the paint body takes the
//! initials branch permanently, and paint never consults the loader (so no kick
//! ever happens). The center is the deterministic HSL background (never
//! magenta), so the post-drain `assert center == magenta` fails.
//!
//! AP#18 revert-replay: rewrite D5's `Ready` arm to leave `rendered_image =
//! false` → the center reverts to the initials background → RED. (Attacks the
//! state→draw mapping directly.)

#[allow(unused_imports)]
use crate::url_widget_support;

use url_widget_support::{
    is_magenta, maybe_dump, on_main, paint_and_read_center, write_magenta_png,
};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_widgets::avatar;

const SURFACE: i32 = 80;
const AVATAR_SIZE: f32 = 48.0;
const AVATAR_BOUNDS: Rect = Rect {
    origin: Point::new(16.0, 16.0),
    size: Size {
        width: AVATAR_SIZE,
        height: AVATAR_SIZE,
    },
};

#[test]
fn avatar_url_file_renders_image_not_initials_after_arrival() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "avatar.png", 8, 8);
        let av = avatar("Alice Cooper")
            .size(AVATAR_SIZE)
            .image(openapp_paint::ImageSource::Url(url));

        // First paint KICKS the loader (paint is the kick site, not `.image()`);
        // under `noop_spawner` `spawn_blocking` runs `fetch_blocking` inline and
        // posts `arrive` to the main-thread FIFO. This frame reads Loading.
        let _pre = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);

        // Drain the worker→main hop so the fixture decodes and the loader Signal
        // flips to Ready.
        openapp_async::drain_main_thread_queue();

        let post = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        maybe_dump(&av, AVATAR_BOUNDS, SURFACE, SURFACE, "wb_avatar_post");
        assert!(
            is_magenta(post),
            "post-arrival Avatar center must show the magenta IMAGE (Cover, clipped), \
             not the deterministic-color initials background; got {post:?}"
        );
    });
}
