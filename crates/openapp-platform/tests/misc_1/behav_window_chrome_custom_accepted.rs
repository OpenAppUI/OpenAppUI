//! **`WindowChrome::Custom` opens a window: the creation pre-flight accepts it,
//! the OS draws no title bar over it, and the live window loop routes title-bar
//! presses through the chrome hit map.**
//!
//! Before the wiring every `Custom` window was refused at the one creation seam
//! (`validate_chrome` returned an error naming custom chrome a later feature),
//! and `effective_decorations` asked the OS for its own title bar. The
//! behavioural press witnesses live in `misc_3::behav_window_chrome_custom_routes_presses`
//! (headless harness); this module holds the parts that need no harness:
//!
//! - the pre-flight accepts every well-formed `Custom` chrome, and refuses a
//!   malformed one with a typed error instead of opening a broken window;
//! - `Default` and `None` keep their behaviour (guard);
//! - the winit window loop consults the chrome before it dispatches a press,
//!   and window creation hands the chrome to the live window (source presence:
//!   those bodies run only inside a real event loop);
//! - the rustdoc no longer calls custom chrome unsupported.

use openapp_platform::window::validate_chrome;
use openapp_platform::{Rect, WindowChrome, WindowConfig};

fn custom_configs() -> Vec<WindowConfig> {
    vec![
        WindowConfig::default().chrome(WindowChrome::custom(32.0)),
        WindowConfig::default().chrome(WindowChrome::custom(28.0).with_window_controls(false)),
        WindowConfig::default().chrome(
            WindowChrome::custom(40.0)
                .with_draggable_regions(vec![Rect::new(80.0, 0.0, 200.0, 40.0)]),
        ),
        WindowConfig::default()
            .resizable(false)
            .chrome(WindowChrome::custom(48.0)),
    ]
}

#[test]
fn custom_chrome_passes_the_window_creation_preflight() {
    for config in custom_configs() {
        let verdict = validate_chrome(&config);
        assert!(
            verdict.is_ok(),
            "a well-formed WindowChrome::Custom must open a window; the pre-flight refused {:?}: {verdict:?}",
            config.chrome
        );
    }
}

#[test]
fn custom_chrome_asks_the_os_for_no_title_bar() {
    for config in custom_configs() {
        assert!(
            !config.effective_decorations(),
            "WindowChrome::Custom draws its own title bar: the OS must not draw one ({:?})",
            config.chrome
        );
    }
}

/// Guard: the two shipped chrome policies keep their behaviour.
#[test]
fn default_and_none_chrome_are_unchanged() {
    let default = WindowConfig::default();
    assert!(validate_chrome(&default).is_ok());
    assert!(
        default.effective_decorations(),
        "Default chrome keeps the OS title bar"
    );
    assert!(
        !default.clone().decorations(false).effective_decorations(),
        "decorations(false) still opts out"
    );
    let none = WindowConfig::default().chrome(WindowChrome::None);
    assert!(validate_chrome(&none).is_ok());
    assert!(!none.effective_decorations(), "None chrome stays bare");
}

fn app_rs() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The source with its comments blanked (the one lexer), so a comment cannot
/// satisfy a check.
fn code_only(src: &str) -> String {
    openapp_test_source::walk::lex(src)
        .expect("src/app.rs lexes")
        .without_comments()
        .to_owned()
}

fn body_of<'a>(src: &'a str, signature: &str) -> &'a str {
    let start = src
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found in src/app.rs"));
    let rest = &src[start..];
    let open = rest.find('{').expect("a body");
    let mut depth = 0usize;
    for (i, ch) in rest[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &rest[..open + i + 1];
                }
            }
            _ => {}
        }
    }
    rest
}

#[test]
fn the_window_loop_routes_title_bar_presses_through_the_chrome() {
    let src = code_only(&app_rs());
    let window_event = body_of(&src, "fn window_event(");
    assert!(
        window_event.contains("chrome_press("),
        "the winit window loop must consult the window's chrome hit map before it dispatches a \
         press (`chrome_press(..)`), so a press on the custom title bar moves the window and a \
         press on a window control answers it"
    );
    let create = body_of(&src, "fn create_window_with_id(");
    assert!(
        create.contains("ChromeFrame::for_config("),
        "window creation must hand the config's chrome to the live window (`ChromeFrame::for_config`)"
    );
}

#[test]
fn rustdoc_no_longer_calls_custom_chrome_unsupported() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/window.rs");
    let src = std::fs::read_to_string(&path).expect("src/window.rs");
    for stale in [
        "v0.2 feature",
        "v0.1 returns",
        "lights up custom chrome",
        "unreachable on v0.1",
    ] {
        assert!(
            !src.contains(stale),
            "src/window.rs still says custom chrome is unsupported: {stale:?}"
        );
    }
}
