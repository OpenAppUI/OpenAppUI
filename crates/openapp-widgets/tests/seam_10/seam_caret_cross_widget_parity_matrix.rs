//! Cross-widget parity matrix for the Phase 3.1 caret refactor
//! (P3.1.6 Sub-deliverable E — Part 2 of 2 commit on this branch).
//!
//! # Card scope
//!
//! Part 2 of P3.1.6. Each test drives the SAME hand-curated event
//! sequence on a focused TextField AND on a focused TextArea, then
//! asserts the two widgets reached BYTE-IDENTICAL final state
//! (model text + caret position).
//!
//! This is the leading-indicator for TextField↔TextArea symmetry
//! drift. The existing P1.10.13 L15 BINDING contract test at
//! `crates/openapp-widget/tests/seam_caret_textfield_textarea_parity.rs`
//! is the lagging-indicator single-event-sequence pin; this matrix
//! extends to ≥6 event patterns across the language family + edit
//! operation space.
//!
//! # Per-widget construction
//!
//! Each test builds an INDEPENDENT (TextField, TextArea) pair so no
//! state bleeds between the two halves. After driving the event
//! sequence on each, both widgets are paint-passed once, then their
//! `handle.text().with(str::to_owned)` + `handle.caret().position_value()` are compared
//! for exact equality.
//!
//! # TextArea-specific note
//!
//! TextArea handles Enter→`\n`; TextField does NOT. Every test in
//! this matrix is deliberately Enter-free to keep the parity contract
//! well-defined (per card spec Pitfall 12).
//!
//! # See also
//!
//! - `crates/openapp-widget/tests/seam_caret_textfield_textarea_parity.rs`
//!   — P1.10.13 L15 BINDING contract (single event sequence; this
//!   matrix extends with multi-event scenarios per language family).
//! - `tests/seam_caret_units_diagnostic.rs` — T1-T8 + T6b live pins
//!   (each T-test exercises TextField only; this matrix is the
//!   TextField↔TextArea cross-widget extension).
//! - `docs/build/phase3.1/p3-1-6-invariant-property-tests-and-cluster-b-verification.md`
//!   — the card spec §"Sub-deliverable E".

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

// ────────────────────────────────────────────────────────────────────
// Worker infrastructure — single thread per signal-runtime affinity.
// ────────────────────────────────────────────────────────────────────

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

/// Drive an event sequence on a focused TextField; return the final
/// `(model_text, caret_pos)`.
fn drive_textfield(events: &[UiEvent]) -> (String, CaretPos) {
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

    let caret_pos = handle.caret().expect("caret installed").position_value();
    (handle.text().with(str::to_owned), caret_pos)
}

/// Drive an event sequence on a focused TextArea; return the final
/// `(model_text, caret_pos)`.
fn drive_textarea(events: &[UiEvent]) -> (String, CaretPos) {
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

    let caret_pos = handle.caret().expect("caret installed").position_value();
    (handle.text().with(str::to_owned), caret_pos)
}

/// Drive the same event sequence on both TextField + TextArea and
/// assert byte-identical final state.
///
/// `context` is taken by-value (`String`) because the `on_main`
/// boundary requires `Send + 'static` closure captures.
fn assert_parity(events: Vec<UiEvent>, context: &str) {
    let events_tf = events.clone();
    let events_ta = events;
    let ctx = context.to_string();
    on_main(move || {
        let (tf_text, tf_caret) = drive_textfield(&events_tf);
        let (ta_text, ta_caret) = drive_textarea(&events_ta);
        assert_eq!(
            tf_text, ta_text,
            "Cross-widget parity violation at {}: TextField text {:?} != \
             TextArea text {:?}",
            ctx, tf_text, ta_text
        );
        assert_eq!(
            tf_caret, ta_caret,
            "Cross-widget parity violation at {}: TextField caret {:?} != \
             TextArea caret {:?} (text was {:?})",
            ctx, tf_caret, ta_caret, tf_text
        );
    });
}

