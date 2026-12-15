//! Main-thread macOS smoke for card **w5-71**: an UNBUNDLED process installs
//! the platform defaults and posts a notification without aborting.
//!
//! # Why `harness = false`
//!
//! The crash lives on the real main thread: `install_platform_defaults()`
//! builds the notification service only when `MainThreadMarker::new()` is
//! `Some`, and libtest runs each `#[test]` on a worker thread, where it is
//! `None` — which is why no ordinary test ever saw it. With `harness = false`
//! this `main()` IS the process main thread (the G109 `print_macos_smoke`
//! precedent), and a test binary under `target/*/deps` has no `.app` bundle —
//! the same shape as every `cargo run` of an example. nextest runs the binary
//! as its own process, so an abort fails this test alone.
//!
//! # What it asserts
//!
//! Before w5-71 the process ABORTED inside
//! `+[UNUserNotificationCenter currentNotificationCenter]`
//! (`NSInternalInconsistencyException 'bundleProxyForCurrentProcess is nil'`),
//! reached at install. Now, unbundled:
//!
//! - installing the defaults and posting TWICE never aborts; each post is
//!   `Err(Unsupported { capability: "notification", .. })`;
//! - exactly ONE `notification::unbundled` warning event is emitted in total;
//! - `request_permission` answers `Unavailable` (never `Denied`), and
//!   `backend_kind` is `Noop`;
//! - LAZINESS: with the bundle check answered "bundled" (__test-support), the
//!   defaults install WITHOUT creating the notification center — an eager
//!   constructor would call `currentNotificationCenter()` right there and abort
//!   this unbundled process. The center-creation counter stays 0 throughout.
//!
//! The matching `[[test]] name = "notification_unbundled_smoke", harness =
//! false, required-features = ["__test-support"]` stanza lives in this crate's
//! `Cargo.toml`.

// A `harness = false` target needs a `main` on every OS; the body is macOS-only.
#[cfg(target_os = "macos")]
mod macos_only {
    use openapp_platform::PlatformError;
    use openapp_platform_services::macos::notification::{
        center_creations_for_test, override_bundle_check_for_test,
    };
    use openapp_platform_services::{
        install_platform_defaults, Notification, NotificationService, PermissionState,
        ServiceBackendKind,
    };
    use openapp_trace::TestSubscriber;
    use std::future::Future;

    fn check(name: &str, cond: bool, detail: &str) {
        if cond {
            println!("PASS: {name}");
        } else {
            println!("FAIL: {name} — {detail}");
            std::process::exit(1);
        }
    }

    pub(super) fn main() {
        // nextest / libtest `--list` protocol (REQUIRED for `harness = false`).
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            if !args.iter().any(|a| a == "--ignored") {
                println!("notification_unbundled_smoke: test");
            }
            return;
        }

        // (b) Laziness, first: answer the bundle check "bundled" and install.
        // An eager constructor creates the center here — and aborts.
        override_bundle_check_for_test(Some(true));
        let bundled = install_platform_defaults();
        check(
            "installing the defaults (bundled) creates no notification center",
            center_creations_for_test() == 0,
            &format!("{} center creation(s)", center_creations_for_test()),
        );
        check(
            "an unused bundled service reports the macOS backend",
            bundled.notification.as_ref().map(|n| n.backend_kind())
                == Some(ServiceBackendKind::MacosNotification),
            "backend_kind",
        );
        drop(bundled);
        override_bundle_check_for_test(None);

        // (a) The real process: unbundled.
        let installed = TestSubscriber::install();
        // The production startup path (`WidgetApp::new` calls this).
        let services = install_platform_defaults();
        let notification = services
            .notification
            .as_ref()
            .expect("on the main thread the notification service is built");

        let first = notification.post(Notification::new("w5-71").with_body("unbundled"));
        let second = notification.post(Notification::new("w5-71 again"));
        for (label, result) in [("first", &first), ("second", &second)] {
            check(
                &format!("{label} post without a bundle is Unsupported, not an abort"),
                matches!(
                    result,
                    Err(PlatformError::Unsupported {
                        capability: "notification",
                        ..
                    })
                ),
                &format!("{result:?}"),
            );
        }
        // Unbundled, cancel is inert (nothing was ever posted) — and must not abort.
        notification.cancel(openapp_platform_services::NotificationId::new("w5-71"));
        let permission = {
            let mut future = std::pin::pin!(notification.request_permission());
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            future.as_mut().poll(&mut cx)
        };
        check(
            "request_permission unbundled is Unavailable, never Denied",
            matches!(
                permission,
                std::task::Poll::Ready(PermissionState::Unavailable { .. })
            ),
            &format!("{permission:?}"),
        );
        check(
            "an unbundled service reports the Noop backend",
            notification.backend_kind() == ServiceBackendKind::Noop,
            &format!("{:?}", notification.backend_kind()),
        );
        let warnings = installed
            .subscriber()
            .count_events_named("notification::unbundled");
        check(
            "exactly one notification::unbundled warning in total",
            warnings == 1,
            &format!("{warnings} warning event(s)"),
        );
        check(
            "no notification center was ever created",
            center_creations_for_test() == 0,
            &format!("{} center creation(s)", center_creations_for_test()),
        );
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    macos_only::main();
    #[cfg(not(target_os = "macos"))]
    eprintln!("SKIP: notification_unbundled_smoke is a macOS-only main-thread binary; nothing to run here");
}
