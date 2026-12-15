//! **Class R (reachability / wrapper-forwarding) — mechanical gate.**
//!
//! Instance: **G89** — `openapp::WidgetApp` does not forward
//! `openapp_widget::WidgetApp::last_resolved_cursor`
//! (inner override: `crates/openapp-widget/src/app.rs:2935`; the umbrella
//! forwarding block: `crates/openapp/src/widget_app.rs:1413`+ stops one method
//! short — the same failure mode as G80 / `ax_hits`, a *third* time).
//!
//! ## What this pins (the CLASS, not the one instance)
//!
//! The umbrella `openapp::WidgetApp` is a NEWTYPE that WRAPS (does not
//! re-export) `openapp_widget::WidgetApp`. Its `impl App` forwards a
//! HAND-WRITTEN list of trait methods to `self.inner`. Every time the inner
//! type overrides a new `App` method, the umbrella must add a matching forward,
//! or the platform `App` trait's DEFAULT silently shadows the real override —
//! and the failure is quiet (a no-op setter, a `0`, an empty `Vec`, a
//! `CursorIcon::Default`) that a test can be written around. This has already
//! bitten the consumer three times (G80's `ax_hits`, the three headless hooks,
//! and now `last_resolved_cursor`).
//!
//! This is the sweep test G80's brief explicitly asked for: *"a sweep test that
//! fails when a new `App` method is implemented on the inner type and not
//! forwarded."* It parses the two `impl App for WidgetApp` blocks mechanically
//! and asserts INNER-overridden ⊆ UMBRELLA-forwarded. There is no runtime
//! behaviour for "did a maintainer add a forward", so a completeness gate is
//! inherently a source-surface check — but it stays honest by parsing the
//! STRUCTURED method surface (not a hand-picked literal) and by allow-listing
//! only principled exceptions with a reason.
//!
//! ## RED / GREEN
//!
//! - **RED at base `428a7256c`:** `last_resolved_cursor` is overridden on the
//!   inner type but absent from the umbrella forwarding block.
//! - **GREEN** once the one missing forward lands beside the other three
//!   (G89 is being fixed in parallel — this witness is the mechanical guard
//!   that keeps the whole class closed, not just that one method).
//!
//! Source-scan lint (reads the real workspace tree via `CARGO_MANIFEST_DIR`);
//! deliberately distinct from the compile-time reachability witnesses in this
//! same family, which cannot see a *wrapper* forwarding gap (both types satisfy
//! the `App` trait — the gap is a wrong ANSWER, not an unresolved path).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

/// Inner-overridden `App` methods the umbrella intentionally does NOT forward.
/// Each entry needs a reason. Empty today: a wrapper's whole job is to forward
/// every override, so a non-empty allowlist is itself a smell.
const FORWARD_OMIT_ALLOWLIST: &[&str] = &[];

fn read(rel: &str) -> String {
    let manifest = env!("CARGO_MANIFEST_DIR"); // .../crates/openapp
    std::fs::read_to_string(format!("{manifest}/{rel}"))
        .unwrap_or_else(|e| panic!("cannot read {rel}: {e}"))
}

