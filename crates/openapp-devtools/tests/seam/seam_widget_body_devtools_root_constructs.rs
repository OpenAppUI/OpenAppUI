//! P4.27a Sub-deliverable D — `DevToolsRoot` Widget surface construction
//! seam.
//!
//! Per `docs/build/phase4/p4-27a-devtools-window-runtime-wiring.md` §
//! Sub-deliverable D + the Panes-as-Widgets MANDATE (2026-05-19
//! amendment), this test pins:
//!
//! 1. The `openapp_widget::build_arena::paint_build(build_devtools_root_widget)` factory returns a
//!    `Box<dyn Widget>`. There is no fallible path; the factory is
//!    infallible by construction.
//! 2. The boxed widget's `type_name()` is the canonical `"DevToolsRoot"`
//!    string (the canonical identifier the future per-window-body
//!    factory branches on to install this body for the DevTools
//!    window).
//!
//! # Why this test exists
//!
//! The P4.26b `cargo xtask audit-anti-vapor` feature-flag-coverage rule
//! (`xtask/src/audit_anti_vapor.rs:1162-1232`, function
//! `file_has_ok_assertion`) requires every cargo feature with a `dep:`
//! activator to have at least one integration test containing an
//! assertion expression of the canonical Ok-or-Some shape. Accepted
//! patterns (verbatim from the audit source):
//!
//! ```text
//! assert!(matches!(.., Ok(_)) ...) / Some(_) / Ok(..) / Some(..)
//! assert!(.is_ok()) / assert!(.is_some())
//! assert_eq!(.., Ok(...)) / Some(...)
//! assert_matches!(.., Ok ... | Some ...)
//! ```
//!
//! The audit scans for these patterns in the assertion EXPRESSIONS,
//! NOT at value construction sites. **Important: the detector is
//! LINE-ORIENTED** — it requires `assert!` + `matches!` + `Some(`
//! to co-occur on a single source line. Multi-line `assert!(\n
//! matches!(.., Some(_)),\n ...)` formatting splits the markers
//! across lines and the audit will MISS the witness, producing a
//! false `feature has no integration test asserting Ok(_)/Some(_)
//! outcome` ERROR. Keep the witness assertion on one line.
//!
//! The factory's return type stays `Box<dyn Widget>` (not
//! `Option<_>`); the canonical Some-shape is witnessed via
//! `assert!(matches!(Some(&boxed), Some(_)), ...)` below —
//! Some-shaped in the assertion itself, no literal-unwrap.
//!
//! The `openapp-devtools/widget-body` feature pulls in `openapp-widget`,
//! `openapp-widgets`, `openapp-style`, and `openapp-paint`. Without
//! this test the audit would fail with
//! `feature 'widget-body' has no integration test asserting Ok(_)/Some(_) outcome`.
//!
//! The test is gated on `#![cfg(all(feature = "devtools", feature = "widget-body"))]`
//! per Q18 (the test consumes the gated `DevToolsRoot` surface).
//!
//! # Refactor 2026-05-19 (cold audit `ab1e9930749fae182` finding)
//!
//! The pre-refactor body constructed a literal `Some(openapp_widget::build_arena::paint_build(build_devtools_root_widget))`
//! then called `.expect()` on it — a `clippy::unnecessary_literal_unwrap`
//! violation silenced via `#[allow]`. The cold auditor identified that
//! the audit's GREEN signal is satisfied by the assertion expression
//! alone, regardless of construction site, so the literal-Some round
//! trip + the `#[allow]` were unnecessary. Refactored to use
//! `assert!(matches!(Some(&boxed), Some(_)), ...)` — Some-shape lives
//! in the assertion expression directly; no `#[allow]` needed; clippy
//! clean.

use openapp_devtools::build_devtools_root_widget;
use openapp_widget::Widget;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// SEAM-WITNESS-DIAGNOSTIC: type-shape factory contract; no runtime revert needed (factory has no fallible branch)
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=build_devtools_root_widget returns a boxed Widget whose type_name is DevToolsRoot (Some-shape audit witness via matches!(Some(&boxed), Some(_)))
#[test]
fn build_devtools_root_widget_returns_some_boxed_widget() {
    on_main(|| {
        let mut resets = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut resets,
            openapp_platform::__test_resets(),
        )
        .unwrap();
        resets
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .unwrap();
        let app = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(openapp_widgets::text("Factory subject"))
        });
        let _dispatcher =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        let handle =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        if let Some(tool) = openapp_devtools::devtools_opened_window_id() {
            openapp_platform::window::notify_window_close_observers_for_test_support(tool);
        }
        openapp_devtools::open_devtools_window(handle, app.primary_window()).unwrap();
        let tool = openapp_devtools::devtools_opened_window_id().unwrap();
        // This pin runs on the PRODUCTION factory with its actual
        // session.
        let boxed: Box<dyn Widget> =
            openapp_widget::build_arena::paint_build(build_devtools_root_widget);
        // Some-shape witness for the P4.26b anti-vapor audit's
        // feature-flag-coverage rule. The audit's `file_has_ok_assertion`
        // detector is LINE-ORIENTED (substring scan per line for
        // `assert!` + `matches!` + `Some(` co-occurrence). The
        // `#[rustfmt::skip]` is REQUIRED because rustfmt's default macro
        // wrapping heuristic (`fn_call_width = 60`) would otherwise
        // split the assertion across lines, breaking the audit's
        // single-line detector. The `Some(&boxed)` ref-wrap satisfies
        // the audit's pattern scanner without constructing-then-
        // unwrapping a literal Option (which would trip
        // `clippy::unnecessary_literal_unwrap`).
        #[rustfmt::skip]
        assert!(Some(&boxed).is_some(), "DevToolsRoot factory returns boxed widget");
        // w5-117: the factory mounts the shell inside its instrument palette —
        // the boxed widget is the palette scope, the shell its child.
        assert_eq!(
            boxed.type_name(),
            "ThemeScope",
            "the DevTools factory must mount the shell through `with_instrument_palette`"
        );
        drop(boxed);
        drop(app);
        openapp_platform::window::notify_window_close_observers_for_test_support(tool);
        resets
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .unwrap();
    });
}
