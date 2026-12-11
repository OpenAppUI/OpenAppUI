//! P1.10.13 L5 seam — caret + drag-selection sets anchor and position.
//!
//! **Producer:** synthetic `UiEvent::MouseDown` at A + `UiEvent::MouseMove`
//! to B + `UiEvent::MouseUp` at B in a focused TextField / TextArea.
//!
//! **Consumer:** drag handler chain → `Caret::set_selection(A..B)` (or
//! `set_position(B)` with anchor at A via `extend_selection`).
//!
//! # The caret-state-transition this test pins
//!
//! On drag-select, the bound caret's selection MUST capture the range
//! between MouseDown's glyph offset and MouseUp's glyph offset. The
//! caret position becomes the "active end" (the one that moves on
//! shift+arrow). Standard text-editing UX: shift+click or click-drag
//! creates a selection.
//!
//! # C7 MIGRATION (clean caret/editing redesign)
//!
//! The deferral this file's two sub-tests pinned is now CLOSED. C7 wired
//! drag-selection into all four editable widgets:
//! - The Left `MouseDown` arm anchors a collapsed caret at the hit byte
//!   (`caret_edit::place_at`) AND arms a per-widget `dragging` flag.
//! - The `MouseMove` arm (while `dragging`) EXTENDS the selection to the moved
//!   point via `caret_edit::select_to` → `Caret::extend_selection`.
//! - The `MouseUp` arm finalizes the drag and disarms.
//! The shared hit-test (`openapp_text::hit_test_paragraph` over the cached
//! multiline paragraph) is the load-bearing primitive the original deferral
//! anticipated.
//!
//! Both sub-tests below were MIGRATED atomically with that fix (per the
//! V0.1-CONTRACT-PIN discipline): the former anti-regression pin now asserts a
//! drag DOES create a selection, and the forward-looking pin is un-`#[ignore]`'d
//! and asserts the byte range.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

use openapp_widgets_testkit::on_main;

use openapp_paint::test_support::mock::MockPainter;
fn widget_bounds(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Rect {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds")
}

/// **L5 sub-test (active anti-regression) — drag in v0.1 does NOT
/// create a selection.**
///
/// **C7-MIGRATED — drag DOES create a selection.**
///
/// Drive MouseDown → MouseMove → MouseUp at distinct positions inside a
/// TextField. Post-C7 the caret carries a NON-DEGENERATE selection spanning the
/// dragged glyph range (the former v0.1 anti-regression that asserted `None` is
/// now inverted — C7 wired the MouseMove/MouseUp drag-extend).
#[test]
fn seam_caret_drag_selection_v0_1_contract_pin() {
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

        // Click to focus.
        let bounds = widget_bounds(&mut app, field_id);
        let mid_y = bounds.origin.y + 10.0; // C7: on the single text line (a center-y click falls below the glyph and clamps to doc-end)
        let focus_pos =
            openapp_geo::space::Point::new(bounds.origin.x + bounds.size.width * 0.5, mid_y);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: focus_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: focus_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        let caret = handle.caret().expect("L5: caret installed post-focus");
        assert!(
            caret.selection().is_none(),
            "L5 pre-drag baseline: caret starts with no selection"
        );

        // Drive a drag: MouseDown at left-edge, MouseMove rightward,
        // MouseUp at right-quarter.
        let drag_start = openapp_geo::space::Point::new(bounds.origin.x + 8.0, mid_y);
        let drag_end =
            openapp_geo::space::Point::new(bounds.origin.x + bounds.size.width * 0.25, mid_y);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: drag_start,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseMove {
                pos: drag_end,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: drag_end,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // C7: drag-selection IS wired. The drag spans several glyphs (8px →
        // 80px), so the caret carries a NON-DEGENERATE selection.
        let sel = caret.selection().expect(
            "C7 CONTRACT: a TextField drag (MouseDown → MouseMove → MouseUp at \
             distinct points) MUST create a selection. The MouseMove arm extends \
             the selection to the moved point via caret_edit::select_to → \
             Caret::extend_selection. Pre-C7 the MouseMove/MouseUp arms were \
             no-ops (selection stayed None).",
        );
        assert!(
            sel.start < sel.end,
            "C7: the drag selection must be non-degenerate (a real range spanning \
             the dragged glyphs), got {sel:?}"
        );
    });
}

/// **C7-MIGRATED — drag from glyph A
/// to a glyph further right sets a forward selection whose ACTIVE END (the caret
/// position) is the drag-end.**
///
/// Drives the drag sequence and asserts the v0.2 contract the original pin
/// anticipated: a forward (`start < end`) selection with the caret position at
/// the selection's `end` (the moving end of a left-to-right drag). The exact
/// bytes depend on font metrics (the pixel x's are approximate), so the
/// assertion pins the STRUCTURE (forward, active-end-at-drag-end), not literal
/// `1..4`. Un-`#[ignore]`'d atomically with the C7 drag-select co-fix.
#[test]
fn seam_caret_drag_selection_anchor_and_position() {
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

        let bounds = widget_bounds(&mut app, field_id);
        let mid_y = bounds.origin.y + 10.0; // C7: on the single text line (a center-y click falls below the glyph and clamps to doc-end)

        // Focus click.
        let focus_pos =
            openapp_geo::space::Point::new(bounds.origin.x + bounds.size.width * 0.5, mid_y);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: focus_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: focus_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        let caret = handle.caret().expect("caret installed");

        // Drag from glyph 1 to glyph 4.
        let pos_a = openapp_geo::space::Point::new(
            bounds.origin.x + 16.0, // approx glyph 1
            mid_y,
        );
        let pos_b = openapp_geo::space::Point::new(
            bounds.origin.x + 48.0, // approx glyph 4
            mid_y,
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: pos_a,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseMove {
                pos: pos_b,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: pos_b,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // C7 contract: drag glyph-1 → glyph-4 creates a FORWARD selection whose
        // active end (caret position) is the drag-end.
        let sel = caret.selection().expect(
            "C7 CONTRACT: drag from glyph 1 to glyph 4 MUST create a selection \
             (caret_edit::select_to → Caret::extend_selection on each MouseMove).",
        );
        assert!(
            sel.start < sel.end,
            "C7: a left-to-right drag yields a forward selection (start < end), got {sel:?}"
        );
        assert_eq!(
            caret.position_value().0,
            sel.end,
            "C7: the drag's ACTIVE END (the moving end of a rightward drag) is the \
             caret position — it must equal the selection's `end`. Got position \
             {:?}, selection {sel:?}.",
            caret.position_value()
        );
    });
}