/// Extract the set of method names defined at the trait-impl indentation level
/// (exactly 4 leading spaces, `fn NAME`) inside the FIRST `impl App for
/// WidgetApp {` block. The block is delimited by rustfmt's column-0 closing
/// `}`; nested `fn`s inside method bodies are indented deeper and are excluded
/// by the 4-space gate.
fn impl_app_method_names(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let lines: Vec<&str> = src.lines().collect();

    // Locate the impl header.
    let mut i = match lines
        .iter()
        .position(|l| l.trim_start().starts_with("impl App for WidgetApp"))
    {
        Some(p) => p + 1,
        None => return out, // sanity assert below turns this into a loud failure
    };

    while i < lines.len() {
        let line = lines[i];
        // rustfmt closes the impl with a `}` in column 0.
        if line == "}" {
            break;
        }
        // A trait method: exactly 4 spaces of indent, then `fn NAME`.
        if let Some(rest) = line.strip_prefix("    fn ") {
            // Guard against 8-space nested fns: strip_prefix("    fn ") also
            // matches deeper indents' trailing "fn " only if the first 4 chars
            // were spaces AND the 5th onward is "fn " — but an 8-space nested fn
            // begins "        fn", whose 5th char is a space, not 'f'. So this
            // branch is 4-space-exact by construction.
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
        i += 1;
    }
    out
}

/// Every `App` method the INNER `openapp_widget::WidgetApp` overrides MUST be
/// forwarded by the UMBRELLA `openapp::WidgetApp` (allow-list with a reason).
///
/// RED at base: `last_resolved_cursor` (inner `app.rs:2935`) is missing from the
/// umbrella forwarding block (`widget_app.rs:1413`+) — the G89 gap. The message
/// lists every gap so the whole class is visible at once.
#[test]
fn every_inner_app_override_is_forwarded_by_the_umbrella() {
    let inner = impl_app_method_names(&read("../openapp-widget/src/app.rs"));
    let umbrella = impl_app_method_names(&read("src/widget_app.rs"));

    // Sanity: the parser actually found both surfaces (guards a silent parser
    // breakage that would false-GREEN the whole gate).
    assert!(
        inner.len() >= 15,
        "parser regressed — only {} methods found in the INNER `impl App for \
         WidgetApp` (openapp-widget/src/app.rs); expected >=15",
        inner.len()
    );
    assert!(
        umbrella.len() >= 15,
        "parser regressed — only {} methods found in the UMBRELLA `impl App for \
         WidgetApp` (openapp/src/widget_app.rs); expected >=15",
        umbrella.len()
    );

    let allow: BTreeSet<&str> = FORWARD_OMIT_ALLOWLIST.iter().copied().collect();

    // Every allowlisted name must still be a REAL inner override (a stale
    // allowlist entry is caught rather than masking a fresh gap).
    for a in &allow {
        assert!(
            inner.contains(*a),
            "allowlist entry `{a}` is no longer overridden by the inner \
             `openapp_widget::WidgetApp` — remove it from FORWARD_OMIT_ALLOWLIST",
        );
    }

    let missing: Vec<&String> = inner
        .iter()
        .filter(|m| !umbrella.contains(*m) && !allow.contains(m.as_str()))
        .collect();

    assert!(
        missing.is_empty(),
        "these `App` methods are overridden by the INNER \
         `openapp_widget::WidgetApp` but NOT forwarded by the UMBRELLA \
         `openapp::WidgetApp` newtype — the platform trait's DEFAULT silently \
         shadows each real override (the G80/G89 class). Add a forward beside \
         the others in `crates/openapp/src/widget_app.rs`, or allowlist with a \
         reason:\n  {}",
        missing
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

/// Pins the specific G89 instance by name, so the failure message points a
/// reader straight at the brief even before they read the diff above.
#[test]
fn g89_last_resolved_cursor_is_forwarded() {
    let umbrella = impl_app_method_names(&read("src/widget_app.rs"));
    assert!(
        umbrella.contains("last_resolved_cursor"),
        "G89: the umbrella `openapp::WidgetApp` does not forward \
         `last_resolved_cursor` to its inner (inner override at \
         openapp-widget/src/app.rs:2935). Without it `App`'s default returns \
         `CursorIcon::Default` for every umbrella app, and a headless \
         `last_resolved_cursor` witness silently reads the wrong shape."
    );
}

/// Exercise the public wrapper with native shaping and visible marked input:
/// a busy source refuses before policy; the next session query commits once.
#[cfg(feature = "skia")]
#[test]
fn umbrella_quit_prepares_native_input_before_policy_and_cancel_preserves_history() {
    openapp_test_worker::on_main(|| {
        use openapp_platform::{App, QuitDecision, QuitDriver, QuitPolicy, QuitReason, WindowId};
        use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
        use openapp_widget::Sizable;
        use std::{cell::Cell, rc::Rc};
        let mut raw = RichDocModel::new();
        raw.insert_text(DocCaret::start(), "body");
        let shared = SharedRichDocModel::new(raw);
        let area = openapp_widgets::rich_doc_area_shared(shared.clone()).fill();
        let handle = area.handle();
        let calls = Rc::new(Cell::new(0));
        let output = calls.clone();
        let source = shared.clone();
        let app = openapp::WidgetApp::new_once(move || openapp::WidgetApp::root(area)).quit_policy(
            QuitPolicy::Decide(Rc::new(move |reason| {
                assert_eq!(reason, QuitReason::SessionTermination);
                assert_eq!(source.borrow_untracked().full_text(), "待关闭body");
                output.set(output.get() + 1);
                QuitDecision::Allow
            })),
        );
        let mut driver = QuitDriver::new(app);
        let draw = |app: &mut openapp::WidgetApp, label: &str| {
            let info = skia_safe::ImageInfo::new_n32_premul((800, 600), None);
            let mut painter = openapp_paint::test_support::build_test_painter(
                skia_safe::surfaces::raster(&info, None, None).unwrap(),
            );
            app.draw(
                WindowId::MAIN,
                &mut painter,
                openapp_geo::Size {
                    width: 800.0,
                    height: 600.0,
                },
            );
            let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let png = surface
                .image_snapshot()
                .encode(None, skia_safe::EncodedImageFormat::PNG, None)
                .unwrap();
            let directory = openapp_env::dump_dir(label);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("frame.png"), png.as_bytes()).unwrap();
        };
        driver.with_app(|app| {
            draw(app, "g260-umbrella-original");
            app.inner_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::UiEvent::ImeComposition {
                    preedit: "待关闭".into(),
                    cursor: None,
                },
            );
            draw(app, "g260-umbrella-marked");
            assert!(
                !App::quit_input_is_settled(app),
                "readiness must forward, not inherit true"
            );
        });
        let revision = shared.revision();
        let history = handle.history_checkpoint();
        {
            let _reader = shared.borrow_untracked();
            assert!(!driver.session_query());
        }
        assert_eq!(calls.get(), 0);
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.history_checkpoint(), history);
        assert!(driver.session_query());
        assert!(driver.session_query());
        assert_eq!(calls.get(), 1);
        driver.session_end(false);
        driver.with_app(|app| {
            assert!(App::quit_input_is_settled(app));
            assert_eq!(app.inner().runtime_count(), 1);
        });
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "body");
        assert!(handle.redo());
        assert_eq!(shared.borrow_untracked().full_text(), "待关闭body");
        drop(driver.into_app());
    });
}