// ────────────────────────────────────────────────────────────────────
// Event-sequence builders. Each returns a Vec<UiEvent> reusable on
// both widget types.
// ────────────────────────────────────────────────────────────────────

fn typing_events(chars: &[&str]) -> Vec<UiEvent> {
    let mut events: Vec<UiEvent> = Vec::with_capacity(chars.len() * 2);
    for ch in chars {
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
    events
}

fn cmd_z_event(shift: bool) -> UiEvent {
    let mut modifiers = Modifiers::NONE.with_cmd(true).with_shift(shift);
    modifiers.accelerator = true;
    openapp_platform::input_recipe::KeyDown {
        key: Key::Character("z".to_string()),
        modifiers,
        repeat: false,
    }
    .build()
}

fn ime_commit_event(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

// ────────────────────────────────────────────────────────────────────
// Matrix tests — one #[test] per event-sequence × language pattern.
// ────────────────────────────────────────────────────────────────────

/// **ASCII baseline.** Type "hello world" on both widgets; assert
/// byte-identical final caret state.
#[test]
fn seam_caret_cross_widget_parity_ascii_baseline() {
    let events = typing_events(&["h", "e", "l", "l", "o", " ", "w", "o", "r", "l", "d"]);
    assert_parity(events, "ascii_baseline");
}

/// **Latin-1 two-byte.** Type "café naïve" on both widgets.
#[test]
fn seam_caret_cross_widget_parity_latin1_two_byte() {
    let events = typing_events(&["c", "a", "f", "é", " ", "n", "a", "ï", "v", "e"]);
    assert_parity(events, "latin1_two_byte");
}

/// **CJK three-byte.** Type "가나다 你好" on both widgets.
#[test]
fn seam_caret_cross_widget_parity_cjk_three_byte() {
    let events = typing_events(&["가", "나", "다", " ", "你", "好"]);
    assert_parity(events, "cjk_three_byte");
}

/// **Emoji four-byte.** Type "😀👋" on both widgets.
#[test]
fn seam_caret_cross_widget_parity_emoji_four_byte() {
    let events = typing_events(&["😀", "👋"]);
    assert_parity(events, "emoji_four_byte");
}

/// **Undo/redo.** Type 6 chars, then 3 Cmd+Z, then 3 Cmd+Shift+Z.
#[test]
fn seam_caret_cross_widget_parity_undo_redo() {
    let mut events = typing_events(&["a", "b", "c", "d", "e", "f"]);
    for _ in 0..3 {
        events.push(cmd_z_event(false));
    }
    for _ in 0..3 {
        events.push(cmd_z_event(true));
    }
    assert_parity(events, "undo_redo");
}

/// **IME commit.** Type "ab" then ImeCommit "가" on both widgets.
#[test]
fn seam_caret_cross_widget_parity_ime_commit() {
    let mut events = typing_events(&["a", "b"]);
    events.push(ime_commit_event("가"));
    assert_parity(events, "ime_commit");
}

/// **Backspace after multibyte.** Type "café가" then 3 Backspace on
/// both widgets. v0.1: Backspace removes a USV from the model AND
/// pulls the caret back per the L2 contract (the Backspace clamp
/// logic at `text_field.rs:1272-1278`). Parity observable: both
/// widgets implement the same Backspace contract.
#[test]
fn seam_caret_cross_widget_parity_backspace_after_multibyte() {
    let mut events = typing_events(&["c", "a", "f", "é", "가"]);
    for _ in 0..3 {
        events.push({
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
    }
    assert_parity(events, "backspace_after_multibyte");
}

/// **Paste multibyte.** Send a single bulk-paste TextInput with
/// multi-USV payload. v0.1: both widgets advance caret by USV count
/// of the paste payload.
#[test]
fn seam_caret_cross_widget_parity_paste_multibyte() {
    let events = vec![openapp_platform::input_recipe::TextInput {
        text: "café가😀".to_string(),
    }
    .build()];
    assert_parity(events, "paste_multibyte");
}
