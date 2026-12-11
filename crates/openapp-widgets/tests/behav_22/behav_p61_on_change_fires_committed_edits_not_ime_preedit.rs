//! BEHAVIORAL witness for phase6.1 p61-02 — the `TextField` / `TextArea`
//! `text_signal()` is written on each COMMITTED edit (the text actually
//! changed), NOT on a caret-only move / same-text set / cancelled IME
//! pre-edit.
//!
//! Authored at EXECUTION (the source-presence sibling
//! `spec_red_p61_textfield_textarea_on_change_api.rs` pinned the API
//! surface while it was absent; this file — which previously carried a
//! greenfield source-presence body — now carries the band-aid-immune
//! behavioral observable the card promised, because the API exists to
//! compile against).
//!
//! ## The band-aid-immune observable (DECISIONS §D-A2)
//!
//! The spy is a real captured-payload buffer
//! (`Rc<RefCell<Vec<String>>>`), NOT a return value / trace / count
//! proxy. Each `on_change` invocation pushes the committed plaintext it
//! was handed. The assertions read the captured `Vec` directly:
//!
//!   - **Fires on committed edits, in order.** Driving committed edits
//!     through the PRODUCTION event/commit path captures the committed
//!     text STATES in order (`["h", "he", "hel"]`).
//!   - **Does NOT fire on a caret-only move.** Driving the per-widget
//!     commit convergence point WITHOUT a model mutation (the way a
//!     production caret-only move publishes) leaves the spy unchanged —
//!     the fire-on-text-CHANGED guard. For TextArea this is REQUIRED and
//!     is exercised through the REAL production `ArrowDown` caret path
//!     (`text_area.rs:1353` calls `publish_observation`).
//!   - **Does NOT fire on a same-text set.** A committed edit that
//!     produces identical text pushes nothing (the guard).
//!   - **Does NOT fire on a cancelled IME pre-edit.** A pre-edit
//!     composition (`UiEvent::ImeComposition`) that is then reset/cancelled
//!     is IGNORED by the widget's `Widget::handle` (it never reaches
//!     the bump/publish site — IME composition mutates the bound model via
//!     the runtime registry adapter, not the widget body), so the spy
//!     stays empty across the composition. Bracketed by a real committed
//!     edit that DOES fire, so the clause is not vacuously green.
//!
//! ## AP#18 revert-replay (behavioral)
//!
//! Reverting ONLY the `on_change(&text)` invocation in
//! `bump_version_and_publish` (TextField) / `publish_observation`
//! (TextArea) — leaving the `pub fn on_change(...)` builders intact (so the
//! source-presence guards stay GREEN) — leaves the spy EMPTY on committed
//! edits, re-REDDING this file. Verified by a scratch revert+rerun at
//! execution. (The source-presence AP#18 leg: deleting the
//! `pub fn on_change(...)` builders re-REDs
//! `spec_red_p61_textfield_textarea_on_change_api.rs`.)
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or
//! weaken/invert the assertions. Registry:
//! `docs/build/phase6.1-AppPrimitives/INDEX.md`.

use openapp_platform::{Key, Modifiers, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{text_area, text_field, TextArea, TextField};

// ───────────────────────────────────────────────────────────────────────
// Singleton main-thread worker — the widget observation Signals are bound
// to the main-thread runtime, so every widget body call must run on ONE
// stable thread. Same pattern as `text_area_multi_cursor_edit.rs`.
// ───────────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// Drive an `Widget::handle` call against the widget with a freshly
/// constructed `EventCtx` — the PRODUCTION event-dispatch path (mirrors
/// `sa23_keyboard_shortcuts.rs::dispatch`, which is what
/// `Runtime::dispatch_event` synthesizes internally).
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// ═══════════════════════════════════════════════════════════════════════
// TextField — the trio.
// ═══════════════════════════════════════════════════════════════════════

/// p61-02 TextField #1 — fires on each committed edit, capturing the
/// committed text STATES in order. Driven via `append_for_test`
/// (`text_field.rs:append_for_test` → `bump_version_and_publish`, the
/// single non-IME committed-edit convergence point).
#[test]
fn text_field_on_change_fires_committed_edits_in_order() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        assert!(field.append_for_test("h"));
        openapp_signals::SignalRuntime::flush();
        assert!(field.append_for_test("e"));
        openapp_signals::SignalRuntime::flush();
        assert!(field.append_for_test("l"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            *spy.borrow(),
            vec!["h".to_string(), "he".to_string(), "hel".to_string()],
            "[p61-02] TextField::on_change must fire on each committed edit \
             with the fresh committed plaintext, in order. The spy captured \
             {:?}.",
            *spy.borrow()
        );
    });
}

/// p61-02 TextField #2 — a caret-only publish (the commit convergence
/// point reached WITHOUT a model mutation, the way a production caret-only
/// move publishes) and a same-text set push NOTHING. This is the
/// fire-on-text-CHANGED guard.
#[test]
fn text_field_on_change_suppresses_caret_only_and_same_text() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("seed")));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        // A caret-only publish: the fire site runs, but the text is
        // unchanged from the build-seed → the guard suppresses the fire.
        field.publish_observation_for_test();
        openapp_signals::SignalRuntime::flush();
        field.publish_observation_for_test();
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[p61-02] a caret-only publish (no text change) must NOT fire \
             on_change. The spy captured {:?}.",
            *spy.borrow()
        );

        // A committed edit that produces NEW text DOES fire.
        assert!(field.append_for_test("X"));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(*spy.borrow(), vec!["seedX".to_string()]);

        // Re-publishing without further mutation (same text "seedX") fires
        // nothing more — still exactly one capture.
        field.publish_observation_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["seedX".to_string()],
            "[p61-02] a same-text publish after a real edit must NOT fire \
             again (fire-on-text-CHANGED). The spy captured {:?}.",
            *spy.borrow()
        );
    });
}

