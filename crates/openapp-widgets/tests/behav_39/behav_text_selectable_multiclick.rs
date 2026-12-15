//! **C8 — selectable `Text` multi-click witnesses: a double-click selects the
//! WORD under the pointer, a triple-click the logical LINE, observable via the
//! Cmd+C clipboard readback** (the p64-15 selectable contract's established
//! downstream observable — see `behav_p64_text_selectable_copy_to_clipboard`).
//!
//! The read-only `Text` shares the granularity core with the editable widgets
//! (`caret_edit::word_range_at` / `line_range_at`), so double-click/word and
//! triple-click/line agree across every text surface in the framework.
//!
//! DO NOT WEAKEN: keep the real press/release sequences (count-2 press after a
//! count-1 press) and the exact-substring clipboard asserts.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, UiEvent, Widget};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const CONTENT: &str = "Selectable text content";
const BOX_W: f32 = 240.0;
const BOX_H: f32 = 24.0;
const FONT: f32 = 14.0;

fn dispatch(
    scope: &SignalScope,
    widget: &openapp_widgets::Text,
    e: &UiEvent<openapp_geo::space::Committed>,
) {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    let _ = widget.handle(&mut ctx, e);
}

fn press(scope: &SignalScope, widget: &openapp_widgets::Text, p: Point, click_count: u8) {
    dispatch(
        scope,
        widget,
        &openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
        }
        .build(),
    );
}

fn release(scope: &SignalScope, widget: &openapp_widgets::Text, p: Point) {
    dispatch(
        scope,
        widget,
        &openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
}

fn cmd_c(scope: &SignalScope, widget: &openapp_widgets::Text) {
    dispatch(
        scope,
        widget,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("c".to_string()),
            modifiers: Modifiers::NONE.with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
}

fn run_case(click_count: u8, expected: &'static str) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            with_mock_backend(|| {
                let _ = Clipboard::set_text("__C8_SENTINEL__");
                let mut widget = text(CONTENT).font_size(FONT).selectable(true);
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: BOX_W,
                        height: BOX_H,
                    },
                };
                let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
                geometry_owner.prepare(&mut widget, bounds);
                let _ = geometry_owner.paint_into_mock(&widget);

                // Real gesture: press(1)/release, then the multi-click press.
                let p = openapp_geo::space::Point::new(2.0, BOX_H / 2.0);
                press(&scope, &widget, p, 1);
                release(&scope, &widget, p);
                for n in 2..=click_count {
                    press(&scope, &widget, p, n);
                    release(&scope, &widget, p);
                }
                cmd_c(&scope, &widget);

                let got = Clipboard::get_text().unwrap_or_default();
                assert_eq!(
                    got, expected,
                    "C8 Text multi-click (count {click_count}): expected the \
                     clipboard to hold {expected:?}, got {got:?}"
                );
            });
        });
    });
}

#[test]
fn c8_text_double_click_selects_word_under_pointer() {
    // Pointer at x=2 sits inside the first word: exactly "Selectable".
    run_case(2, "Selectable");
}

#[test]
fn c8_text_triple_click_selects_logical_line() {
    // Single-logical-line content: the whole string.
    run_case(3, CONTENT);
}
