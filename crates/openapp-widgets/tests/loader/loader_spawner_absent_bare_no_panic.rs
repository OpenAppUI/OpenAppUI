//! phase7.4 C5 — W4 (R8): under a BARE runtime (no `install_spawner*` ever
//! called) `url_image_state` must not panic, must return the `Loading` sync
//! fallback, and must NOT kick a fetch.
//!
//! RED-for-the-right-reason (AP#18, `r8_guard`): remove the
//! `if spawner_installed()` guard (always kick). Under the bare runtime the
//! kick runs `spawn_blocking`, whose `with_spawner` does
//! `expect("install_spawner not called")` and PANICS — the process unwinds and
//! the witness fails. The observable is "the body did not unwind" + a real
//! execute-count of 0.

#[allow(unused_imports)]
use crate::loader_support;

use std::sync::atomic::Ordering;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{url_image_state, UrlImageState};

#[test]
fn bare_runtime_no_panic_stays_loading_no_fetch() {
    on_main(|| {
        // Deliberately NO `install_spawner*` — the bare-runtime arm.
        let calls = install_fake_client(|_req| ok_body(Vec::new()));

        let src = ImageSource::Url(url::Url::parse("https://img.example/bare.png").expect("url"));
        // Must not panic (the guard skips the offload on the absent slot/proxy).
        assert!(
            matches!(url_image_state(&src), UrlImageState::Loading),
            "a bare runtime shows the Loading sync fallback"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "no spawner installed -> no kick -> zero fetches"
        );
    });
}
