//! Real-input-path seam #13 (ARCH §3.10 row 14) — click routes focus
//! to the focusable leaf.
//!
//! **Producer:** the post-`event_translate::translate(...)` shape from
//! `crates/openapp-platform/src/event_translate.rs:263-279` —
//! `UiEvent::MouseDown { pos, button: Left, modifiers: NONE }` (the
//! canonical winit shape for `MouseInput { Pressed, Left }`).
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] (entered
//! via [`openapp_widget::WidgetApp::on_event`]) → the three-phase walk
//! → end-of-dispatch focus application: either the leaf widget's
//! handler called `ctx.request_focus(self_handle)` (defense-in-depth
//! path) OR the runtime's auto-focus fallback walked the hit-test path
//! leaf-first and focused the first focusable widget (P1.9.1
//! framework path). Both layers are exercised end-to-end through
//! `WidgetApp::on_event`.
//!
//! **Post-condition observable:**
//! `runtime.focus().focused() == Some(focusable_widget_id)`.
//!
//! # The defect this seam guards against (SA45 / Class E #8)
//!
//! Pre-P1.9.1 main shipped a runtime that had no system-level
//! click→focus fallback and a TextField MouseDown arm that did not
//! call `ctx.request_focus(self_handle)`. The
//! `EventCtx::request_focus(WidgetHandle)` API itself was promised in
//! P1.6 (`event.rs:26` rustdoc — "P1.6: focus integration adds
//! `focus_request`") and never delivered. Result: focus stayed `None`
//! even after a user-visible click on a focusable widget. P1.9.1 lands
//! both layers (the explicit API + the runtime auto-focus fallback);
//! this seam test exercises the OUTCOME — focus reaches the leaf —
//! through the public `WidgetApp::on_event` entry point with no
//! programmatic focus-controller shortcut.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! This test starts from a clean `WidgetApp` + body and drives ONLY a
//! synthesized `UiEvent::MouseDown`. There is no
//! programmatic focus-controller call, no controller-state pre-set,
//! no model pre-mutation. The synthesized click is the ONLY focus
//! mechanism.
//!
//! # Mutation-resistance witness (P1.9.4 card AC #11 Mutation A)
//!
//! Reverting P1.9.1's runtime auto-focus fallback AND `TextField::
//! handle` request_focus call turns this test RED — focus stays
//! `None` because no click→focus path exists. Restoring P1.9.1 turns
//! it GREEN.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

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

/// **Real-input-path seam #13 (ARCH §3.10 row 14).** A left-click
/// `MouseDown` on a focusable widget routes focus to that widget. The
/// click is the ONLY focus mechanism — no programmatic
/// focus-controller shortcut.
#[test]
fn seam_input_click_routes_focus_to_focusable_leaf() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        // Pre-condition: focus is None before any click.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                runtime.focus().focused().is_none(),
                "PRE: focus must be None before any click — production \
                 click→focus seam is the contract under test."
            );
        }

        // Warmup paint to populate layout bounds.
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        // Synthesize a left-click MouseDown at the field's centroid.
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

        // Post-condition: focus is now Some(field_id).
        let focused_id = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime.focus().focused().map(|h| h.id())
        };
        assert_eq!(
            focused_id,
            Some(field_id),
            "Real-input-path seam #13 (ARCH §3.10 row 14): post-MouseDown, \
             focus must route to the focusable leaf (TextField). \
             Pre-P1.9.1 main: focus stays None because no click→focus \
             path exists. Got {:?}.",
            focused_id
        );
    });
}
