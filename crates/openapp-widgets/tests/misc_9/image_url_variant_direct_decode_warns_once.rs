//! phase7.4 C6 (re-derived from the pre-C6 `image_url_variant_placeholder_
//! until_phase5.rs`, R5) — the direct, synchronous `ImageSource::decode()`
//! `Url`-arm contract.
//!
//! `Url` sources are loaded and decoded ASYNCHRONOUSLY by the openapp-widgets
//! URL image loader (fetch on a worker, decode on the main thread at arrival).
//! A *direct* [`ImageSource::decode`] on a `Url` — the low-level sync path a
//! caller reaches for when bypassing the widget loader — genuinely cannot
//! fetch a network source from the `openapp-paint` layer, so it returns
//! [`ImageDecodeError::PendingAsync`] and emits a one-shot `log::warn!` pointing
//! the caller at the loader (D1/D2 KEEP the variant + guard + accessors; only
//! the stale "Phase 5" framing is retired).

use openapp_paint::{ImageDecodeError, ImageSource};

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=diagnostic; mechanism=url-variant-direct-decode-warn
#[test]
fn url_variant_returns_pending_async_and_logs_warn_once() {
    // Reset the one-shot flag (test-only accessor) so this test is
    // independent of test execution order.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_paint::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_paint::image_source::url_warning"])
            .expect("reset after fixture teardown")
    };
    assert!(!openapp_paint::__url_variant_warned_for_test());

    let url = url::Url::parse("https://avatars.example/foo.png").expect("valid url");
    let src = ImageSource::Url(url);
    match src.decode() {
        Ok(_) => panic!("a synchronous decode() on a Url cannot fetch it; expected PendingAsync"),
        Err(ImageDecodeError::PendingAsync) => {}
        Err(other) => panic!("unexpected error {:?}", other),
    }
    // The warn flag is now flipped (one-shot per process).
    assert!(openapp_paint::__url_variant_warned_for_test());

    // Second decode does NOT re-flip (one-shot semantics).
    let url2 = url::Url::parse("https://avatars.example/bar.png").expect("valid url");
    let src2 = ImageSource::Url(url2);
    let _ = src2.decode();
    assert!(openapp_paint::__url_variant_warned_for_test());
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=diagnostic; mechanism=url-variant-direct-decode-warn
#[test]
fn pending_async_error_display_names_the_url_image_loader() {
    // Re-derived (R5): the Display no longer names "Phase 5" — it names the
    // supported async path (the URL image loader) and that a synchronous
    // decode() cannot fetch a Url. Same rigor, new string.
    let err = ImageDecodeError::PendingAsync;
    let msg = format!("{}", err);
    assert!(
        msg.contains("asynchronously") && msg.contains("URL image loader"),
        "PendingAsync Display must name the async URL image loader path; got: {}",
        msg
    );
    assert!(
        !msg.contains("Phase 5"),
        "the stale 'Phase 5' framing must be retired from the Display; got: {}",
        msg
    );
}
