//! P1.10.13 L4 seam — caret position set on click (hit-test → caret
//! integration).
//!
//! **Producer:** synthetic `UiEvent::MouseDown { pos, button: Left, modifiers: NONE }`
//! at a known glyph position inside a focused TextField / TextArea.
//!
//! **Consumer:** TextField / TextArea click handler → ideally
//! `Caret::set_position(grapheme_offset_at(local_x))`.
//!
//! # The caret-state-transition this test pins
//!
//! On left-click within a text widget, the bound caret position MUST
//! move to the glyph offset under the click point. This is the
//! canonical "click to position cursor" GUI text-editing contract.
//!
//! # CLEAN-CARET-REDESIGN (C4) — MIGRATED FROM THE v0.1 DEFERRAL PIN
//!
//! Originally a deferral pin: v0.1's TextField/TextArea click handlers called
//! `ctx.request_focus(handle)` but DID NOT update the caret position, so a click
//! left the caret at its prior position. Both sub-tests below pinned that broken
//! contract (active: "caret stays put"; ignored: forward-looking "caret moves").
//!
//! C4 wired the real click-to-position path: each editable widget's
//! `MouseDown { button: Left, .. }` arm now builds a
//! `caret_edit::EditTarget` and calls `caret_edit::place_at`, which hit-tests the
//! window-local click against the CACHED paragraph
//! (`openapp_text::hit_test_paragraph`, the always-clamping §9.7 free fn — a
//! click in the left padding gutter clamps to the line start) and calls
//! `Caret::set_position`, then `ctx.damage_caret()` repaints the sliver.
//!
//! Both sub-tests are MIGRATED to the corrected contract: a left-edge click
//! (within the field's left padding gutter) sets the caret to byte 0. The active
//! sub-test's assertion is FLIPPED from "stays at 3" to "== 0 (the hit byte)";
//! the forward-looking sub-test (which already asserted `== 0`) is UN-IGNORED.
//!
//! # Mutation-resistance
//!
//! Each sub-test seeds the caret at a NON-zero byte (3 / 5), clicks the left
//! edge, and asserts the caret moved to byte 0. The seed makes the move
//! observable: a regression that drops the `place_at` call leaves the caret at
//! the seed (3 / 5) and fails the `== 0` assert.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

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

fn widget_left_edge(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + 4.0, // inside the left padding gutter (pad_left = 6)
        // On the FIRST text line: the single-line field draws its glyphs at
        // `origin.y + pad_top` with ~line-height (~20px) extent, while the field
        // box itself may be taller than the line (a root field fills the
        // viewport). A y in the line band keeps the click on the text row (a
        // mid-box y would fall BELOW the glyphs and clamp to doc-end).
        rect.origin.y + 10.0,
    )
}

/// **L4 sub-test (MIGRATED to the C4 contract) — a TextField left-edge click
/// MOVES the caret to byte 0.**
///
/// Pre-seed a caret at position 3; click the left edge (within the field's left
/// padding gutter); assert the caret moved to byte 0 (the always-clamping
/// `hit_test_paragraph` snaps a left-of-text click to the line start). Before C4
/// this asserted the caret STAYED at 3 (the broken v0.1 contract); the assertion
/// is flipped to `== 0`. The non-zero seed makes the move observable.
#[test]
fn seam_caret_position_set_on_click_v0_1_contract_pin() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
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

        // Initial click to focus (this populates the caret via SA49
        // and gives us a real handle).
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

        let caret = handle.caret().expect("L4: caret installed post-focus");

        // Pre-seed: programmatic set_position(3). This is the v0.1
        // "I clicked, but the click didn't move the caret, so I'll
        // pretend the caret was here all along" baseline.
        caret.set_position(openapp_text::CaretPos(3));
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(3),
            "L4 seed: caret at 3"
        );

        // Click at the LEFT edge of the widget (way left of caret pos
        // 3 visually). v0.1 contract: caret STAYS at 3 because the
        // click handler at text_field.rs:965-979 does not update
        // caret position.
        let left_edge = widget_left_edge(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: left_edge,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: left_edge,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // C4: clicking at the left edge of "abcdef" (within the left padding
        // gutter, before the first glyph) sets the caret to byte 0 — the
        // always-clamping `hit_test_paragraph` snaps a left-of-text click to the
        // line start. Pre-C4 this left the caret at the seed (3).
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "C4 click-to-position: a TextField left-edge click must set the caret \
             to byte 0 (line start). Seeded at 3, clicked the left edge, expected \
             0. A regression that drops the `place_at` wiring leaves the caret at \
             the seed 3. Got {}.",
            caret.position_value()
        );

        // Verify the click DID land (focus state — orthogonal to
        // caret, but witnesses the click was dispatched).
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert!(
            runtime.focus().focused().is_some(),
            "L4 sanity: focus must be set after click (request_focus \
             call in the handler ran)"
        );
    });
}

/// **L4 sub-test (UN-IGNORED at C4) — clicking sets the caret to the hit glyph
/// offset.**
///
/// Asserts the click-to-position contract: a left-edge click (in the left
/// padding gutter) sets the caret to byte 0. Seeds the caret at 5 first so the
/// move is observable (a no-op leaves it at 5). Was `#[ignore]`d as a
/// forward-looking pin while v0.1 did not wire hit-test → caret; C4 wired
/// `caret_edit::place_at` into the click handlers, so this is un-ignored and
/// green.
#[test]
fn seam_caret_position_set_on_click_to_glyph_index() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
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

        let field_id = handle.widget_id().expect("TextField must have a WidgetId");

        // First click to focus + populate caret.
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

        let caret = handle.caret().expect("caret installed");

        // Pre-seed caret to position 5 so the v0.2 assertion has a
        // distinguishable failure path. Without this seed the click
        // happens with caret already at 0 (initial value) and the v0.2
        // assertion (`== 0`) passes trivially — the C2 silent-fake
        // pattern the maker spec warns against. Seeding to 5
        // empirically distinguishes "v0.1 stays at 5" from "v0.2 moves
        // to 0 via click".
        caret.set_position(openapp_text::CaretPos(5));
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(5),
            "L4 seed: caret at 5"
        );

        // Click at left edge — under v0.2 contract this MUST set the
        // caret to glyph 0.
        let left_edge = widget_left_edge(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: left_edge,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: left_edge,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // C4 contract: a left-edge click sets the caret to byte 0 (the
        // always-clamping `hit_test_paragraph` snaps a left-of-text click to the
        // line start). The non-zero seed (5) makes the move observable: a
        // regression that drops the `place_at` wiring leaves the caret at 5.
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "C4 click-to-position: a TextField left-edge click MUST set the caret \
             to byte 0 via hit-test → caret.set_position. Seeded at 5; a regression \
             that drops the wiring leaves it at 5 (assert fails left=5 right=0)."
        );
    });
}
