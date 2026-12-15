//! phase7.4 C6 — W-d. `avatar(name).image(ImageSource::Url(file://…/does-not-
//! exist.png))` shows the deterministic-color initials fallback and STAYS there
//! across the arrival drains — the `Failed` state never leaks a magenta /
//! garbage / late-arriving frame.
//!
//! Load-bearing shape (per the card): under the OLD contract a missing-file
//! avatar also rendered initials, so the center-color observable coincides.
//! This witness pins the NEW `Failed → fall-through-to-initials` mapping (D5)
//! with a BYTE-EXACT frame-equality assertion against a reference no-image
//! avatar of the same name: any regression that made the `Failed` arm draw a
//! clip / a layer / a placeholder / suppress the initials would diverge the
//! frame, even though the center pixel (always the background rrect) would not.
//!
//! AP#18: mutate the widget `Url` branch so `Failed` routes through the image
//! draw (e.g. an `error_placeholder` handle inside a `save`/`clip_rrect`/
//! `restore` bracket) → the Failed frame diverges from the pure-initials
//! reference → RED. Attacks the real state→branch mapping.

#[allow(unused_imports)]
use crate::url_widget_support;

use url_widget_support::{is_magenta, maybe_dump, on_main, paint_and_read_center, paint_full_rgba};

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
const NAME: &str = "Fiona Glenanne";

#[test]
fn avatar_url_failed_missing_file_persists_initials() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        // A well-formed file:// URL to a path that does NOT exist → the loader's
        // fetch_blocking returns an Io error → arrive maps it to Failed.
        let missing = dir.path().join("does-not-exist.png");
        let url = url::Url::from_file_path(&missing).expect("absolute path");
        let av = avatar(NAME)
            .size(AVATAR_SIZE)
            .image(openapp_paint::ImageSource::Url(url));

        // First paint kicks the loader (missing file → Err on the worker).
        let _pre = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        // Multiple drains: prove nothing arrives late as a spurious image frame.
        openapp_async::drain_main_thread_queue();
        openapp_async::drain_main_thread_queue();

        let post = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        maybe_dump(&av, AVATAR_BOUNDS, SURFACE, SURFACE, "wd_avatar_failed");
        assert!(
            !is_magenta(post),
            "a Failed Url load must NEVER leak a magenta image frame; got {post:?}"
        );

        // BYTE-EXACT: the Failed-Url frame must be pixel-identical to a plain
        // no-image avatar of the same name — the `Failed` arm falls through to
        // the SAME initials path (background rrect + initials) with no extra
        // draw ops. This is the load-bearing, channel-order-agnostic pin: any
        // regression that made the `Failed` arm draw a clip / layer /
        // placeholder or suppress the initials diverges the frame, even though
        // the center pixel (always the background rrect) would not.
        let failed_frame = paint_full_rgba(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        let reference = avatar(NAME).size(AVATAR_SIZE);
        let reference_frame = paint_full_rgba(&reference, AVATAR_BOUNDS, SURFACE, SURFACE);
        assert_eq!(
            failed_frame, reference_frame,
            "the Failed-Url avatar frame must be byte-identical to a no-image \
             initials avatar (the Failed arm adds no draw ops)"
        );
    });
}
