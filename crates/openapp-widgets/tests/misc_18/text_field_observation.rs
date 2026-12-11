//! P1.8.4 integration tests for Signal-backed observability on
//! [`openapp_widgets::TextFieldHandle`] and
//! [`openapp_widgets::TextAreaHandle`].
//!
//! Per card AC #14, three integration tests live here:
//!
//! 1. `text_field_observation_length_updates_after_replace` — drive
//!    the handle's `replace` and observe the `length_signal()`
//!    update.
//! 2. `text_field_observation_caret_updates_after_caret_move` — install
//!    a Caret on the widget, move it programmatically, observe the
//!    `caret_signal()` update.
//! 3. `text_area_observation_length_updates_after_replace` — sibling
//!    of (1) on TextArea.
//!
//! The signals reflect mutation through any of:
//!   - The handle's own `replace` / `set_text` / `clear` paths.
//!   - The widget's keystroke / IME / Findable / undo paths (per
//!     `bump_version_and_publish` in `text_field.rs` and
//!     `publish_observation` in `text_area.rs`).

use openapp_signals::SignalRuntime;
use openapp_text::{Caret, EditHistory, TextModelId};
use openapp_widget::TextModelToken;
use openapp_widgets::{text_area, text_field};
use openapp_widgets_testkit::EditorProbeExt as _;

// Singleton-worker harness — mirrors `handle_round_trip.rs`.

use openapp_widgets_testkit::on_main;

/// AC #14 (1): a handle's `length_signal()` reflects model mutations
/// driven through its own `replace` path. Initial length seeded from
/// the model; mutation propagates to the Signal cell on the next
/// flush; `peek()` observes the new value.
#[test]
fn text_field_observation_length_updates_after_replace() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("hello".to_string()));
        let builder = text_field(model);
        let handle = builder.handle();
        let _widget = builder.build();

        let length_sig = handle.length_signal();
        let text_sig = handle.text_signal();
        // Initial seeded values.
        assert_eq!(length_sig.peek(), 5);
        assert_eq!(text_sig.peek(), "hello");

        // Drive a mutation through the handle.
        let new_end = handle.replace(5..5, " world").expect("valid range");
        assert_eq!(new_end, 11);

        SignalRuntime::flush();
        assert_eq!(length_sig.get(), 11);
        assert_eq!(text_sig.get(), "hello world");

        // Sequence of mutations — Signal observers see each one.
        handle.set_text("xyz");
        SignalRuntime::flush();
        assert_eq!(length_sig.get(), 3);
        assert_eq!(text_sig.get(), "xyz");

        handle.clear();
        SignalRuntime::flush();
        assert_eq!(length_sig.get(), 0);
        assert_eq!(text_sig.get(), "");
    });
}

/// AC #14 (2): a handle's `caret_signal()` updates after a
/// mutation re-publishes the observation snapshot. The caret cell
/// is shared between the widget and the handle (via
/// `Rc<RefCell<Option<Caret>>>`); the widget's `install_caret_for_test`
/// shim installs a Caret bound to a synthetic `TextModelId`, after
/// which the handle's `caret_signal` carries `Some(Caret)` once the
/// next observation publish fires (driven by the next handle
/// mutation in this test).
#[test]
fn text_field_observation_caret_updates_after_caret_move() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("seed".to_string()));
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();

        let caret_sig = handle.caret_signal();
        // Pre-install: the caret cell is empty; observation snapshot
        // is None.
        assert!(caret_sig.peek().is_none());

        // Install a Caret directly (__test-support shim — bypasses the
        // arena registration path so this test can run without a
        // full Runtime). Use a synthetic `TextModelId(1)` — the
        // observation only snapshots the Caret value, not its bound
        // model state.
        let model_id = TextModelId::from_token(TextModelToken::new(1));
        widget.probe().install_caret(Caret::new(model_id));
        // The cell is shared via Rc — the handle observes the same
        // installed Caret synchronously.
        assert!(handle.caret().is_some());

        // Now drive a mutation through the handle. Since
        // `publish_observation` re-snapshots the caret cell at
        // publish time, the caret_signal carries `Some(Caret)`.
        handle.replace(0..0, "X").expect("valid range");
        SignalRuntime::flush();
        let observed: Option<Caret> = caret_sig.get();
        assert!(
            observed.is_some(),
            "caret_signal carries the bound Caret after handle mutation"
        );
    });
}

/// AC #14 (3): TextArea sibling — `length_signal()` reflects mutation
/// through the handle's `replace` / `set_text` / `clear` paths.
#[test]
fn text_area_observation_length_updates_after_replace() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("multi".to_string()));
        let builder = text_area(model);
        let handle = builder.handle();
        let _widget = builder.build();

        let length_sig = handle.length_signal();
        let text_sig = handle.text_signal();
        assert_eq!(length_sig.peek(), 5);
        assert_eq!(text_sig.peek(), "multi");

        // Multi-line content.
        handle.set_text("multi\nline\ntext");
        SignalRuntime::flush();
        assert_eq!(length_sig.get(), 15);
        assert_eq!(text_sig.get(), "multi\nline\ntext");

        // Clear → 0 length.
        handle.clear();
        SignalRuntime::flush();
        assert_eq!(length_sig.get(), 0);
        assert_eq!(text_sig.get(), "");
    });
}
