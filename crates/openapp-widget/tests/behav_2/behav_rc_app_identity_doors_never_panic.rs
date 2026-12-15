//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29), application    ║
//! ║  identity doors that PANIC on app input.                                 ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap (three sites, one class):
//!   * `WidgetApp::with_app_id` runs `validate_app_id(..).expect("invalid
//!     application id")` — an id the app read from its own config panics the
//!     builder chain, although `validate_app_id` already returns a `Result`.
//!   * `App::configure_window` (`crates/openapp-widget/src/app.rs`) does
//!     `assert_eq!` when a `WindowConfig::app_id` disagrees with the app's
//!     identity — a mismatch between two app-supplied strings aborts the
//!     process at window-open time, inside the event loop.
//!   * `openapp_platform_services::app_identity::replace` carries the same
//!     `expect` on a process-global.
//!
//! What this pins: none of the three doors unwinds on input; the app's
//! identity stays the one owner of both stores (a disagreeing window config
//! takes the app id — "the app owns the identity", the builder's own rustdoc);
//! and, per AP#15 source-presence, the two fallible doors publish `Result`
//! signatures instead of an `expect`.
//!
//! Greens when the identity doors are hardened (fix plan: "public API
//! panics"). DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_platform::{App, WindowConfig, WindowId};
use openapp_test_worker::on_main;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn inert_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(InertBody))
}

#[test]
fn with_app_id_never_panics_on_an_invalid_id() {
    on_main(|| {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = inert_app().with_app_id("not/a valid:id");
        }));
        assert!(
            outcome.is_ok(),
            "WidgetApp::with_app_id must refuse an invalid id without unwinding (RED at HEAD: `.expect(\"invalid application id\")`)"
        );
    });
}

#[test]
fn configure_window_never_panics_on_a_disagreeing_window_app_id_and_the_app_identity_wins() {
    on_main(|| {
        let app = inert_app()
            .with_app_id("com.openapp.rc-identity-a")
            .expect("a valid application id");
        let mut config = WindowConfig::default();
        config.app_id = Some("com.openapp.rc-identity-b".to_owned());
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            App::configure_window(&app, WindowId::MAIN, &mut config);
        }));
        assert!(
            outcome.is_ok(),
            "App::configure_window must not abort the event loop on a window/app identity mismatch (RED at HEAD: `assert_eq!`)"
        );
        assert_eq!(
            config.app_id.as_deref(),
            Some("com.openapp.rc-identity-a"),
            "the app owns the identity: a disagreeing window config takes the app id"
        );
    });
}

#[test]
fn app_identity_replace_never_panics_on_an_invalid_id() {
    let outcome = catch_unwind(|| {
        let _ =
            openapp_platform_services::app_identity::replace(Some(std::sync::Arc::from("bad id!")));
    });
    assert!(
        outcome.is_ok(),
        "app_identity::replace must refuse an invalid id without unwinding (RED at HEAD: `.expect(\"invalid application id\")`)"
    );
    assert!(
        openapp_platform_services::app_identity::current()
            .as_deref()
            .is_none_or(|id| id != "bad id!"),
        "a refused id is never installed"
    );
}

// ── AP#15 source-presence: the fallible doors publish `Result`, not `expect` ──

fn crate_source(rel: &str) -> String {
    let path = format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Collapse whitespace and blank every comment (through the house lexer,
/// `xtask::walk::lex`) so a doc-comment cannot false-green a signature assertion.
fn normalized(source: &str) -> String {
    let lexed = xtask::walk::lex(source).unwrap_or_else(|e| panic!("lex the crate source: {e}"));
    lexed
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn head_after(source: &str, needle: &str) -> String {
    let at = source
        .find(needle)
        .unwrap_or_else(|| panic!("precondition: {needle:?} exists"));
    source[at..].chars().take(needle.len() + 160).collect()
}

#[test]
fn identity_doors_publish_result_signatures_instead_of_expect() {
    let app = normalized(&crate_source("src/app.rs"));
    assert!(
        !app.contains(".expect(\"invalid application id\")"),
        "with_app_id must not `expect` on an app-supplied id (RED at HEAD)"
    );
    assert!(
        head_after(&app, "pub fn with_app_id(").contains("-> Result<Self,"),
        "with_app_id publishes `Result<Self, _>` (RED at HEAD: `-> Self`)"
    );
    let configure = app
        .split("fn configure_window(")
        .nth(1)
        .expect("precondition: App::configure_window exists")
        .split("fn create_window(")
        .next()
        .expect("precondition: create_window follows configure_window");
    assert!(
        !configure.contains("assert_eq!("),
        "configure_window must not assert on a window/app identity mismatch (RED at HEAD)"
    );

    let identity = normalized(&crate_source(
        "../openapp-platform-services/src/app_identity.rs",
    ));
    assert!(
        !identity.contains(".expect(\"invalid application id\")"),
        "app_identity::replace must not `expect` on its input (RED at HEAD)"
    );
    assert!(
        head_after(&identity, "pub fn replace(").contains("-> Result<"),
        "app_identity::replace publishes a `Result` (RED at HEAD)"
    );
}
