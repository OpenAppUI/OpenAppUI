//! Caret position contract on Backspace keystroke (C6 — caret-anchored).
//!
//! **Producer:** synthetic `UiEvent::KeyDown { key: Key::Backspace, modifiers: NONE }`
//! after seed-typing + a caret move into a TextField / TextArea.
//!
//! **Consumer:** the widgets' caret-anchored Backspace path
//! (`caret_edit::backspace_at_caret`) + the bound `Caret`'s position signal.
//!
//! # The caret-state-transition this test pins (post-C6 BEFORE-caret)
//!
//! On Backspace, two distinct state transitions MUST happen atomically:
//! 1. The grapheme immediately BEFORE the caret is removed
//!    (`model.replace(prev_boundary(caret_byte)..caret_byte, "")`), NOT the
//!    model's last grapheme.
//! 2. The caret moves BACK to the deletion point (`prev_boundary(caret_byte)`),
//!    which is always `<= the new model length` — so the next paint's
//!    `caret_rect(caret_byte)` stays within the shaped paragraph and the
//!    `byte_offset <= text.len()` invariant `LaidOutParagraph::caret_rect`
//!    requires holds BY CONSTRUCTION (no separate end-clamp).
//!
//! # C6 contract evolution (the XXX-V0.2 pin is RETIRED)
//!
//! Pre-C6 the production Backspace deleted the model's LAST grapheme
//! (`prev_boundary(len)..len`) and then a separate **SA78 clamp** snapped the
//! caret down to `model.len()` if it had over-run. That pinned the v0.1
//! "delete-at-end" contract with an `XXX-V0.2` marker deferring true
//! before-caret deletion. **C6 lands the before-caret deletion**: Backspace now
//! deletes the grapheme the caret sits after and walks the caret back to that
//! point. This test is FLIPPED to pin that contract — the seed places the caret
//! in the MIDDLE so the before-caret vs delete-at-end behaviors DIVERGE (the
//! end-anchored seed could never surface the difference), and the `XXX-V0.2`
//! marker is removed.
//!
//! # Mutation-resistance witnesses
//!
//! 1. Reverting `backspace_at_caret` to the END-anchored `replace(prev..len, "")`
//!    turns the mid-text sub-tests RED (the model loses its LAST grapheme
//!    instead of the before-caret one).
//! 2. Dropping the caret-back move (`set_position(prev)`) turns the
//!    post-Backspace caret assertion RED. With a mid-text caret the old SA78
//!    end-clamp does NOT mask this (the pre-delete caret was already `< len`),
//!    so a stale caret would stay put rather than walk back.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

// ── Singleton-worker harness ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────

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

/// **Sub-test 1 — TextField Backspace deletes BEFORE the caret (C6).**
///
/// Type "abcd" (caret at 4), move the caret to the MIDDLE (USV 2, "ab|cd"),
/// send Backspace; assert the model is "acd" (the before-caret 'b' deleted, NOT
/// the model's last grapheme 'd') AND the caret walked back to 1. The mid-text
/// seed is what makes before-caret vs delete-at-end DIVERGE — the old
/// end-of-text seed could not. Then drive Backspace to empty + at-empty to keep
/// the underflow / no-panic coverage.
#[test]
fn seam_caret_decrements_on_backspace_typing() {
    on_main(|| {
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

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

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

        // Seed: type "abcd" — model becomes "abcd", caret advances to 4.
        for ch in ['a', 'b', 'c', 'd'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(handle.text(), "abcd", "seed: model must be \"abcd\"");
        let caret = handle.caret().expect("caret must be installed");
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(4),
            "seed: caret must be at 4 after typing"
        );

        // Move the caret to the MIDDLE ("ab|cd"). This is what makes the
        // before-caret vs delete-at-end behaviors DIVERGE.
        caret.set_position(openapp_text::CaretPos(2));
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Send Backspace. The BEFORE-caret grapheme 'b' is deleted.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // C6 BEFORE-caret contract: 'b' is removed, NOT the last grapheme 'd'.
        // (Mutation-resistance: reverting to the END-anchored `replace(prev..len,
        // "")` would produce "abc" instead.)
        assert_eq!(
            handle.text(),
            "acd",
            "C6 BINDING: TextField Backspace at a mid-text caret (\"ab|cd\") must \
             delete the BEFORE-caret 'b' → \"acd\", NOT the model's last grapheme \
             'd' → \"abc\". Got {:?}.",
            handle.text()
        );

        // The caret walked BACK to the deletion point (2 → 1). With a mid-text
        // caret the old SA78 end-clamp does not mask a missing caret-move
        // (the pre-delete caret was already < len), so a stale caret would
        // assert RED here.
        let post_caret = handle.caret().expect("caret stays Some(_)");
        assert_eq!(
            post_caret.position_value(),
            openapp_text::CaretPos(1),
            "C6 BINDING: TextField Backspace moves the caret BACK to the deletion \
             point (prev_boundary), 2 → 1. Got {}.",
            post_caret.position_value()
        );

        // Continue Backspace to empty (caret now at 1 on "acd"): deletes 'a'
        // (→ "cd", caret 0), then at byte 0 a no-op; move to end + delete the
        // rest to confirm the underflow defense.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            handle.text(),
            "cd",
            "C6: Backspace at caret 1 of \"acd\" deletes 'a' → \"cd\". Got {:?}.",
            handle.text()
        );

        // Move caret to the end and clear the rest.
        let end = handle.caret().unwrap();
        end.set_position(openapp_text::CaretPos(2));
        for _ in 0..4 {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text(),
            "",
            "BINDING: TextField Backspace must empty the model + at empty model \
             stay empty (no underflow / no panic). Got {:?}.",
            handle.text()
        );
    });
}

/// **Sub-test 2 — TextArea Backspace deletes BEFORE the caret (mirrors the
/// TextField; C6).**
#[test]
fn seam_caret_decrements_on_backspace_typing_textarea() {
    on_main(|| {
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

        let area_id = handle
            .widget_id()
            .expect("TextArea must have a WidgetId after WidgetApp::new");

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

        for ch in ['a', 'b', 'c', 'd'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(handle.text(), "abcd", "seed (TextArea)");
        let caret = handle.caret().expect("caret must be installed");
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(4),
            "seed: caret at 4"
        );

        // Move the caret to the MIDDLE ("ab|cd").
        caret.set_position(openapp_text::CaretPos(2));
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text(),
            "acd",
            "C6 BINDING (TextArea): Backspace at \"ab|cd\" deletes the BEFORE-caret \
             'b' → \"acd\", NOT the last grapheme 'd'. Got {:?}.",
            handle.text()
        );

        let post_caret = handle.caret().expect("caret stays Some(_)");
        assert_eq!(
            post_caret.position_value(),
            openapp_text::CaretPos(1),
            "C6 BINDING (TextArea): caret walks BACK to the deletion point (2 → 1). \
             Got {}.",
            post_caret.position_value()
        );

        // Underflow defense — empty the model from the start.
        let c = handle.caret().unwrap();
        c.set_position(openapp_text::CaretPos(0));
        for _ in 0..6 {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        // Now empty out the remaining "acd" by moving to the end.
        let c2 = handle.caret().unwrap();
        c2.set_position(openapp_text::CaretPos(3));
        for _ in 0..5 {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            handle.text(),
            "",
            "BINDING (TextArea): Backspace must empty the model + at empty model \
             not panic / underflow. Got {:?}.",
            handle.text()
        );
    });
}
