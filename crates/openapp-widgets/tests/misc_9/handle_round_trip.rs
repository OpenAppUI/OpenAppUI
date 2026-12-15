//! P1.8.3 / SA28 integration tests for the handle-via-builder
//! pattern.
//!
//! Per the card AC #15, three integration tests live here:
//!
//! 1. `handle_replace_in_event_handler_round_trips` — build a widget,
//!    obtain a handle, simulate a click handler that calls
//!    `handle.replace(0..0, "X")`, observe the widget's bound model
//!    state changed.
//! 2. `handle_clone_shares_underlying_model` — two `TextFieldHandle`
//!    clones (or `TextAreaHandle` clones) observe each other's
//!    mutations because both clones point at the same
//!    `Rc<RefCell<...>>`.
//! 3. `handle_outlives_widget_drop_returns_none_or_error` — verifies
//!    the cleanup semantic chosen for v0.1: works-with-stale-state.
//!    The handle continues to operate after the widget is dropped;
//!    `replace` / `set_text` / `clear` succeed but no longer drive
//!    a visible widget. `widget_id()` continues to return whatever
//!    value was bound at insertion time (or `None` if the widget
//!    was never inserted).

use openapp_text::EditHistory;
use openapp_widgets::{text_area, text_field};

// ───────────────────────────────────────────────────────────────────────
// Singleton-worker harness — same pattern as P2.5 / P2.6 / P2.8 tests.
// Routes every test body through a single dedicated thread so the
// `openapp-signals` per-process runtime's thread-affinity invariant is
// satisfied across parallel `cargo test` invocations.
// ───────────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// AC #15 (1) — programmatic mutation through the handle round-trips
/// to the widget's bound model. The simulated click handler calls
/// `handle.replace(0..0, "X")`; we verify the handle's `text()`
/// observes the prepended `X`.
#[test]
fn handle_replace_in_event_handler_round_trips() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("base".to_string()));
        let builder = text_field(model);
        let handle = builder.handle();
        let _widget = builder.build();

        // Simulate an `on_click` handler that captures `handle` and
        // mutates the bound model.
        let handle_for_click = handle.clone();
        let click_action = move || {
            let new_end = handle_for_click
                .replace(0..0, "X")
                .expect("0..0 is always valid");
            assert_eq!(new_end, 1);
        };
        click_action();

        // The handle's read-back observes the mutation.
        assert_eq!(handle.text(), "Xbase");
        assert_eq!(handle.length(), 5);
    });
}

/// AC #15 (2) — two handle clones share the same underlying model;
/// mutations through one clone are observable through the other.
#[test]
fn handle_clone_shares_underlying_model() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("seed".to_string()));
        let builder = text_field(model);
        let handle_a = builder.handle();
        let handle_b = handle_a.clone();
        let _widget = builder.build();

        handle_a.replace(0..4, "ZZZZ").expect("valid range");
        assert_eq!(handle_b.text(), "ZZZZ");

        handle_b.set_text("via b");
        assert_eq!(handle_a.text(), "via b");
        assert_eq!(handle_a.length(), 5);

        handle_b.clear();
        assert_eq!(handle_a.length(), 0);
    });
}

/// AC #15 (3) — works-with-stale-state cleanup semantic.
#[test]
fn handle_outlives_widget_drop_returns_none_or_error() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        handle.replace(0..0, "alive").expect("valid pre-drop");
        assert_eq!(handle.text(), "alive");

        drop(widget);

        // Continued mutation succeeds (works-with-stale-state).
        let new_end = handle
            .replace(0..5, "post-drop")
            .expect("Rc keeps model alive");
        assert_eq!(new_end, 9);
        assert_eq!(handle.text(), "post-drop");
        assert_eq!(handle.length(), 9);
        handle.clear();
        assert_eq!(handle.text(), "");

        // `widget_id()` returns whatever was bound at insertion time —
        // since this test never inserts the widget into an arena, the
        // id is `None`.
        assert!(handle.widget_id().is_none());

        // TextAreaHandle parity check: same surface, same
        // works-with-stale-state semantic.
        let area_model = EditHistory::new(openapp_text::GapBuffer::from("area"));
        let area_builder = text_area(area_model);
        let area_handle = area_builder.handle();
        let area_widget = area_builder.build();
        drop(area_widget);
        area_handle.set_text("post-drop area");
        assert_eq!(area_handle.text(), "post-drop area");
    });
}