/// p61-02 TextField #3 — a cancelled IME pre-edit fires NOTHING. The
/// pre-edit composition events are IGNORED by the widget's
/// `Widget::handle` (IME composition mutates the bound model via the
/// runtime registry adapter, never the widget body's bump site), so the
/// spy stays empty across the composition. Bracketed by a real committed
/// edit that DOES fire, so the clause is not vacuously green.
#[test]
fn text_field_on_change_ignores_cancelled_ime_preedit() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        // Pre-edit composition then a reset/cancel (empty pre-edit). Both
        // are IGNORED by the widget's event handler → no bump → no fire.
        let _ = dispatch(
            &field,
            &UiEvent::ImeComposition {
                preedit: "か".to_string(),
                cursor: Some((0, 3)),
            },
        );
        openapp_signals::SignalRuntime::flush();
        let _ = dispatch(
            &field,
            &UiEvent::ImeComposition {
                preedit: String::new(),
                cursor: None,
            },
        );
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[p61-02] a cancelled IME pre-edit must fire NOTHING. The spy \
             captured {:?}.",
            *spy.borrow()
        );

        // Non-vacuity: a real committed edit afterward DOES fire.
        assert!(field.append_for_test("a"));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["a".to_string()],
            "[p61-02] sanity: a real committed edit after the cancelled \
             pre-edit must still fire on_change."
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// TextArea — the mirror trio + the REQUIRED caret-move-no-fire.
// ═══════════════════════════════════════════════════════════════════════

/// p61-02 TextArea #1 — fires on each committed edit, in order. Driven
/// through the REAL production typing path (`UiEvent::TextInput` →
/// `Widget::handle` → `TextArea::handle_text_input` →
/// `publish_observation`).
#[test]
fn text_area_on_change_fires_committed_edits_in_order() {
    on_main(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();

        let _ = dispatch(&area, &{
            let __w606_input_0 = "h";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        let _ = dispatch(&area, &{
            let __w606_input_0 = "e";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        let _ = dispatch(&area, &{
            let __w606_input_0 = "l";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            *spy.borrow(),
            vec!["h".to_string(), "he".to_string(), "hel".to_string()],
            "[p61-02] TextArea::on_change must fire on each committed edit \
             with the fresh committed plaintext, in order. The spy captured \
             {:?}.",
            *spy.borrow()
        );
    });
}

/// p61-02 TextArea #2 (the LOAD-BEARING test of the REQUIRED guard) — a
/// PURE CARET MOVE does NOT fire. `TextArea::publish_observation` is also
/// called on caret-only paths; the production `ArrowDown` arm
/// (`text_area.rs:1353`) calls `publish_observation` WITHOUT a model
/// mutation. Without the text-changed guard this would spuriously fire
/// `on_change`; the guard suppresses it.
#[test]
fn text_area_on_change_caret_move_does_not_fire() {
    on_main(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from("seed")));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();

        // Real production caret-only path: ArrowDown → publish_observation
        // with no model mutation. Drive several to be sure.
        let _ = dispatch(&area, &{
            openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        let _ = dispatch(&area, &{
            openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        // A test-shim caret-only publish reaches the same fire site.
        area.publish_observation_for_test();
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[p61-02] a pure caret move (production ArrowDown → \
             publish_observation, no text change) must NOT fire on_change — \
             the REQUIRED text-changed guard. The spy captured {:?}.",
            *spy.borrow()
        );

        // A committed edit DOES fire (non-vacuity).
        let _ = dispatch(&area, &{
            let __w606_input_0 = "X";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["seedX".to_string()],
            "[p61-02] sanity: a real committed edit must fire after the \
             caret-only no-fires."
        );

        // A same-text re-publish fires nothing more.
        area.publish_observation_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["seedX".to_string()],
            "[p61-02] a same-text publish after a real edit must NOT fire \
             again."
        );
    });
}

/// p61-02 TextArea #3 — a cancelled IME pre-edit fires NOTHING (mirror of
/// the TextField clause; IME composition events are IGNORED by the
/// widget's `Widget::handle`). Bracketed by a real committed edit.
#[test]
fn text_area_on_change_ignores_cancelled_ime_preedit() {
    on_main(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
        // Owner ruling #1: observe the committed text through the widget's
        // `text_signal()` — the Signal IS the change channel.
        let committed = openapp_signals::derived({
            let view = builder.handle().text_signal();
            move || view.get().with(str::to_owned)
        });
        let (spy, _watch) = openapp_widgets_testkit::watch_changes(&committed);
        let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();

        let _ = dispatch(
            &area,
            &UiEvent::ImeComposition {
                preedit: "に".to_string(),
                cursor: Some((0, 3)),
            },
        );
        openapp_signals::SignalRuntime::flush();
        let _ = dispatch(
            &area,
            &UiEvent::ImeComposition {
                preedit: String::new(),
                cursor: None,
            },
        );
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[p61-02] a cancelled IME pre-edit must fire NOTHING on TextArea. \
             The spy captured {:?}.",
            *spy.borrow()
        );

        let _ = dispatch(&area, &{
            let __w606_input_0 = "a";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["a".to_string()],
            "[p61-02] sanity: a real committed edit after the cancelled \
             pre-edit must still fire on_change."
        );
    });
}
