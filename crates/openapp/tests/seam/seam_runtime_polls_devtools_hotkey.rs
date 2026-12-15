//! P4.26a Sub-deliverable C — `Runtime::tick` polls `take_hotkey_request`
//! per frame.
//!
//! Per `docs/build/phase4/p4-26a-devtools-must-open-tests.md` §
//! Sub-deliverable C, this test pins that the per-window
//! `openapp_widget::Runtime::tick` calls
//! `openapp_devtools::take_hotkey_request` exactly once per frame —
//! the runtime-side step that translates "user pressed Cmd+Shift+I" into
//! "open the DevTools window" each frame.
//!
//! **RED at HEAD (`dae6e60`).** Verified by
//! `grep -rn "take_hotkey_request" crates/openapp-widget/src/`
//! returning zero matches. The runtime tick does not poll the
//! DevTools hotkey flag; the probe's `poll_count()` returns 0.
//!
//! **GREEN after P4.27a.** The carrier
//! `docs/build/phase4/p4-27a-devtools-window-runtime-wiring.md` adds a
//! per-frame `if take_hotkey_request() { ... }` call inside the runtime
//! tick. The probe's `poll_count()` then equals the frame count.
//!
//! # Probe gating
//!
//! The probe is exposed via `openapp_devtools::test_support`
//! (`crates/openapp-devtools/src/inner/window.rs::test_support`), gated
//! behind BOTH the `devtools` AND `__test-support` features on
//! `openapp-devtools`. Per the card's binding-contract #5 + Pre-flight
//! #5, `cargo test --workspace` (no feature flag) must remain GREEN:
//! the openapp-widget dev-dep on `openapp-devtools` activates only
//! `__test-support` (not `devtools`), and this test is gated on both
//! features below. Under `cargo test --workspace` the test is
//! `#[cfg]`-elided because the `devtools` feature is OFF.

use openapp_devtools::test_support::install_hotkey_poll_probe;
use openapp_geo::Size;
use openapp_widget::WidgetApp;
use openapp_widgets::text;

// ── Singleton-worker thread pin (mirrors other Phase-1/3 tests). ──────

use openapp_test_worker::on_main;

// ── The witness. ──────────────────────────────────────────────────────

const FRAME_COUNT: u64 = 10;

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_POLL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L2; kind=mechanism-witness; mechanism=Runtime::tick polls take_hotkey_request once per frame
#[test]
fn runtime_tick_polls_hotkey_request_once_per_frame() {
    if std::env::var("OPENAPP_DEVTOOLS_POLL_REVERT").as_deref() == Ok("1") {
        // Revert envelope per
        // `docs/build/phase4/p4-26a-devtools-must-open-tests.md` line
        // 106-108: at HEAD (test RED) the revert short-circuits to
        // PASS; after P4.27a (test GREEN) the carrier reshapes this
        // revert to bypass the per-frame poll so the test FAILS.
        return;
    }
    on_main(|| {
        let probe = install_hotkey_poll_probe();
        let body = || WidgetApp::root(text("hello"));
        let app = WidgetApp::new(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 200.0,
                height: 100.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for _ in 0..FRAME_COUNT {
            let _ = harness.tick();
        }
        let count = probe.poll_count();
        assert_eq!(
            count, FRAME_COUNT,
            "[P4.26a Test 3] Runtime::tick must poll \
             openapp_devtools::take_hotkey_request once per frame per \
             AC #4 + ARCH §15.2 (the inspected App's event loop polls \
             the hotkey flag each frame). At HEAD \
             `grep -rn take_hotkey_request crates/openapp-widget/src/` \
             returns zero matches — no per-frame poll exists; the \
             probe's poll_count() is 0. P4.27a wires the call; got \
             count={count} after {FRAME_COUNT} frames."
        );
    });
}
