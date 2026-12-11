//! SA35 — boundary test: typing into a registered TextField mutates
//! the model.
//!
//! User retrospective (post-P1.8.3 manual smoke): "We need the buggy
//! behavior of 1.8.3 cleaned up. Each bug is a little crumb of
//! important info."
//!
//! # Latent bug (pre-P1.8.3-fix)
//!
//! Pre-refactor TextField's `pending_model: Option<Box<M>>` slot was
//! drained by `Widget::__register_text_model` at insertion time. The
//! keystroke handlers (`handle_text_input`, `Backspace`,
//! `do_cut/copy/paste`, `try_undo/redo_via_any`) all guarded their
//! mutation on `if let Some(model) = pending.as_mut()` — which after
//! registration was permanently `None`. **Production effect**:
//! typing into a TextField in the arena did nothing; the user's
//! visible content never changed.
//!
//! Phase 2 ship-gates passed because they exercised assertion-on-event-
//! count paths (e.g. `widget::paint >= 1`, `ime::compose ≥
//! IME_COMPOSITIONS`), not actual model mutation. The
//! `phase2_textfield_e2e` final-content checksum is unpinned (the test
//! emits the SHA but doesn't assert against a fixed value), so a SUT
//! that produces empty content goes undetected.
//!
//! # P1.8.3-fix
//!
//! The model now lives unconditionally in `Rc<RefCell<M>>`. Every
//! keystroke path mutates the shared model directly. The handle path
//! reads through the same shared Rc and thus observes the typing.
//!
//! # This test
//!
//! Per anti-pattern #9 (BINDING — STAFF_GUIDE): seam test for
//! TextInput keystroke → Widget::handle → model mutation →
//! handle.text() observation. Asserts the production behavior
//! end-to-end: focus a TextField, type "hello" through synthetic
//! events, assert the handle reads back "hello".
//!
//! Mirrors the user's manual-smoke flow that exposed the bug.

use std::num::NonZeroU64;

use openapp::*;
use openapp_widget::WidgetHandle;

// ───────────────────────────────────────────────────────────────────────
// Singleton-worker harness — same pattern as P2.5 / P2.6 / P2.8 /
// `tests/handle_round_trip.rs`. Routes every test body through a
// single dedicated thread so the `openapp-signals` per-process
// runtime's thread-affinity invariant is satisfied across parallel
// `cargo test` invocations.
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// **Load-bearing assertion.** Typing into a focused TextField mutates
/// the model. This is the canonical test the latent P1.8.3 bug would
/// have failed.
#[test]
fn typing_into_registered_textfield_mutates_model() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist immediately after WidgetApp::new");
            let root_id = openapp_geo::WidgetId::from_raw(
                NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
            );
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(root_id));
        }

        let events = vec![openapp_platform::input_recipe::TextInput {
            text: "hello".into(),
        }
        .build()];

        openapp_platform::run_synthetic::run_synthetic(
            app,
            WindowConfig::default().size(Size {
                width: 320.0,
                height: 200.0,
            }),
            events,
            5,
        )
        .expect("run_synthetic should not error");

        // The latent bug would have produced an empty handle.text() here.
        assert_eq!(
            handle.text(),
            "hello",
            "EXPECTED: typing 'hello' into a focused TextField after registration \
             mutates the model and the handle observes 'hello'. \
             ACTUAL: handle.text() = {:?}. \
             If this returns the empty string, the keystroke path is gated on \
             registration state (the pre-P1.8.3-fix latent bug) — typing post-\
             registration silently no-ops in production. P1.8.3-fix removes \
             that gate; the model lives unconditionally in Rc<RefCell<M>>.",
            handle.text()
        );
        assert_eq!(handle.length(), 5);
    });
}

