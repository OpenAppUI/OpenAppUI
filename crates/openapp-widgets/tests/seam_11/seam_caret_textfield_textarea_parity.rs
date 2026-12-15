//! P1.10.13 L15 seam — TextField ↔ TextArea caret parity under
//! identical event sequence.
//!
//! **Producer:** the same `UiEvent` sequence applied to both a
//! TextField and a TextArea in parallel.
//!
//! **Consumer:** the caret state of each widget after dispatch.
//!
//! # The caret-state-transition this test pins
//!
//! TextField and TextArea share most of their caret-handling logic
//! (both delegate to `Caret` from `openapp-text`, both call
//! `caret.set_position(...)` post-keystroke per SA57). L15 catches
//! silent divergence where the two widget types drift apart — e.g.,
//! TextField advances by chars but TextArea by graphemes; or one
//! adds a bump_visible that the other doesn't.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a refactor to TextField (e.g., adding a new
//! "smart auto-complete advance" feature) that doesn't mirror in
//! TextArea silently introduces UI divergence. Users would see
//! caret-position behavior differ between widget kinds for identical
//! keystroke sequences.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `caret.set_position(new_pos)` call in EITHER
//! TextField::handle_text_input OR TextArea::handle_text_input
//! produces a parity-mismatch: the modified widget's caret stays at
//! 0 while the other advances. The test asserts equality so the
//! divergence surfaces.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

use openapp_widgets_testkit::on_main;

use openapp_paint::test_support::mock::MockPainter;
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

/// Drive a sequence of keystrokes through a WidgetApp + widget; return
/// the final caret position.
///
/// **Phase 3.1 D1 BINDING.** Returns `usize` (the test's internal
/// units), extracting `.0` from the final `CaretPos`. Both
/// TextField + TextArea variants return the SAME `usize` value for
/// the parity check.
fn drive_textfield_sequence(events: &[UiEvent]) -> usize {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_field(model);
    let handle = builder.handle();
    let widget = builder.build();
    let body = || WidgetApp::root(widget);

    let mut app = WidgetApp::new_once(body);
    let viewport = Size {
        width: 320.0,
        height: 80.0,
    };
    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);

    let field_id = handle.widget_id().expect("widget_id");
    // Click to focus.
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

    for event in events {
        let _ = app.on_event(WindowId::MAIN, event);
    }
    app.draw(WindowId::MAIN, &mut painter, viewport);

    handle.caret().expect("caret installed").position_value().0
}

fn drive_textarea_sequence(events: &[UiEvent]) -> usize {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_area(model);
    let handle = builder.handle();
    let widget = builder.build();
    let body = || WidgetApp::root(widget);

    let mut app = WidgetApp::new_once(body);
    let viewport = Size {
        width: 320.0,
        height: 200.0,
    };
    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);

    let area_id = handle.widget_id().expect("widget_id");
    let click_pos = widget_centroid(&mut app, area_id);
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

    for event in events {
        let _ = app.on_event(WindowId::MAIN, event);
    }
    app.draw(WindowId::MAIN, &mut painter, viewport);

    handle.caret().expect("caret installed").position_value().0
}

/// Build an event sequence: type "abc" then press Backspace.
fn build_typing_then_backspace_sequence() -> Vec<UiEvent> {
    let mut events: Vec<UiEvent> = Vec::new();
    for ch in ['a', 'b', 'c'] {
        events.push(
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        events.push(
            openapp_platform::input_recipe::TextInput {
                text: ch.to_string(),
            }
            .build(),
        );
    }
    events.push(
        openapp_platform::input_recipe::KeyDown {
            key: Key::Backspace,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    events
}

/// **L15 — TextField ↔ TextArea caret parity under identical event
/// sequence.**
#[test]
fn seam_caret_textfield_textarea_parity_under_identical_event_sequence() {
    on_main(|| {
        // Scenario 1: type "abc" → both caret positions = 3 (SA57
        // both wired identically).
        let mut typing_events: Vec<UiEvent> = Vec::new();
        for ch in ['a', 'b', 'c'] {
            typing_events.push(
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            typing_events.push(
                openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }

        let tf_pos_typing = drive_textfield_sequence(&typing_events);
        let ta_pos_typing = drive_textarea_sequence(&typing_events);
        assert_eq!(
            tf_pos_typing, ta_pos_typing,
            "L15 BINDING (typing scenario): TextField and TextArea \
             caret position MUST be identical after typing \"abc\". \
             Got tf={}, ta={}. Reverting set_position in either \
             widget's handle_text_input turns this RED.",
            tf_pos_typing, ta_pos_typing
        );
        assert_eq!(
            tf_pos_typing, 3,
            "L15 BINDING (typing scenario): both widgets advance caret \
             to 3 after typing 3 USVs (SA57)"
        );

        // Scenario 2: type "abc" + Backspace. v0.1: both leave caret
        // at 3 (Backspace doesn't decrement caret — see L2). Parity
        // observable: both widgets pin v0.1 behavior identically.
        let backspace_events = build_typing_then_backspace_sequence();
        let tf_pos_bs = drive_textfield_sequence(&backspace_events);
        let ta_pos_bs = drive_textarea_sequence(&backspace_events);
        assert_eq!(
            tf_pos_bs, ta_pos_bs,
            "L15 BINDING (Backspace scenario): TextField and TextArea \
             caret position MUST be identical after typing + Backspace. \
             Got tf={}, ta={}. v0.1: both stay at 3 (Backspace doesn't \
             decrement caret — see L2). If one widget gets a Backspace \
             caret-decrement co-fix without the other, this fires.",
            tf_pos_bs, ta_pos_bs
        );

        // Scenario 3: type "café" — grapheme-boundary parity. Both
        // should advance by 4 USVs (chars().count()).
        let mut cafe_events: Vec<UiEvent> = Vec::new();
        for ch in ["c", "a", "f", "é"] {
            cafe_events.push(
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            cafe_events.push(
                openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }
        let tf_pos_cafe = drive_textfield_sequence(&cafe_events);
        let ta_pos_cafe = drive_textarea_sequence(&cafe_events);
        assert_eq!(
            tf_pos_cafe, ta_pos_cafe,
            "L15 BINDING (grapheme parity): TextField and TextArea \
             MUST use the same USV-counting advance for multi-byte \
             UTF-8. Got tf={}, ta={}.",
            tf_pos_cafe, ta_pos_cafe
        );
        assert_eq!(
            tf_pos_cafe, 4,
            "L15 BINDING (grapheme parity): both widgets advance by 4 \
             USVs for \"café\" (NOT 5 bytes)"
        );
    });
}
