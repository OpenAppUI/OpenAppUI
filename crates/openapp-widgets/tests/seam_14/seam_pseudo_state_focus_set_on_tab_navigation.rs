//! **Latent-bug witness — Tab/Shift+Tab focus navigation must flip the
//! runtime-owned `:focus` pseudo-state bit (the focus-ring driver).**
//!
//! # The defect
//!
//! The runtime-owned `FOCUS` pseudo-state bit is mutated at EXACTLY two
//! sites — clear-on-loser and set-on-gainer — both inside the T3
//! post-dispatch arm of `Runtime::dispatch_event_inner`, gated on
//! `pre_dispatch_focus != post_dispatch_focus`.
//!
//! The Tab / Shift+Tab arm of the KeyDown intercept block calls
//! `self.focus.focus_next()` / `focus_prev()` (which synchronously moves
//! the focus `Signal` and queues `FocusGained` / `FocusLost`) and then
//! `return EventResult::Handled` BEFORE T3 runs. The queued
//! `FocusGained` / `FocusLost` are re-dispatched by the focus-event
//! drains (`drain_and_redispatch_focus_events` in production `draw`, and
//! the inline drain in `tick`) DIRECTLY via `dispatch::dispatch` with a
//! single-element path — bypassing `dispatch_event_inner` (and T3).
//!
//! Net: on Tab, the newly-focused widget's `FOCUS` bit is never SET and
//! the previously-focused widget's `FOCUS` bit is never CLEARED. The
//! focus ring (which paints off the `FOCUS` pseudo-state bit) therefore
//! never appears for keyboard-focused widgets. Mouse-click focus works
//! because it changes focus INSIDE `dispatch_event_inner`, so T3 fires.
//!
//! This is the gap self-documented at
//! `crates/openapp-widgets/tests/misc_20/button_pseudo_state_cascade.rs:232-237`
//! ("Plain `UiEvent::FocusGained` dispatch doesn't move the runtime's
//! FocusManager … the post-dispatch focus-comparison arm only flips the
//! FOCUS bit when `focus.focused()` actually changed, which
//! auto-focus-on-MouseDown drives") — there was no test asserting the
//! FOCUS bit after Tab.
//!
//! # Production path driven
//!
//! `WidgetApp::on_event(MAIN, KeyDown { Tab })` → `Runtime::dispatch_event`
//! (the Tab arm fires `focus_next`, queues `FocusGained`/`FocusLost`),
//! then `WidgetApp::draw(MAIN, …)` → `Runtime::tick` +
//! `Runtime::drain_and_redispatch_focus_events` (the production focus-event
//! drain). The post-condition observable is the runtime-owned
//! `pseudo_state_bits(id) & pseudo::FOCUS`.
//!
//! No programmatic FocusManager call is made from the test body — focus
//! is seeded by a real click and advanced by a real Tab keypress, both
//! through the production `WidgetApp` event path.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::{column, text_field};

// ── Singleton-worker harness (openapp-signals runtime is main-thread
//    pinned; serialize every test body onto ONE OS thread). ───────────

use openapp_widgets_testkit::on_main;

// ── Null painter (the focus-ring paint is irrelevant — we read the bit
//    off the runtime-owned store, not the pixels). ──────────────────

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

fn focus_bit(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> openapp_widget::PseudoBits {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    runtime.arena().pseudo_state_bits(widget_id) & pseudo::FOCUS
}

/// **Tab navigation must flip the runtime-owned `:focus` pseudo-state
/// bit (set the gainer, clear the loser) — exactly as the mouse-click
/// (T3) path does.**
///
/// Tree: `column [field_a, field_b]`. A real click seeds focus on
/// field A (T3 sets A's FOCUS bit); a real Tab keypress advances focus
/// to field B. After the production focus-event drain runs (inside
/// `WidgetApp::draw`), field B's FOCUS bit MUST be SET and field A's
/// MUST be CLEAR.
///
/// `cargo test -p openapp-widget --test seam_pseudo_state_focus_set_on_tab_navigation`
#[test]
fn seam_pseudo_state_focus_set_on_tab_navigation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model_a = EditHistory::new(openapp_text::GapBuffer::new());
        let model_b = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_a = text_field(model_a);
        let handle_a = builder_a.handle();
        let widget_a = builder_a.build();
        let builder_b = text_field(model_b);
        let handle_b = builder_b.handle();
        let widget_b = builder_b.build();

        let body = || WidgetApp::root(column().child(widget_a).child(widget_b));
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_a_id = handle_a
            .widget_id()
            .expect("field A must have a WidgetId after WidgetApp::new");
        let field_b_id = handle_b
            .widget_id()
            .expect("field B must have a WidgetId after WidgetApp::new");

        // Pre-condition: FOCUS bit clear on both.
        assert_eq!(
            focus_bit(&mut app, field_a_id),
            0,
            "pre: FOCUS bit must be clear on field A"
        );
        assert_eq!(
            focus_bit(&mut app, field_b_id),
            0,
            "pre: FOCUS bit must be clear on field B"
        );

        // ── Mouse-focus (T3) regression arm: a real click seeds focus on
        //    field A AND sets its FOCUS bit (the mouse path runs INSIDE
        //    dispatch_event_inner, so T3 fires). This must STILL work
        //    after the fix — it is the no-T3-regression sentinel. ────────
        let click_pos = widget_centroid(&mut app, field_a_id);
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            {
                let runtime = app
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime must exist");
                runtime.focus().focused().map(|h| h.id())
            },
            Some(field_a_id),
            "click on field A must seed focus on field A (P1.9.1 click→focus)"
        );
        assert_ne!(
            focus_bit(&mut app, field_a_id),
            0,
            "MOUSE-FOCUS (T3) sentinel: click on field A MUST set field A's \
             FOCUS bit. If this is 0, the T3 mouse-focus path regressed."
        );

        // ── Tab-focus arm: a real Tab keypress advances focus A → B
        //    through the production WidgetApp event path. ──────────────
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        // The Tab arm queued FocusGained(B)/FocusLost(A); the production
        // focus-event drain runs inside `draw` (Runtime::tick +
        // drain_and_redispatch_focus_events). Drive a frame so the drain
        // executes on the production path.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Sanity: focus actually moved to field B (the Tab→focus_next
        // wiring itself, P1.10.0/SA50). If THIS fails, the bug is
        // elsewhere and the FOCUS-bit assertions below are moot.
        assert_eq!(
            {
                let runtime = app
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime must exist");
                runtime.focus().focused().map(|h| h.id())
            },
            Some(field_b_id),
            "Tab must advance focus to field B (Tab→focus_next wiring)"
        );

        // ── THE BUG (RED before the fix): the Tab focus change never
        //    flips the runtime-owned FOCUS pseudo-state bit. ───────────
        assert_ne!(
            focus_bit(&mut app, field_b_id),
            0,
            "Tab→focus navigation MUST set the runtime-owned FOCUS pseudo-state \
             bit on the newly-focused widget (field B). The Tab arm returns \
             Handled before T3 runs, and the focus-event drain re-dispatches \
             FocusGained via dispatch::dispatch (bypassing T3), so the FOCUS \
             bit is never set → keyboard-focused widgets show no focus ring."
        );
        assert_eq!(
            focus_bit(&mut app, field_a_id),
            0,
            "Tab→focus navigation MUST clear the runtime-owned FOCUS pseudo-state \
             bit on the previously-focused widget (field A). Same root cause: \
             the Tab arm bypasses the T3 clear-on-loser site."
        );
    });
}