/// Backspace keystroke deletes one grapheme BEFORE the caret from the
/// registered model.
///
/// C6 re-anchor: production `Backspace` is now caret-anchored (deletes the
/// grapheme BEFORE the caret, not the model's tail). A fresh field installs
/// its caret at position 0, so a bare Backspace on a preset "abc" model would
/// correctly be a no-op (nothing before the caret). We therefore TYPE "abc"
/// first (each TextInput advances the caret to the end via
/// `insert_at_caret`), leaving the caret at the end; the following Backspace
/// then deletes the trailing 'c' → "ab". This exercises the real C6
/// before-caret path with a meaningful caret position and still witnesses the
/// same contract: a Backspace keystroke deletes one grapheme from the model.
#[test]
fn backspace_after_registration_deletes_grapheme() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);
        let mut app = WidgetApp::new_once(body);

        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let root_id = openapp_geo::WidgetId::from_raw(
                NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
            );
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(root_id));
        }

        // Type "abc" (caret advances to the end), then Backspace deletes the
        // grapheme before the caret ('c').
        let events = vec![
            openapp_platform::input_recipe::TextInput { text: "abc".into() }.build(),
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        ];

        openapp_platform::run_synthetic::run_synthetic(
            app,
            WindowConfig::default().size(Size {
                width: 320.0,
                height: 200.0,
            }),
            events,
            5,
        )
        .expect("run_synthetic should not error");

        assert_eq!(
            handle.text(),
            "ab",
            "Backspace should delete the grapheme before the caret, leaving 'ab' from 'abc'"
        );
        assert_eq!(handle.length(), 2);
    });
}

/// Cmd+A select-all keystroke does not panic on a registered TextField.
#[test]
fn select_all_keystroke_after_registration_does_not_panic() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abc"));
        let builder = text_field(model);
        let _handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);
        let mut app = WidgetApp::new_once(body);

        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let root_id = openapp_geo::WidgetId::from_raw(
                NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
            );
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(root_id));
        }

        let events = vec![openapp_platform::input_recipe::KeyDown {
            key: Key::Character("a".into()),
            modifiers: Modifiers::NONE.with_cmd(true),
            repeat: false,
        }
        .build()];

        openapp_platform::run_synthetic::run_synthetic(
            app,
            WindowConfig::default().size(Size {
                width: 320.0,
                height: 200.0,
            }),
            events,
            5,
        )
        .expect("Cmd+A keystroke must not panic on a registered TextField");
    });
}

/// Multi-character typing across many keystrokes accumulates into the
/// model. Exercises the same code path as the latent bug at higher
/// volume — 100 distinct keystrokes.
#[test]
fn many_keystrokes_after_registration_accumulate_in_model() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);
        let mut app = WidgetApp::new_once(body);

        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let root_id = openapp_geo::WidgetId::from_raw(
                NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
            );
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(root_id));
        }

        let events: Vec<UiEvent> = (0..100)
            .map(|_| openapp_platform::input_recipe::TextInput { text: "x".into() }.build())
            .collect();

        openapp_platform::run_synthetic::run_synthetic(
            app,
            WindowConfig::default().size(Size {
                width: 320.0,
                height: 200.0,
            }),
            events,
            110,
        )
        .expect("run_synthetic should not error");

        assert_eq!(
            handle.length(),
            100,
            "100 keystrokes should produce 100-byte content"
        );
        assert_eq!(
            handle.text(),
            "x".repeat(100),
            "All 100 keystrokes accumulated; latent-bug regression would yield empty"
        );
    });
}

/// TextArea sibling boundary test. The TextArea TextInput keystroke
/// path (P1.8.3-fix) also mutates the shared model.
#[test]
fn typing_into_registered_textarea_mutates_model() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let _scope = SignalScope::new();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_area(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);
        let mut app = WidgetApp::new_once(body);

        {
            let runtime = app
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let root_id = openapp_geo::WidgetId::from_raw(
                NonZeroU64::new(1).expect("NonZeroU64::new(1) is non-zero"),
            );
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(root_id));
        }

        let events = vec![openapp_platform::input_recipe::TextInput {
            text: "world".into(),
        }
        .build()];

        openapp_platform::run_synthetic::run_synthetic(
            app,
            WindowConfig::default().size(Size {
                width: 320.0,
                height: 200.0,
            }),
            events,
            5,
        )
        .expect("run_synthetic should not error");

        assert_eq!(
            handle.text(),
            "world",
            "TextArea's TextInput keystroke must mutate the registered model"
        );
    });
}
