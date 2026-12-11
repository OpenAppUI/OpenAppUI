//! phase7.4 C5 — W5 (R8): under `noop_spawner` the loader must NOT panic and
//! must resolve. `noop_spawner.spawn_local` PANICS by contract, but the loader
//! kicks via `spawn_blocking` (which `noop_spawner` runs SYNCHRONOUSLY), so the
//! forbidden path is never taken. This makes R8's "must not route through
//! `noop.spawn_local` blindly" executable.
//!
//! RED-for-the-right-reason (AP#18, `spawn_blocking_choice`): replace the
//! `spawn_blocking` kick with a `spawn_local(async { .. net::fetch(..).await ..
//! })` shape. Under `noop_spawner` the `spawn_local` call PANICS before any
//! await — the process unwinds and the witness fails. Attacks the exact
//! spawn_blocking-vs-spawn_local design crux, not a vacuous proxy.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::{on_main, write_temp_png};
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

#[test]
fn noop_spawner_no_panic_resolves_ready() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());

        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_temp_png(dir.path(), "noop.png", 3, 4, [0, 128, 255, 255]);
        let src = ImageSource::Url(url);

        // Must not panic: the kick is `spawn_blocking` (synchronous under noop),
        // never the panicking `spawn_local`.
        let _ = url_image_state(&src); // first touch: mint + kick
        openapp_async::drain_main_thread_queue();

        assert!(
            matches!(url_image_state(&src), UrlImageState::Ready(_)),
            "noop_spawner resolves the file:// load to Ready without panicking"
        );
        drop(dir);
    });
}
