//! Real-input-path seam #11 (ARCH §3.10 row 12) — typing into clicked
//! field.
//!
//! **Producer:** the post-`event_translate::translate(...)` shape from
//! `crates/openapp-platform/src/event_translate.rs:263-279, 304-321` —
//! a `UiEvent::MouseDown { Left }` followed by a `UiEvent::MouseUp` and
//! sequential `UiEvent::TextInput { text }` events (the canonical
//! winit-shape produced by a real keystroke after layout translation).
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] (entered
//! via [`openapp_widget::WidgetApp::on_event`]) → the TextField's
//! `Widget::handle` MouseDown arm → P1.9.1's
//! `EventCtx::request_focus` (or the runtime auto-focus fallback) →
//! end-of-dispatch focus application → subsequent `TextInput` resolves
//! to the now-focused TextField via `self.focus.focused()` → model
//! mutation.
//!
//! **Post-condition observable:** `TextFieldHandle::text()` reads
//! `"hi"` after a click + KeyDown/TextInput pair sequence.
//!
//! # The defect this seam guards against (SA45 / Class E #8)
//!
//! Pre-P1.9.1 main shipped a TextField MouseDown arm that swallowed the
//! event with `EventResult::Handled` without setting focus. Every
//! `TextInput` resolved to empty `target_path` and was silently
//! dropped. The Phase 1.8 ship-gates (`tests/sa35_typing_works_post_
//! registration.rs`, `tests/phase2_textfield_e2e.rs`) all called
//! the focus controller programmatically before sending
//! keystrokes — bypassing the click→focus seam. P1.8.7's seam catalog
//! (8 seams) covered intra-runtime boundaries; the platform→runtime
//! seam where this defect lived had ZERO coverage. SA44 frames this as
//! staff-engineering failure (incomplete catalog), not maker failure.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! This test starts from a clean `WidgetApp` + body and drives ONLY
//! synthesized post-translate `UiEvent`s. There is no
//! programmatic focus-controller call, no
//! controller-state pre-set, no model pre-mutation pre-test
//! mutation. The verifier greps `seam_input_*.rs` for these patterns
//! and confirms zero matches.
//!
//! # Mutation-resistance witness (P1.9.4 card AC #11 Mutation A)
//!
//! Reverting P1.9.1's `EventCtx::request_focus` + runtime auto-focus
//! fallback turns this test RED — the model stays empty because focus
//! is never set, so the TextInput's target_path is empty and the event
//! is silently dropped. Restoring P1.9.1 turns it GREEN.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, EventResult, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton-worker harness ────────────────────────────────────────
//
// Mirrors `tests/seam_input_click_to_type.rs` (P1.9.1's boundary test)
// + every other openapp-widget integration test that touches the
// signal runtime. The `openapp_signals` per-process runtime is
// thread-affinity-bound; routing every test body through one
// dedicated worker thread prevents `assert_main_thread` from firing
// when `cargo test` parallelizes.

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────
//
// The boundary test does not inspect rendered pixels; `WidgetApp::draw`
// is invoked only to populate the per-window `WidgetBounds` sidecar so
// subsequent `dispatch_event` hit-tests can resolve a `target_path`.
// Mirrors the `MockPainter` in `tests/seam_input_click_to_type.rs`.

use openapp_paint::test_support::mock::MockPainter;
/// Compute the centroid of a widget's post-layout bounds via the
/// Q18-gated `bounds_for_test_support` accessor (P1.8.7 SA40 binding).
/// The MouseDown is synthesized at this point, so the runtime's
/// hit-test resolves the target leaf via the same code path winit
/// would have driven.
fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// **Real-input-path seam #11 (ARCH §3.10 row 12).** Click on a
/// TextField, then drive sequential post-translate `KeyDown` +
/// `TextInput` pairs (the shape `event_translate::translate(...)` emits
/// for real keystrokes per `event_translate.rs:304-321`). The model
/// contains the typed text.
///
/// The chain depends on EVERY layer: `widget_id_sink` populating the
/// id cell, `widget_handle()` returning Some, `request_focus` recording
/// the id in `focus_request`, runtime applying the request OR the
/// auto-focus fallback firing on left-click MouseDown, the focus
/// controller routing the next non-spatial event, the TextField's
/// `handle_text_input` mutating the bound model.
#[test]
fn seam_input_typing_into_clicked_field_mutates_model() {
    on_main(|| {
        // openapp_text registry factory is required by the TextField's
        // `__register_text_model` hook for caret + IME plumbing. The
        // P1.9.1 boundary test installs the same factory; the seam
        // tests follow that precedent.
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        // Pre-condition: focus is None before any click.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist immediately after WidgetApp::new");
            assert!(
                runtime.focus().focused().is_none(),
                "PRE: focus must be None before any click — production \
                 click→focus seam is the contract under test."
            );
        }

        // Warmup paint to populate layout bounds. Without it, the
        // `WidgetBounds` sidecar is empty and the next dispatch's
        // hit-test produces an empty path (no auto-focus would fire).
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Resolve the TextField's WidgetId via the public handle (the
        // `widget_id_cell` is populated by `__bind_widget_id` during
        // arena insertion). Seam tests must NOT hardcode raw ids.
        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        // ── Synthesize the post-translate winit shape: MouseDown +
        //    MouseUp at the field's centroid, NO programmatic focus
        //    call. This is the only way focus can become Some. ────
        let click_pos = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // ── Drive typing as winit's translate() emits it per
        //    event_translate.rs:304-321 — for printable characters,
        //    every keystroke produces a `TextInput { text }` event
        //    (KeyDown is a separate enrichment for shortcut handling).
        //    Real keystrokes commonly emit both; we send both so the
        //    test exercises the full TextInput dispatch path AND any
        //    KeyDown handling.
        for ch in ['h', 'i'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }

        // Drive a paint pass so any post-event signal flush completes
        // before the read-back assertion. (handle.text() reads through
        // `Rc<RefCell<M>>`, so a flush is not strictly necessary; we
        // paint for parity with the existing P1.9.1 boundary test.)
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text(),
            "hi",
            "Real-input-path seam #11 (ARCH §3.10 row 12): post-MouseDown \
             auto-focus must route subsequent TextInput to the clicked \
             TextField's model. Pre-P1.9.1 main: model stays empty \
             because focus is None. Got {:?}.",
            handle.text()
        );
        assert_eq!(handle.length(), 2);

        // SA49 strengthening — the production
        // `__register_text_model` hook MUST allocate the bound
        // [`Caret`]. Pre-SA49 main: this assertion fails (the slot
        // stays `None` post-registration; only the test shim
        // `install_caret_for_test` ever populated it). The handle's
        // `caret()` accessor reads through the same `Rc<RefCell<...>>`
        // the widget body writes, so production registration is
        // observable here.
        let caret = handle.caret();
        assert!(
            caret.is_some(),
            "SA49 BINDING — TextFieldHandle::caret() must be Some(_) \
             after the widget has been inserted into the runtime's \
             arena (production register_text_model allocates the \
             Caret). Pre-SA49 main: stays None and paint silently \
             short-circuits."
        );

        // SA49 NOTE — caret-position-advance after `handle_text_input`
        // is INTENTIONALLY NOT asserted here. SA49 lands the caret
        // *install* on the production registration path; the keystroke
        // handler's `caret.set_position(...)` wiring is a separate
        // defect (the v0.1 `handle_text_input` body at
        // `text_field.rs::handle_text_input` mutates the model but
        // does NOT advance the caret). That defect is tracked
        // separately in the SA49 ledger as a follow-up surface. The
        // load-bearing post-condition for this test is that the model
        // contains `"hi"` (above) — proving the click→focus→type
        // chain reaches the model. The caret-presence assertion
        // closes the SA49 BINDING that the install path is wired
        // through to widget insertion.
    });
}

/// Compile-time check on the EventResult import (silences unused-
/// import warnings under feature combos that strip part of the test
/// harness).
#[allow(dead_code)]
fn _suppress_unused_imports() -> EventResult {
    EventResult::Ignored
}
