//! phase7.4 airtight covC — coverage: the Avatar `Url` arrival REACTIVE flip.
//!
//! `Avatar::paint` reads `url_image_loader::url_image_state(source)` on
//! the `Url` arm. That read registers a paint-read SUBSCRIPTION on the loader
//! signal, so the loader's arrival `Signal::set` (url_image_loader.rs `arrive`)
//! marks the reading avatar dirty and schedules a repaint — the "no-callback
//! reactive flip" the avatar rustdoc promises (avatar.rs: "the loader's
//! `Ready`/`Failed` `Signal::set` at byte-arrival wakes the frame loop and this
//! avatar repaints, flipping initials → image with no callback").
//!
//! The existing avatar/image `Url` witnesses
//! (`avatar_image_override_bytes_then_url_last_wins.rs`,
//! `image_url_file_paints_pixels_after_arrival.rs`) only ASSUME this flip: they
//! call `paint` a SECOND time by hand after the drain to observe the image.
//! This witness pins the reactive seam itself — that the arrival `set` alone
//! (with NO manual repaint) re-runs the subscribing paint computation.
//!
//! ## The seam under test
//!
//! `Avatar::paint` runs inside an `openapp_signals::effect`. The effect's
//! initial run paints once (loader `Loading` → subscription captured; the fetch
//! is kicked, its `arrive` queued). Then `drain_main_thread_queue()` runs
//! `arrive`, which `set`s the loader signal to `Ready`; that write invalidates
//! the subscribing effect, so the NEXT `SignalRuntime::flush()` re-runs it — a
//! second paint the test never issued by hand.
//!
//! ## Band-aid-immune / production-symbol
//!
//! Two independent observables:
//!   1. the SUBSCRIPTION/DIRTY seam — a re-run counter incremented inside the
//!      effect (real reactive re-run driven by the production `set`), which
//!      goes 1 → 2 only because the production paint's signal read was
//!      invalidated by the production `arrive` write; a further flush with no
//!      new write keeps it at 2 (edge-triggered, not flush-spurious);
//!   2. the RENDERED FLIP — the effect's re-run repaints the avatar and its
//!      center pixel flips from non-fixture (Loading → initials/background) to
//!      the magenta fixture (Ready → the decoded image), off a real Skia raster
//!      surface.
//!
//! The only reactive dependency captured during paint is the loader signal (the
//! avatar name/status are `MaybeSignal::value`, whose `get()` does not
//! subscribe), so the re-run is unambiguously the arrival `set`.
//!
//! ## AP#18 revert-replay
//!
//! Delete `arrive`'s `sig.set(state)` (url_image_loader.rs): the subscription is
//! never invalidated → the effect never re-runs → the counter stays 1 and the
//! center never flips to magenta → RED. Equivalently, drop the `Url`-arm
//! `url_image_state(..)` read in `Avatar::paint`: no subscription forms →
//! RED. Both attack the real production seam, not a proxy flag.

#[allow(unused_imports)]
use crate::url_widget_support;

use std::cell::Cell;
use std::rc::Rc;

use url_widget_support::{is_magenta, on_main, paint_and_read_center, write_magenta_png};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::ImageSource;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_widgets::{avatar, url_image_loader::url_image_state, url_image_loader::UrlImageState};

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
fn avatar_url_arrival_set_reactively_reruns_paint_no_manual_repaint() {
    on_main(|| {
        // Deterministic synchronous spawner: `spawn_blocking` runs the loader's
        // `fetch_blocking` inline and posts `arrive` to the main-thread FIFO, so
        // arrival is deferred to the explicit drain below (no sleep-race).
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "avatar.png", 8, 8);
        // Same URL for the avatar source and the out-of-effect signal read → the
        // same `ImageHash` key → the same registry `Signal`.
        let src = ImageSource::Url(url.clone());
        let av = avatar("Zoe Zephyr")
            .size(AVATAR_SIZE)
            .image(ImageSource::Url(url));

        // Reactive observables, shared into the effect.
        let paints = Rc::new(Cell::new(0u32));
        let last_center = Rc::new(Cell::new((0u8, 0u8, 0u8, 0u8)));

        // Register the effect: its body paints the avatar (the PRODUCTION read
        // of `url_image_state(source)` on the Url arm subscribes THIS
        // effect) and records the re-run count + the rendered center pixel. The
        // initial run also kicks the fetch (first sight of the key), queuing
        // `arrive`.
        let _e = {
            let paints = Rc::clone(&paints);
            let last_center = Rc::clone(&last_center);
            guarded_effect(move || {
                paints.set(paints.get() + 1);
                let px = paint_and_read_center(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
                last_center.set(px);
            })
        };

        // Pre-arrival: the effect ran exactly once at registration; the loader is
        // still Loading (arrive is queued, not run), so the center is NOT the
        // fixture — the avatar shows its initials/background fallback.
        assert_eq!(
            paints.get(),
            1,
            "the paint effect runs exactly once at registration"
        );
        assert!(
            !is_magenta(last_center.get()),
            "pre-arrival the avatar paints its Loading fallback, not the fixture image; got {:?}",
            last_center.get()
        );

        // Run the worker→main hop: `arrive` decodes and `set`s the loader signal
        // to Ready. This is the ONLY action the test takes — it never repaints by
        // hand. The `set` invalidates the subscribing paint effect; the flush
        // re-runs it.
        openapp_async::drain_main_thread_queue();
        SignalRuntime::flush();

        // (1) SUBSCRIPTION/DIRTY seam: the arrival `set` reactively re-ran the
        //     avatar's paint effect — no manual repaint issued.
        assert_eq!(
            paints.get(),
            2,
            "the loader arrival Signal::set must reactively re-run the subscribing avatar paint \
             effect (a second, un-issued paint) — got {} runs",
            paints.get()
        );
        // (2) RENDERED FLIP: that reactive re-run drew the decoded image.
        assert!(
            is_magenta(last_center.get()),
            "the reactive re-run must repaint the avatar with the arrived image (center flips to \
             the magenta fixture); got {:?}",
            last_center.get()
        );

        // Edge-triggered, not flush-spurious: a flush with NO new write does not
        // re-run the effect.
        SignalRuntime::flush();
        assert_eq!(
            paints.get(),
            2,
            "a flush with no new arrival must not re-run the paint effect (the flip is \
             edge-triggered by the arrival set, not by any flush)"
        );

        // Independent confirmation the underlying loader state is Ready.
        assert!(
            matches!(url_image_state(&src), UrlImageState::Ready(_)),
            "the loader state resolved Ready at arrival"
        );
        drop(dir);
    });
}
