//! **P1.10.12 K3 — Error propagation chain: window construction error.**
//!
//! ## What this test asserts
//!
//! Window construction with an impossible config — a
//! [`WindowChrome::Custom`] whose title bar has no usable height — MUST
//! return [`PlatformError::InvalidChrome`] cleanly from the window-creation
//! pre-flight: no panic, no foreign-type leakage, a non-empty message.
//!
//! Concretely, K3 exercises two sub-paths:
//!
//! 1. **`WindowHandle::open` without a runtime** — when called before
//!    `run_app` has installed the multi-window dispatcher on the
//!    current thread, returns [`PlatformError::RuntimeNotStarted`]
//!    with the canonical diagnostic message. This is the canonical
//!    "construction blocked at the boundary" failure mode that K3
//!    tests via the test-friendly path (real winit construction is
//!    main-thread-only on macOS per `window_smoke.rs` boilerplate;
//!    K3 uses the same Failure-escalation pattern).
//!
//! 2. **`validate_chrome` with a malformed `WindowChrome::Custom`** — the
//!    chrome pre-flight (the single LIVE window-creation seam, called
//!    from `OpenAppHandler::create_window_with_id` before
//!    `build_attributes`) refuses a non-finite title-bar height with a
//!    typed `InvalidChrome`, while a well-formed `Custom` passes.
//!
//! ## What this catches
//!
//! - Future maker removing the geometry check in `validate_chrome`
//!   (a NaN title bar would reach the hit map and the native layout).
//! - Future maker refusing well-formed custom chrome again.
//! - Future maker dropping the `Result` return signature for
//!   `WindowHandle::open` / `validate_chrome` (panic-on-error
//!   refactor).
//!
//! ## What this does NOT catch (out of scope)
//!
//! - Whether real winit window creation succeeds under
//!   `WindowChrome::Default` (that's `window_smoke.rs`).
//! - Multi-window dispatcher behavior under contention (P1.10.2
//!   B4).
//! - Other `PlatformError` variants — see K1 sub-test 2 which
//!   witnesses Display + Debug + Error trait shape for all
//!   variants.
//!
//! ## Provenance
//!
//! P1.10.12 / SA63. Wave C gap-closure card. ARCH §3.10 row 85.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_platform::window::validate_chrome;
use openapp_platform::{PlatformError, WindowChrome, WindowConfig, WindowHandle};

/// K3 sub-test 1 — `WindowHandle::open` without runtime returns
/// `RuntimeNotStarted` with canonical diagnostic message.
///
/// The test thread has no `run_app` invocation behind it; the
/// dispatcher slot is therefore empty. The contract: return
/// `PlatformError::RuntimeNotStarted` with a non-empty message that
/// references the canonical user-facing remediation (call `run_app`
/// or install __test-support dispatcher).
#[test]
fn k3_window_handle_open_without_runtime_returns_runtime_not_started() {
    let config = WindowConfig::default()
        .title("K3 chain witness")
        .size(openapp_geo::Size {
            width: 100.0,
            height: 100.0,
        });

    let result = WindowHandle::open(config);
    let err = match result {
        Ok(_) => panic!(
            "K3 — WindowHandle::open from a thread with no dispatcher MUST return \
             Err(PlatformError::RuntimeNotStarted); got Ok(_) which would mean a \
             dispatcher leaked across test threads."
        ),
        Err(e) => e,
    };

    match err {
        PlatformError::RuntimeNotStarted { message } => {
            assert!(
                !message.is_empty(),
                "K3 — RuntimeNotStarted message must be non-empty for log \
                 diagnostics."
            );
            assert!(
                message.to_lowercase().contains("dispatcher")
                    || message.to_lowercase().contains("run_app"),
                "K3 — RuntimeNotStarted message `{message}` must reference \
                 the canonical remediation (`run_app` or `dispatcher`) so \
                 users know how to recover."
            );
        }
        other => panic!(
            "K3 — expected PlatformError::RuntimeNotStarted; got `{other:?}`. \
             The chain MUST surface the canonical variant for the \
             no-dispatcher boundary."
        ),
    }
}

