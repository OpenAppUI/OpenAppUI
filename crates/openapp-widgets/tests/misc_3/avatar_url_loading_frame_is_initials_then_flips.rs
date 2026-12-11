//! phase7.4 C6 — W-c. Two observations in one flow: the PRE-arrival frame
//! (paint BEFORE any drain) shows the initials fallback (center == the
//! deterministic hash-of-name background, NOT magenta), AND after the arrival
//! drain the SAME avatar flips to the magenta image.
//!
//! RED-for-the-right-reason — this witness attacks a DIFFERENT mutation than
//! W-b:
//! - The pre-arrival clause guards "never synchronously fetch+decode a `Url`
//!   inside `paint`": a regression that blocked in paint would make the
//!   pre-drain frame ALREADY magenta, failing `assert pre == bg`.
//! - The post-drain clause fails before the fix (no flip ever happens).
//!
//! AP#18: (i) revert D5's `Ready` arm → post never flips → RED; (ii) a
//! synchronous-decode mutation (route `Url` through a blocking fetch in paint)
//! → pre already magenta → RED. Both attack REAL mechanisms.

#[allow(unused_imports)]
use crate::url_widget_support;

use url_widget_support::{
    is_magenta, maybe_dump, on_main, paint_and_read_center, paint_full_rgba, write_magenta_png,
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
fn avatar_url_pre_arrival_is_initials_then_flips_to_image() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "flip.png", 8, 8);
        let av = avatar("Alice Cooper")
            .size(AVATAR_SIZE)
            .image(openapp_paint::ImageSource::Url(url));

        // PRE-arrival frame: this paint KICKS the loader but the decode is
        // deferred to the drain, so the frame reads Loading → initials fallback.
        // The center must be NOT magenta (a magenta pre-frame would betray a
        // synchronous in-paint fetch+decode — the async-not-sync contract).
        let pre = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        maybe_dump(&av, AVATAR_BOUNDS, SURFACE, SURFACE, "wc_avatar_pre");
        assert!(
            !is_magenta(pre),
            "pre-arrival frame must NOT be magenta (async-not-sync contract); got {pre:?}"
        );
        // …and it must be EXACTLY the initials-fallback frame — byte-identical to
        // a no-image avatar of the same name (channel-order-agnostic). This pins
        // "Loading paints the initials fallback", distinguishing it from a blank
        // or partially-drawn frame.
        let pre_frame = paint_full_rgba(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        let initials_ref = paint_full_rgba(
            &avatar("Alice Cooper").size(AVATAR_SIZE),
            AVATAR_BOUNDS,
            SURFACE,
            SURFACE,
        );
        assert_eq!(
            pre_frame, initials_ref,
            "pre-arrival (Loading) frame must be byte-identical to the no-image initials avatar"
        );

        // Arrival drain → Ready(img).
        openapp_async::drain_main_thread_queue();

        let post = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        maybe_dump(&av, AVATAR_BOUNDS, SURFACE, SURFACE, "wc_avatar_post");
        assert!(
            is_magenta(post),
            "post-arrival frame must flip to the magenta image; got {post:?}"
        );
    });
}
