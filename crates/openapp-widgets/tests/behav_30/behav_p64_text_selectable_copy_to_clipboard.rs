//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-15-text-selectable.
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md §1 (docs/WIDGETS.md:83, :93): "`selectable` enables selection
//! highlighting AND clipboard copy". This witness pins the CLIPBOARD-COPY half
//! of the selectable contract (the sibling
//! `behav_p64_text_selectable_drag_highlights` pins the highlight-paint half).
//!
//! After a left-button drag selects a range of a `.selectable(true)` Text, a
//! `Cmd+C` (accelerator-Copy) `KeyDown` MUST write the SELECTED SUBSTRING to
//! the system clipboard. The DOWNSTREAM OBSERVABLE is the mock clipboard's
//! readback (`openapp_platform::Clipboard::get_text()` under the
//! `__test-mock-os` backend the widgets crate dev-deps already enable): it must
//! equal the dragged-across substring — NOT empty, NOT the whole string when
//! only part was selected.
//!
//! SELF-MANAGING (REACTIVE-SWAP P0): the selection + copy run in the widget's
//! own `Widget::handle` path, no reactive node, no harness `finalize`.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! - `crates/openapp-widgets/src/text.rs` has no `fn selectable`, no selection
//!   state, and `impl Widget for Text` (text.rs:~810) returns
//!   `EventResult::Ignored` — it handles no `KeyDown`/`Cmd+C`. `Text` never
//!   touches `Clipboard::set_text` (the `TextField` copy path at
//!   text_field.rs:2028 is the precedent the new code mirrors).
//!
//! So today `.selectable(true)` does NOT COMPILE (no such builder) — a RED for
//! the right reason: the production API is absent.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-15-text-selectable: the same card that adds
//! the selectable builder + selection state; its `Widget::handle`
//! `Cmd+C` arm reads the selected byte range out of the content and calls
//! `Clipboard::set_text(&selected)`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `Cmd+C → Clipboard::set_text` arm re-RED's this: the
//! clipboard readback no longer equals the selected substring.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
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

#[test]
fn p64_text_selectable_cmd_c_copies_selection_to_clipboard() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Install a fresh per-thread mock clipboard (the `__test-mock-os`
            // backend the widgets crate dev-deps enable) so the assertion
            // reads back deterministically and we never touch the real
            // NSPasteboard — the established crate idiom (see
            // text_field_default_menu.rs / sa23_keyboard_shortcuts.rs).
            with_mock_backend(|| {
                // Pin the clipboard to a known sentinel so the assertion can't be
                // satisfied by leftover state.
                let _ = Clipboard::set_text("__P64_SENTINEL__");

                let mut widget = text(CONTENT).font_size(FONT).selectable(true);

                // Paint once so the widget caches its bounds (the cached_bounds
                // idiom) — handle needs them to hit-test the pointer into a byte
                // offset.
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

                // Drag-select the full width (whole string), then Cmd+C.
                let m = Modifiers::default();
                dispatch(
                    &scope,
                    &widget,
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(2.0, BOX_H / 2.0),
                        button: MouseButton::Left,
                        modifiers: m,
                        click_count: 1,
                    }
                    .build(),
                );
                dispatch(
                    &scope,
                    &widget,
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(BOX_W - 2.0, BOX_H / 2.0),
                        modifiers: m,
                    }
                    .build(),
                );
                dispatch(
                    &scope,
                    &widget,
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(BOX_W - 2.0, BOX_H / 2.0),
                        button: MouseButton::Left,
                        modifiers: m,
                    }
                    .build(),
                );

                let copy = Modifiers::NONE.with_accelerator(true);
                dispatch(
                    &scope,
                    &widget,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character("c".to_string()),
                        modifiers: copy,
                        repeat: false,
                    }
                    .build(),
                );

                // THE WITNESS: the clipboard now holds the selected text. A
                // full-width drag selects the whole CONTENT, so the readback must
                // equal CONTENT (and must NOT still be the sentinel).
                let got = Clipboard::get_text().unwrap_or_default();
                assert_eq!(
                    got, CONTENT,
                    "P64 WITNESS (INTENDED RED until p64-15 wires Text selection + \
                 Cmd+C clipboard copy): a full-width drag-select followed by \
                 Cmd+C must copy the selected substring to the clipboard; \
                 expected {CONTENT:?}, got {got:?} (selection not tracked, or \
                 the copy arm is missing)."
                );
            });
        });
    });
}
