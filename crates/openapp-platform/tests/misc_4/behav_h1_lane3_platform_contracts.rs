//! One contract per host for the platform layer: cold-start argv on every
//! host, a refused later window is an error or a loud line, one text-scale
//! range, the primary selection named on every host, a typed identity error,
//! and window rustdoc that says what the code does.

const APP_RS: &str = include_str!("../../src/app.rs");
const WINDOW_RS: &str = include_str!("../../src/window.rs");
const CLIPBOARD_RS: &str = include_str!("../../src/clipboard.rs");
const LINUX_APPEARANCE_RS: &str = include_str!("../../src/linux/appearance.rs");

fn fn_body<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let body = &source[start..];
    let end = body.find("\n}\n").map_or(body.len(), |e| e + 2);
    &body[..end]
}

/// The line before `needle` in `body`, trimmed.
fn line_before<'a>(body: &'a str, needle: &str) -> &'a str {
    let at = body
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} not found"));
    body[..at].trim_end().lines().last().unwrap_or("").trim()
}

// c3-macos-cold-argv
#[test]
fn every_host_scans_its_cold_start_argv() {
    for name in [
        "pub fn run_app<A: App>",
        "pub fn run_app_pumped_with_hook<A: App>",
    ] {
        let body = fn_body(APP_RS, name);
        let call = "crate::launch_routes::push_launch_args(std::env::args_os());";
        let gate = line_before(body, call);
        assert!(
            !gate.starts_with("#[cfg("),
            "{name} scans the cold-start argv only on some hosts (`{gate}`): \
             `my-app notes://x` from a terminal delivers nothing on the others"
        );
    }
}

// c3-later-window-failure-loud
#[cfg(feature = "__test-support")]
#[test]
fn a_later_window_with_invalid_chrome_is_refused_synchronously() {
    use openapp_platform::{PlatformError, WindowChrome, WindowConfig, WindowHandle};
    let _guard = openapp_platform::window::install_production_dispatcher_for_test_support();
    let config = WindowConfig::default().chrome(WindowChrome::custom(f32::NAN));
    let result = WindowHandle::open(config);
    assert!(
        matches!(result, Err(PlatformError::InvalidChrome { .. })),
        "WindowHandle::open accepted a window whose creation will fail: {result:?}"
    );
    assert!(
        openapp_platform::window::drain_deferred_queue_for_test_support().is_empty(),
        "a refused window must not be queued"
    );
}

#[test]
fn a_failed_deferred_open_is_loud_and_retires_the_window() {
    let drain = fn_body(APP_RS, "fn drain_pending_windows(");
    let err_arm = &drain[drain.find("Err(e) =>").expect("drain error arm")..];
    assert!(
        err_arm.contains("crate::window::retire_failed_open(id, &e)"),
        "a later window whose OS creation fails is only a log::error! line"
    );
    let retire = fn_body(WINDOW_RS, "pub(crate) fn retire_failed_open(");
    assert!(
        retire.contains("eprintln!") && retire.contains("openapp_trace::event!"),
        "the failed open writes no debug stderr line and no trace event"
    );
}

