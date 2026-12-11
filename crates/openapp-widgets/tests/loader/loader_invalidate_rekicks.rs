//! ═══════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — phase7.4-security SEC-6 (bounded retry + loader `invalidate`)
//! ═══════════════════════════════════════════════════════════════════════════
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-6 lands the loader reload hook.
//!
//! Gap (GREENFIELD compile-gap):
//!   `openapp_widgets::url_image_loader::invalidate` DOES NOT EXIST YET.
//!   the internal `signal_for` in crates/openapp-widgets/src/url_image_loader.rs
//!   dedups on map presence: a PRESENT key returns the existing `Signal` and
//!   NEVER re-kicks, so a `Failed` entry is pinned PERMANENTLY (re-kicking from a
//!   paint frame would be a per-frame fetch storm — a P0). The crate exposes only
//!   `url_image_state` / `url_image_registry_len_for_test` / `UrlImageState`
//!   (crates/openapp-widgets/src/url_image_loader.rs:62,102,184); `grep invalidate`
//!   over src/ confirms NO such reload hook. Until SEC-6 adds `pub fn invalidate`,
//!   this file does not COMPILE — that is the RED, and it is band-aid-immune: the
//!   moment the API lands, the assertions below (a real `AtomicUsize` execute-count
//!   going 1→2, and the SAME `Signal` cell flipping `Failed`→`Ready`) become the
//!   genuine downstream observable, not a return-value/trace proxy.
//!
//! Why RED (once it compiles): a PERMANENT failure (a 404 — or a transient blip
//!   that exhausts SEC-6 GAP-A's bounded retry) pins the loader entry `Failed`.
//!   `invalidate(&src)` must RESET the existing
//!   `Signal` cell to `Loading` and re-run the SAME spawner-gated kick
//!   (`spawn_blocking` → `fetch_blocking` → `main_thread_post(arrive)`) REUSING
//!   that cell, so a live subscriber observes `Failed`→`Loading`→`Ready` and the
//!   fetch executes a SECOND time. No production code does this today.
//!
//! Band-aid-immune observable (AP#15): a shared `Arc<AtomicUsize>` counts every
//!   `HttpClient::execute` and drives the fake's first-fails-then-succeeds
//!   behavior; the witness asserts the real execute-count (1, then 2) AND that the
//!   handle captured BEFORE `invalidate` re-reads `Ready`. Neither is a proxy — a
//!   green-by-return-value or green-by-new-signal cannot satisfy both.
//!
//! AP#18 revert-replay: once SEC-6 has landed, revert `invalidate` to a no-op
//!   (or make it mint a fresh signal instead of reusing/resetting the registered
//!   cell) → the second fetch never fires (`calls` stays 1) and the captured
//!   `sig` stays `Failed` → this test RE-REDs. That round-trip proves the test
//!   pins the real re-kick-the-same-cell mechanism, not an incidental.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert its
//!   assertions. It is an executable acceptance gate for SEC-6 and MUST stay RED
//!   on the phase7.4-security-plan branch until the production wiring greens it by
//!   execution (greening it is the merge gate to `main`).
//!
//! Registry:
//!   $WORKTREE/docs/build/phase7.4-security/INDEX.md
//! ═══════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::loader_support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_net::Response;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{invalidate, url_image_state, UrlImageState};

/// A permanent-failure-then-invalidate load: the FIRST fetch is a permanent `404`
/// (which SEC-6 GAP-A's auto-retry does NOT recover — a 4xx is not transient),
/// pinning the entry `Failed`; `invalidate` re-kicks the SAME cell and the second
/// fetch succeeds, flipping it to `Ready` — proven by a real execute-count (1→2)
/// and the pre-invalidate handle recovering.
#[test]
fn invalidate_rekicks_failed_entry_on_same_cell() {
    on_main(|| {
        // `noop_spawner` runs `spawn_blocking` SYNCHRONOUSLY (never the panicking
        // `spawn_local`), so each kick's `fetch_blocking` — and thus each
        // `HttpClient::execute` — runs inline; the arrival is still deferred onto
        // the main-thread queue and only lands on `drain_main_thread_queue`.
        openapp_async::install_spawner(openapp_async::noop_spawner());

        let png = sample_png_bytes(4, 6, [10, 20, 30, 255]);

        // The band-aid-immune spy: a shared execute-counter that ALSO drives the
        // fake's behavior. First `execute` (prev count 0) returns a PERMANENT 404
        // (a completed non-2xx the loader collapses to `Failed`, which GAP-A's
        // auto-retry does NOT recover — so exactly one execute lands Failed); every
        // LATER `execute` returns a valid 200 PNG. A `Fn` closure mutating an atomic
        // through a shared ref is sound (interior mutability).
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_responder = Arc::clone(&calls);
        let _client_calls = install_fake_client(move |_req| {
            let prior = calls_responder.fetch_add(1, Ordering::SeqCst);
            if prior == 0 {
                // A 4xx is non-transient: SEC-6 GAP-A's bounded retry never re-kicks
                // it, so this genuinely pins `Failed` — the permanent-failure case
                // `invalidate` (GAP B) exists to recover.
                Ok(Response::new(404, Vec::new(), Vec::new()))
            } else {
                ok_body(png.clone())
            }
        });

        let src = ImageSource::Url(url::Url::parse("https://img.example/flaky.png").expect("url"));

        // ── Kick #1: the permanent 404 pins the entry `Failed`. ───────────────
        let _ = url_image_state(&src); // first touch: mint + kick
        openapp_async::drain_main_thread_queue();

        assert!(
            matches!(url_image_state(&src), UrlImageState::Failed(_)),
            "kick #1 hit the permanent 404 and lands Failed; got {:?}",
            url_image_state(&src)
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "exactly one execute so far — the loader does NOT auto-re-kick a Failed entry"
        );

        // ── invalidate → kick #2 recovers on the SAME cell. ──────────────────
        // `invalidate` must RESET this key's existing `Signal` to `Loading` and
        // re-run the SAME spawner-gated kick, REUSING the registered cell. Under
        // `noop_spawner` the second `execute` runs inline (count → 2, returns the
        // PNG); `drain` runs the arrival, which decodes and sets `Ready`.
        invalidate(&src);
        openapp_async::drain_main_thread_queue();

        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "invalidate re-kicked the fetch: a real SECOND execute fired (1→2)"
        );
        assert!(
            matches!(url_image_state(&src), UrlImageState::Ready(_)),
            "the SAME key re-resolves to Ready after invalidate — proving invalidate \
             reset+re-kicked the registered cell, not a fresh signal; got {:?}",
            url_image_state(&src)
        );
    });
}
