//! Card `combobox-arrowup` — the `Key::ArrowUp` list-nav arm must reach PARITY
//! with its `Key::ArrowDown` twin.
//!
//! BUG (the ArrowUp nav): unlike `ArrowDown`, ArrowUp had
//!   * NO non-empty-list guard (it set a highlight even when the filtered list
//!     was empty), and
//!   * a `None => 0` default (a *spurious* highlight on the very first ArrowUp).
//!
//! The visible consequence is a ONE-ROW SKIP: pressing ArrowUp on a fresh
//! dropdown spuriously sets `highlighted_index = Some(0)`; the NEXT ArrowDown
//! then computes `(0 + 1).min(len-1) = 1`, landing on row 1 and skipping row 0.
//!
//! The `ArrowDown` nav is the ORACLE: with `cur == None` it highlights row 0.
//! ArrowUp must behave the same way with nothing highlighted — a no-op, NOT a
//! spurious `Some(0)` that a follow-up ArrowDown advances past.
//!
//! Card **CB-combobox-embed-textfield** moved list nav (Up/Down/Enter) off the
//! (unfocusable) outer trigger onto the mounted `ComboboxBody` — the runtime
//! pal-4 non-spatial key router delivers nav keys to the dropdown body, whose
//! `nav_up` / `nav_down` (called from its `Widget::handle` KeyDown arms) own the
//! guards. These witnesses drive that PRODUCTION nav on a body built by
//! `fresh_body_for_test`, which SHARES the combobox's `highlighted_index` +
//! `options` + `text` signals, so the nav writes are observed through the
//! combobox's own `cursor_signal()` handle.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::{Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::Combobox;

fn opts3() -> Signal<Vec<String>> {
    Signal::new(vec![
        String::from("Alpha"),
        String::from("Bravo"),
        String::from("Charlie"),
    ])
}

/// Drive a real `Widget::handle` against the widget through a freshly-built
/// `EventCtx` — the production event-dispatch path. Mirrors
/// `combobox_allow_freeform.rs::dispatch`.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// WITNESS (a): ArrowUp with NOTHING highlighted is a no-op — NO spurious
// highlight. The buggy nav set `Some(0)` via its `None => 0` default; parity
// with the ArrowDown oracle requires ArrowUp to leave the highlight at None.
#[test]
fn arrowup_with_no_highlight_is_noop() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts3();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let hi = combo.cursor_signal();
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);

        assert_eq!(hi.peek(), None, "precondition: nothing highlighted");

        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            hi.peek(),
            None,
            "ArrowUp with nothing highlighted must be a no-op (no spurious \
             `Some(0)`) — `nav_up` mirrors `nav_down`'s guarded `None` case, \
             leaving the highlight at None"
        );
    });
}

// WITNESS (b): the one-row-skip scenario. ArrowUp then ArrowDown must land on
// row 0, not skip to row 1. A single ArrowDown on a fresh body lands on row 0;
// prefixing it with an ArrowUp (a no-op on the highlight) must not change that.
#[test]
fn arrowup_then_arrowdown_lands_on_row_zero_no_skip() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts3();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let hi = combo.cursor_signal();
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);

        // ArrowUp first — a no-op on the highlight (the buggy nav left Some(0)).
        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        // Then ArrowDown. With the bug, cur==Some(0) so next=(0+1).min(2)=1.
        // Fixed: ArrowUp left None, so ArrowDown computes `None => 0`.
        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            hi.peek(),
            Some(0),
            "ArrowUp-then-ArrowDown must land on row 0 (the same place a lone \
             ArrowDown lands) — the buggy ArrowUp pre-sets Some(0) so the \
             follow-up ArrowDown skips to row 1"
        );
    });
}

// ORACLE CROSS-CHECK: a lone ArrowDown on a fresh body highlights row 0. This
// pins the oracle so witness (b)'s expected index is anchored to the ArrowDown
// twin's actual behavior.
#[test]
fn lone_arrowdown_oracle_lands_on_row_zero() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts3();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let hi = combo.cursor_signal();
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);

        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            hi.peek(),
            Some(0),
            "oracle: a lone ArrowDown on a fresh dropdown highlights row 0"
        );
    });
}

// WITNESS (a'): empty filtered list — ArrowUp must not highlight a non-existent
// row. With a query that matches nothing the filtered set is empty; `nav_up`'s
// `len > 0` guard skips the highlight write (parity with `nav_down`).
#[test]
fn arrowup_on_empty_filtered_list_no_highlight() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::from("zzz-no-match"));
        let options = opts3();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let hi = combo.cursor_signal();
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);

        // Sanity: the query matches nothing.
        assert_eq!(combo.filtered_for_test().len(), 0);

        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            hi.peek(),
            None,
            "ArrowUp on an empty filtered list must NOT highlight a \
             non-existent row 0 — it carries the same `len > 0` guard as the \
             ArrowDown oracle"
        );
    });
}

// Keyboard reveal consumes actual popup viewport geometry even without paint.
// Keep one explicit owner for the body for the entire key/model sequence.
// Heat 3 / U5-1 b2: `size` is what the connected solve commits for a twin body
// (`common::solved_size`); was `lay_out_leaf(body, ..)` on this one.
fn prepare_body(body: &mut dyn Widget, size: openapp_geo::Size) -> common::FixtureGeometry {
    let mut geometry = common::FixtureGeometry::default();
    geometry.prepare(
        body,
        openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
    );
    geometry
}
