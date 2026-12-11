//! P1.10.13 L3 seam — caret position on arrow-key keystroke (C5
//! REAL-navigation contract — MIGRATED from the v0.1 no-op pin).
//!
//! **Producer:** synthetic `UiEvent::KeyDown { key: Key::ArrowLeft / ArrowRight / ArrowUp / ArrowDown, modifiers: NONE }`
//! after seed-content.
//!
//! **Consumer:** the four editable widgets' `Widget::handle` C5
//! navigation arms → `caret_edit::move_caret` → the bound `Caret`'s
//! position.
//!
//! # The caret-state-transition this test pins
//!
//! On arrow keys, the caret position moves per the directional semantic
//! (C5 — clean caret/editing redesign):
//! - `ArrowLeft` / `ArrowRight`: move by one grapheme
//!   (`prev_boundary` / `next_boundary`), clamped at the doc bounds.
//! - `ArrowUp` / `ArrowDown` (TextArea — multi-line; single-line
//!   `TextField` has no vertical movement): move to the same column on
//!   the adjacent LOGICAL (`\n`-delimited) line.
//!
//! # MIGRATION NOTE — this test was a v0.1 "arrows are no-ops" PIN
//!
//! Before C5 the four widgets had NO ArrowLeft/Right/Home/End handlers
//! and TextArea's ArrowUp/Down arms were structural no-ops
//! (`set_position(same_pos)`), so this seam asserted the caret STAYED
//! PUT (`== 0` after every arrow, with `XXX-V0.2` markers). The clean
//! caret/editing redesign (C5) wires real navigation, so per the
//! redesign's V0.1-contract-pin migration rule these assertions are
//! FLIPPED to assert real movement and the `XXX-V0.2` markers are
//! removed. The behavioral repaint-and-sliver contract lives in
//! `behav_caret_arrow_moves_and_repaints_sliver.rs` (this seam pins the
//! position-transition only).
//!
//! # Why this test is load-bearing
//!
//! It guards against half-wired navigation: a maker wiring Left/Right
//! but missing Up/Down (or vice versa), or breaking the doc/line-bound
//! clamps, turns a directional arm RED here.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

// ── Singleton-worker harness ────────────────────────────────────────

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

/// **L3 — arrow keys move the caret (C5 real navigation).**
///
/// Seed "abc\ndef" in a TextArea (the widget with vertical movement).
/// Set the caret programmatically to position 0; drive each of
/// ArrowRight / ArrowLeft / ArrowDown / ArrowUp; assert real movement:
/// - ArrowRight from 0 → 1 (one grapheme right).
/// - ArrowLeft from 1 → 0 (one grapheme left, clamps at 0).
/// - ArrowDown from 0 (line 1 col 0) → 4 (line 2 "def" col 0).
/// - ArrowUp from 4 (line 2 col 0) → 0 (line 1 col 0).
#[test]
fn seam_caret_arrow_keys_move_position_horizontal_and_vertical() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abc\ndef"));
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

        let area_id = handle
            .widget_id()
            .expect("TextArea must have a WidgetId after WidgetApp::new");

        // Click to focus.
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

        // Programmatically set caret to position 0 (no test shim
        // dependency — we read the existing caret and call
        // set_position which is a public Caret API).
        let caret = handle.caret().expect("L3: caret installed post-click");
        caret.set_position(openapp_text::CaretPos(0));
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "L3 pre-arrow seed: caret at 0"
        );

        // ArrowRight from 0 → 1 (one grapheme right).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(1),
            "L3 C5: TextArea ArrowRight from 0 moves one grapheme right (→ 1). \
             Got {}.",
            caret.position_value()
        );

        // ArrowLeft from 1 → 0 (one grapheme left, clamps at 0).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "L3 C5: TextArea ArrowLeft from 1 moves one grapheme left (→ 0). Got {}.",
            caret.position_value()
        );

        // ArrowDown from 0 (line 1 "abc" col 0) → 4 (line 2 "def" col 0).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(4),
            "L3 C5: TextArea ArrowDown from line-1 col-0 moves to line 2 \
             (\"def\") col 0 (byte 4, after \"abc\\n\"). Got {}.",
            caret.position_value()
        );

        // ArrowUp from 4 (line 2 col 0) → 0 (line 1 col 0).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowUp,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "L3 C5: TextArea ArrowUp from line-2 col-0 moves back to line 1 col 0 \
             (byte 0). Got {}.",
            caret.position_value()
        );

        // Side-effect witness: a real caret move re-arms visibility via
        // `set_position`'s `bump_visible`; the caret stays visible post-arrow.
        assert!(
            caret.visible_signal().peek(),
            "L3: a caret move (set_position) bumps visibility — the caret stays \
             visible after navigation"
        );
    });
}

/// **L3 sub-test — TextField arrow keys (single-line; Left/Right move,
/// no vertical).**
///
/// TextField is single-line; ArrowUp / ArrowDown have no adjacent line
/// (no-op). ArrowLeft / ArrowRight move one grapheme (C5). Seed caret
/// at 0: ArrowRight → 1, ArrowLeft → 0.
#[test]
fn seam_caret_arrow_keys_move_position_horizontal_textfield() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abc"));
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

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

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

        let caret = handle.caret().expect("L3 TextField: caret installed");
        caret.set_position(openapp_text::CaretPos(0));

        // ArrowRight from 0 → 1 (one grapheme right).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(1),
            "L3 C5: TextField ArrowRight from 0 moves one grapheme right (→ 1)."
        );

        // ArrowLeft from 1 → 0 (one grapheme left, clamps at 0).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "L3 C5: TextField ArrowLeft from 1 moves one grapheme left (→ 0)."
        );
    });
}
