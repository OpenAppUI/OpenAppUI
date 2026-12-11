//! **URL-open surface — umbrella reachability + `open_url` behavior smoke.**
//!
//! Pins the fold that makes launching a link reachable from umbrella-only app
//! code (found building `examples/feed-reader`, which must open the selected
//! article in the browser). Two things are verified:
//!
//! 1. **Reachability** — `open_url`, the `UrlService` trait, the
//!    `PlatformUrlService` alias, the `NoopUrlService` fallback, and the
//!    external `Url` type all resolve through `openapp` alone (crate-root tier;
//!    the prelude tier + the compile-only signature pin live in the
//!    `_open_url_reachability_doctest_anchor` doctest in `lib.rs`).
//! 2. **Behavior** — `open_url`'s honest `Result` contract (DECISIONS.md D4/D5,
//!    no silent failure):
//!    - a malformed input string → `PlatformError::InvalidUrl`;
//!    - the no-op backend's `open` → `PlatformError::Unsupported` (NOT `Ok`);
//!    - the exact signature `fn(&str) -> Result<(), PlatformError>`.
//!
//! These assertions are **side-effect-free on macOS**: the parse-failure arm
//! returns before any service is constructed, and the no-op contract is checked
//! against `NoopUrlService` directly — so nothing here reaches
//! `NSWorkspace::openURL` and pops a real browser tab. The end-to-end
//! `open_url(valid) == Err(Unsupported)` assertion is `#[cfg]`-gated to hosts
//! without a native backend, so it documents/enforces the
//! headless contract without opening a browser on the developer's Mac.
//!
//! No signal runtime / main-thread harness is needed: `NoopUrlService` now
//! defers its inbound deep-link signal to first use, so constructing one and
//! calling `open` never touches the reactive graph.

use openapp::{open_url, NoopUrlService, PlatformError, Url, UrlService};

/// A malformed input is surfaced honestly as `InvalidUrl`, carrying the verbatim
/// offending string — NOT mapped onto the semantically-wrong `Unsupported`
/// "backend lacks capability" variant (D4 — no dishonest error). Parse fails
/// before any platform service is constructed, so this runs everywhere with no
/// side effect.
#[test]
fn open_url_rejects_a_malformed_string_as_invalid_url() {
    let err = open_url("not a valid url")
        .expect_err("a string that is not a well-formed URL must not type-check as opened");
    match err {
        PlatformError::InvalidUrl { input, .. } => {
            assert_eq!(
                input, "not a valid url",
                "InvalidUrl must carry the offending input verbatim"
            );
        }
        other => panic!("expected PlatformError::InvalidUrl, got {other:?}"),
    }
}

/// The no-op backend `open_url` falls back to on every non-macOS / headless
/// target returns the EXACT `Unsupported` variant — never a silent `Ok`. This
/// pins the contract `open_url` propagates faithfully; asserted against the
/// re-exported `NoopUrlService` directly so it runs (and passes) on macOS too,
/// where `PlatformUrlService` is instead the real `NSWorkspace` backend.
#[test]
fn noop_backend_open_returns_unsupported_never_ok() {
    let url = Url::parse("https://example.com").expect("literal is a well-formed URL");
    let err = NoopUrlService::new()
        .open(&url)
        .expect_err("the no-op URL backend must NOT return Ok — D5 no silent failure");
    assert!(
        matches!(
            err,
            PlatformError::Unsupported {
                capability: "url_open",
                backend: "noop"
            }
        ),
        "expected Unsupported {{ capability: \"url_open\", backend: \"noop\" }}, got {err:?}"
    );
}

/// The exact public signature is pinned as a concrete `fn` pointer — reachable +
/// callable-as-`fn(&str) -> Result<(), PlatformError>` — WITHOUT invoking it (a
/// real call hands the URL to the OS default browser on macOS; this test must
/// stay side-effect-free).
#[test]
fn open_url_has_the_str_to_platformerror_signature() {
    let _f: fn(&str) -> Result<(), PlatformError> = open_url;
}

/// End-to-end no-op contract: on a target whose `PlatformUrlService` IS the
/// no-op, `open_url` of a well-formed URL
/// propagates the backend's `Unsupported` faithfully — it does NOT swallow it
/// into `Ok`. Gated off macOS so the developer's Mac never opens a browser here;
/// runs in non-macOS CI.
// LNX-URL (lsvc-09): Linux has its own isolated launcher witness below.
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
#[test]
fn open_url_of_valid_link_is_unsupported_on_noop_targets() {
    let err = open_url("https://example.com")
        .expect_err("the no-op PlatformUrlService must surface Unsupported, never a silent Ok");
    assert!(
        matches!(
            err,
            PlatformError::Unsupported {
                capability: "url_open",
                ..
            }
        ),
        "expected Unsupported for url_open on a no-op target, got {err:?}"
    );
}

/// Windows (svc-09): the umbrella's `open_url` reaches `ShellExecuteW`, which
/// succeeds even for an unreachable host — the browser owns the failure.
#[cfg(windows)]
#[test]
fn open_url_of_valid_link_is_ok_on_windows() {
    open_url("https://example.invalid/").expect("ShellExecuteW accepted the URL");
}

/// Exercise the public Linux route without launching an ambient browser.
#[cfg(target_os = "linux")]
#[test]
fn open_url_of_valid_link_reaches_linux_desktop_launcher() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    const URL: &str = "https://example.invalid/a?b=c";
    if let Some(record) = std::env::var_os("OPENAPP_URL_STUB_RECORD") {
        open_url(URL).expect("the Linux desktop launcher accepted the URL");
        let deadline = Instant::now() + Duration::from_secs(2);
        while std::fs::read_to_string(&record).ok().as_deref() != Some(URL) {
            assert!(Instant::now() < deadline, "launcher never received the URL");
            std::thread::sleep(Duration::from_millis(5));
        }
        return;
    }
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = std::env::temp_dir().join(format!(
        "openapp-url-stub-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let scratch = Scratch(root);
    let launcher = scratch.0.join("xdg-open");
    std::fs::write(
        &launcher,
        "#!/bin/sh\nprintf '%s' \"$1\" > \"$OPENAPP_URL_STUB_RECORD\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "open_url_umbrella_surface::open_url_of_valid_link_reaches_linux_desktop_launcher",
            "--nocapture",
        ])
        .env("PATH", &scratch.0)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/openapp-test-bus",
        )
        .env("OPENAPP_URL_STUB_RECORD", scratch.0.join("record"))
        .env_remove("FLATPAK_ID")
        .env_remove("SNAP")
        .status()
        .unwrap();
    assert!(status.success(), "isolated Linux URL witness: {status}");
}