// c3-linux-text-scale-sanitizer
#[test]
fn linux_text_scale_uses_the_shared_sanitizer() {
    let body = fn_body(LINUX_APPEARANCE_RS, "pub fn snapshot_from_settings(");
    assert!(
        body.contains("crate::accessibility::sanitize_text_scale(") && !body.contains(".clamp("),
        "the Linux snapshot clamps the text scale to its own range instead of \
         the one every other host uses"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_gnome_text_scale_of_four_survives() {
    use openapp_platform::linux::appearance::{snapshot_from_settings, SessionKind, Settings};
    let settings = Settings {
        text_scale: Some(4.0),
        ..Settings::default()
    };
    assert_eq!(
        snapshot_from_settings(&settings, SessionKind::Wayland).text_scale,
        4.0
    );
}

// c3-clipboard-primary-every-host
#[test]
fn the_primary_selection_is_named_on_every_host() {
    for signature in ["pub fn set_primary_text(", "pub fn get_primary_text("] {
        let gate = line_before(CLIPBOARD_RS, signature);
        assert!(
            !gate.starts_with("#[cfg(target_os"),
            "Clipboard::{signature}..) exists only on some hosts (`{gate}`)"
        );
    }
}

// c3-identity-error-variant
#[test]
fn a_malformed_app_id_is_not_a_window_creation_failure() {
    use openapp_platform::identity::{validate_app_id, validate_aumid};
    use openapp_platform::PlatformError;
    for (input, result) in [("a/b", validate_app_id("a/b")), ("", validate_aumid(""))] {
        assert!(result.is_err(), "{input:?} must be refused");
        assert!(
            !matches!(result, Err(PlatformError::WindowCreation { .. })),
            "a malformed identity {input:?} is reported as a window-creation failure: {result:?}"
        );
    }
}

// c3-window-rustdoc
#[test]
fn window_rustdoc_says_what_the_code_does() {
    let transparent = &WINDOW_RS[..WINDOW_RS.find("pub transparent: bool,").expect("field")];
    let doc = &transparent[transparent
        .rfind("pub decorations: bool,")
        .expect("prior field")..];
    assert!(
        !doc.contains("Implies"),
        "WindowConfig::transparent claims it implies WindowChrome::None; the chrome is unchanged"
    );
    let lexed = openapp_test_source::walk::lex(WINDOW_RS).expect("source-presence input must lex");
    for token in ["api-deref-removal", "api-frame-key", "ARCHITECTURE.md"] {
        assert!(
            !lexed.comments().any(|comment| {
                comment.kind == openapp_test_source::walk::CommentKind::OuterDoc
                    && comment.text.contains(token)
            }),
            "window.rs public rustdoc names internal vocabulary `{token}`"
        );
    }
}

#[cfg(feature = "__test-support")]
#[test]
fn a_retired_failed_open_reports_the_window_closed() {
    use openapp_platform::{window_closed, PlatformError, WindowId};
    use std::cell::RefCell;
    use std::rc::Rc;
    let id = WindowId::from_raw(std::num::NonZeroU64::new(8_613).unwrap());
    let closed = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&closed);
    let _sub = window_closed().subscribe(move |id| sink.borrow_mut().push(*id));
    openapp_platform::window::retire_failed_open_for_test_support(
        id,
        &PlatformError::WindowCreation {
            backend: "winit",
            message: "forced".into(),
        },
    );
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        *closed.borrow(),
        [id],
        "the failed window is reported closed"
    );
    assert!(openapp_platform::__private::window_handle(id).is_none());
}

#[test]
fn identity_refusals_are_typed() {
    use openapp_platform::identity::{validate_app_id, validate_aumid, IdentityKind};
    use openapp_platform::PlatformError;
    assert!(matches!(
        validate_app_id("a/b"),
        Err(PlatformError::InvalidIdentity {
            kind: IdentityKind::AppId,
            ..
        })
    ));
    assert!(matches!(
        validate_app_id(""),
        Err(PlatformError::InvalidIdentity {
            kind: IdentityKind::AppId,
            ..
        })
    ));
    assert!(matches!(
        validate_aumid(""),
        Err(PlatformError::InvalidIdentity {
            kind: IdentityKind::Aumid,
            ..
        })
    ));
    assert!(validate_app_id("com.example.Notes").is_ok());
}

#[test]
fn a_host_without_a_primary_selection_says_so() {
    use openapp_platform::{Clipboard, PlatformError};
    if cfg!(target_os = "linux") {
        // Linux has a primary selection; the refusal is the other hosts'.
        return;
    }
    assert!(matches!(
        Clipboard::set_primary_text("x"),
        Err(PlatformError::Unsupported {
            capability: "primary-selection",
            ..
        })
    ));
    assert_eq!(Clipboard::get_primary_text(), None);
}

// d4-splash-at-startup (platform half): a window the app opens while its main
// window is configured (the startup splash) is created before the main window,
// not at the next `about_to_wait` after it.
#[test]
fn windows_opened_while_the_main_window_is_configured_are_created_first() {
    let resumed = fn_body(
        APP_RS,
        "fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {",
    );
    let at = |needle: &str| {
        resumed
            .find(needle)
            .unwrap_or_else(|| panic!("resumed no longer contains `{needle}`"))
    };
    let configure = at("self.app.configure_window(primary, &mut config);");
    let drain = at("self.drain_pending_windows(event_loop);");
    let create = at("self.create_window(event_loop, config)");
    assert!(
        configure < drain && drain < create,
        "resumed creates the main window before the windows its configuration opened \
         (configure {configure}, drain {drain}, create {create}): a startup splash \
         appears after the window it is meant to precede"
    );
}
