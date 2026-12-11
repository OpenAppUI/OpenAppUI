//! Real-input-path seam #15 (ARCH §3.10 row 16) — keyboard Tab cycles
//! focus.
//!
//! **Producer:** the post-`event_translate::translate(...)` shape from
//! `crates/openapp-platform/src/event_translate.rs:304-321` (KeyDown
//! synthesis) and the named-key mapping at `event_translate.rs:481`
//! (`Nk::Tab => Key::Tab`): `UiEvent::KeyDown { key: Key::Tab,
//! modifiers: NONE, repeat: false }`.
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] (entered
//! via [`openapp_widget::WidgetApp::on_event`]) → KeyDown Tab arm
//! walks the focus tab-ring (`focus_next`); focus advances to the next
//! focusable in tree order.
//!
//! **Post-condition observable:** `runtime.focus().focused() ==
//! Some(next_focusable_id)` (where `next_focusable_id` is the next
//! focusable widget in the tab-ring after the currently-focused one).
//!
//! # The defect this seam guards against (P1.9.4 SA44 follow-on)
//!
//! Pre-P1.9.1 main, no click→focus path existed, so the seed click
//! that puts focus on field A would not have set focus at all.
//! Post-P1.9.1, the click→focus path lands; this seam witnesses
//! Tab-key advances after a click-to-seed.
//!
//! ## Stop-condition discovery — Tab-to-`focus_next` wiring is itself
//! ## an anti-pattern #11 case
//!
//! During P1.9.4 implementation the maker discovered that the
//! `Runtime::dispatch_event` arm has NO production Tab → `focus_next`
//! wiring on post-Wave-1+2 main. `FocusManager::focus_next` is public
//! and tested, but no production caller invokes it. Tab keys route to
//! the focused widget via the standard non-spatial dispatch path, and
//! `TextField::handle_key_down` does not match `Key::Tab` — Tab is
//! silently ignored. This is itself a canonical anti-pattern #11
//! case (shipped-but-unwired infrastructure), exactly mirroring the
//! `PaintCache` (P2.1) and `EventCtx::request_focus` (P1.6) patterns
//! the SA44 / SA45 / SA47 ledger entries surface.
//!
//! Per P1.9.4 card §"Out of scope" (the production fixes themselves
//! are owned by P1.9.1/2/3), the maker MUST NOT add the Tab handler
//! in this card. Per P1.9.4 prompt §"What NOT to do" the maker must
//! not extend scope into production work. Per P1.9.4 §"Stop conditions"
//! #5 — production accessor missing — the maker may surface a thin
//! Q18-gated __test-support accessor IF an existing accessor is
//! missing, but the missing piece here is the Tab→focus_next
//! production wiring itself, NOT a test accessor.
//!
//! **Resolution landed in P1.10.0 (SA50).** The production Tab arm
//! landed at `crates/openapp-widget/src/runtime.rs::Runtime::dispatch_event`
//! KeyDown intercept block: `Key::Tab if !modifiers.shift && !accel =>
//! self.focus.focus_next()` (and the symmetric Shift+Tab → focus_prev
//! arm). The intercept fires BEFORE the generic 3-phase dispatch so a
//! focused TextField cannot swallow Tab. AP#11 case #3 is now CLOSED
//! and this test no longer carries `#[ignore]` — its post-Tab
//! assertion is the SA44-class structural defense for the
//! click→focus + Tab→focus_next interop seam, and any future
//! mutation that drops or inverts the Tab arm turns this test RED.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! Click-to-seed-focus is the only focus mechanism in this test. No
//! programmatic focus-controller call. No `focus_next()` direct
//! call from the test body either — the production seam under
//! audit is "Tab key routes through dispatch_event into the focus
//! ring," which is the gap.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text_field};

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

/// **Real-input-path seam #15 (ARCH §3.10 row 16).** A click seeds
/// focus on the first TextField; a synthesized `KeyDown { Tab }`
/// advances focus to the second TextField in tree order, skipping the
/// non-focusable text widget between them. The click is the focus
/// seed mechanism (P1.9.1) and the Tab is the advance mechanism
/// (P1.10.0 / SA50: Tab arm in `Runtime::dispatch_event`).
///
/// **Un-ignored in P1.10.0 (SA50 / AP#11 case #3 closure).** The
/// production Tab→`focus_next` wiring landed in
/// `crates/openapp-widget/src/runtime.rs` KeyDown intercept block
/// (Tab → `focus.focus_next()`; Shift+Tab → `focus.focus_prev()`).
/// This test's post-Tab assertion is the SA44-class structural
/// defense — any future mutation that drops or inverts the Tab arm
/// turns this assertion RED.
///
/// # Run instructions
///
/// `cargo test -p openapp-widget --test seam_input_keyboard_tab_cycles_focus`
#[test]
fn seam_input_keyboard_tab_cycles_focus_to_next_focusable_in_tree_order() {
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

        // Two focusable TextFields with a Column container between
        // them. The tree order is: column [field_a, field_b]. Tab
        // from field_a should advance to field_b.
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

        // Click to seed focus on field A (NO programmatic focus-controller call).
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

        // Pre-Tab assertion: click→focus seam (P1.9.1) seeded focus
        // on field A. Mutation-resistance Mutation A: reverting
        // P1.9.1 turns this assertion RED.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(field_a_id),
                "PRE-TAB: click on field A must seed focus on field A. \
                 If this fails, P1.9.1's click→focus seam is broken."
            );
        }

        // Synthesize Tab keypress (winit Named(Tab) per
        // event_translate.rs:481 → Key::Tab).
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );

        // Post-condition: focus advances to field B.
        let focused_id = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime.focus().focused().map(|h| h.id())
        };
        assert_eq!(
            focused_id,
            Some(field_b_id),
            "Real-input-path seam #15 (ARCH §3.10 row 16): Tab keypress \
             must advance focus to the next focusable in tree order. \
             Got {:?} (expected {:?}).",
            focused_id,
            Some(field_b_id),
        );
    });
}