/// K3 sub-test 2 — `validate_chrome` refuses a `WindowChrome::Custom` with
/// a non-finite title-bar height with `InvalidChrome`, and accepts a
/// well-formed one.
///
/// `validate_chrome` is the LIVE chrome pre-flight (called from
/// `OpenAppHandler::create_window_with_id` BEFORE `build_attributes`),
/// testable without a real winit event loop. The contract: typed error
/// variant + non-empty message + Display naming the chrome.
#[test]
fn k3_window_new_with_malformed_custom_chrome_returns_invalid_chrome() {
    let region = vec![Rect {
        origin: openapp_geo::Point::new(0.0, 0.0),
        size: openapp_geo::Size {
            width: 100.0,
            height: 32.0,
        },
    }];
    let well_formed = WindowConfig::default()
        .chrome(WindowChrome::custom(32.0).with_draggable_regions(region.clone()));
    validate_chrome(&well_formed)
        .unwrap_or_else(|err| panic!("K3 — a well-formed custom title bar opens: {err:?}"));

    let config = WindowConfig::default()
        .chrome(WindowChrome::custom(f32::NAN).with_draggable_regions(region));
    match validate_chrome(&config) {
        Err(PlatformError::InvalidChrome { message }) => {
            assert!(!message.is_empty(), "K3 — InvalidChrome message must be non-empty for log diagnostics.");
            let display = format!("{}", PlatformError::InvalidChrome { message: message.clone() });
            assert!(
                display.contains("chrome"),
                "K3 — Display impl for InvalidChrome `{display}` must contain the token `chrome` so log \
                 lines route on string match."
            );
        }
        other => panic!("K3 — a NaN title bar must be refused with PlatformError::InvalidChrome; got `{other:?}`."),
    }
}

/// K3 sub-test 3 — `WindowConfig::default()` produces a chrome that
/// passes the pre-flight.
///
/// Sanity witness: the `Default` and `None` variants MUST pass
/// `validate_chrome`. Catches a future maker accidentally tightening the
/// chrome pre-flight to reject them.
#[test]
fn k3_window_config_default_chrome_is_v01_supported() {
    let config = WindowConfig::default();
    // The default chrome is WindowChrome::Default per
    // `impl Default for WindowChrome`. The matches! check witnesses
    // this without coupling to the enum's internal layout.
    assert!(
        matches!(config.chrome, WindowChrome::Default),
        "K3 — WindowConfig::default() must produce WindowChrome::Default; \
         a regression here means future makers tightened the chrome \
         contract silently."
    );

    // The LIVE pre-flight `validate_chrome` must ACCEPT Default chrome.
    // The seam witness is the Ok(()) accept branch.
    validate_chrome(&config).unwrap_or_else(|err| {
        panic!(
            "K3 — validate_chrome with WindowChrome::Default must accept \
             (Ok); got Err `{err:?}`."
        )
    });

    // WindowChrome::None must also pass the gate.
    let cfg_none = WindowConfig::default().chrome(WindowChrome::None);
    validate_chrome(&cfg_none).unwrap_or_else(|err| {
        panic!(
            "K3 — validate_chrome with WindowChrome::None must accept (Ok); \
             got Err `{err:?}`."
        )
    });
}

/// K3 sub-test 4 — Display impl for `WindowCreation` mentions
/// canonical "window" token (chain witness for the alternate
/// failure path).
///
/// The live platform window-creation path raises `WindowCreation`
/// (distinct from the chrome pre-flight's `InvalidChrome`). The Display
/// impl for `WindowCreation` MUST produce a diagnostic containing the
/// canonical "window" token so log routing works for THIS variant too.
/// Pins both chain endpoints of the v0.1 window-construction surface
/// (chrome pre-flight `InvalidChrome` AND backend `WindowCreation`).
#[test]
fn k3_window_creation_error_display_has_canonical_token() {
    // Synthesize the variant directly — the `WindowCreation` error is
    // raised by the live platform window-creation path
    // (`OpenAppHandler::create_window_with_id`), which needs a real
    // winit event loop; this Display-contract witness pins the message
    // shape without booting one.
    let err = PlatformError::WindowCreation {
        backend: "winit",
        message: "K3 synthetic — chain witness for WindowCreation path".to_string(),
    };
    let display = format!("{err}");
    assert!(
        !display.is_empty(),
        "K3 — Display impl for WindowCreation produced empty string."
    );
    assert!(
        display.to_lowercase().contains("window"),
        "K3 — Display impl for WindowCreation `{display}` must contain \
         canonical token `window` so log routing on error-string works."
    );
    assert!(
        display.contains("winit"),
        "K3 — Display impl `{display}` must include the backend tag so \
         downstream users can route on backend (winit vs appkit vs ...) \
         in their log handlers."
    );
}
