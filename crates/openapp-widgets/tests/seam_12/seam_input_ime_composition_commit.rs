//! Real-input-path seam #14 (ARCH §3.10 row 15) — IME composition
//! commit.
//!
//! **Producer:** the post-`event_translate::translate(...)` shape from
//! `crates/openapp-platform/src/event_translate.rs:333-344` —
//! `UiEvent::ImeComposition { preedit, cursor }` followed by
//! `UiEvent::ImeCommit { text }` (the canonical winit-shape sequence
//! for `Ime::Preedit` then `Ime::Commit`).
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] (entered
//! via [`openapp_widget::WidgetApp::on_event`]) → the per-runtime
//! `ImeStateMachine` (`runtime.rs:172, 247-295`) transitions
//! Idle → Composing on Preedit; Composing → Idle on Commit. The
//! focused TextField receives the committed text via the IME facade
//! through `arena.text_registry_mut()`.
//!
//! **Post-condition observable:** the focused TextField's model
//! contains the committed text AND `runtime.ime_state() ==
//! ImeState::Idle` after the Commit.
//!
//! # The defect this seam guards against (SA45 + IME interaction)
//!
//! Pre-P1.9.1 main, focus was never set on click. The IME state
//! machine's preedit/commit transitions still ran, but
//! `dispatch_ime_commit` resolves the focused widget via
//! `self.focus.focused()`; with focus None, the commit's payload
//! routed to no widget and was silently dropped. Existing IME tests
//! (`tests/p2_6_ime_dispatcher.rs`,
//! `tests/p2_6_fix1_ime_callback_wiring.rs`) programmatically focus
//! the TextField before driving the Preedit + Commit sequence —
//! bypassing the click→focus seam. This test does NOT.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! Click-to-focus is the only focus mechanism in this test. No
//! programmatic focus-controller call. No controller-state pre-set
//! call. No model pre-mutation pre-test.
//!
//! # Mutation-resistance witness (P1.9.4 card AC #11 Mutation A)
//!
//! Reverting P1.9.1's click→focus path so focus stays None at the
//! time of Commit turns this test RED — the IME state machine
//! transitions still happen (Idle→Composing→Idle), but the model
//! stays empty because Commit's payload routes to no widget.
//! Restoring P1.9.1 turns it GREEN. This seam exercises BOTH the
//! focus path (P1.9.1) AND the IME state machine — two production
//! segments in one test.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, ImeState, Modifiers, MouseButton, UiEvent, WindowId};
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

/// **Real-input-path seam #14 (ARCH §3.10 row 15).** Click a TextField
/// to focus it (no programmatic shortcut), then drive a Preedit →
/// Commit IME sequence. The model contains the committed text AND
/// the IME state machine returns to `Idle`. Two production segments
/// (P1.9.1 click-to-focus + P2.6 IME dispatcher) exercised in one
/// test.
#[test]
fn seam_input_ime_composition_commit_mutates_model_and_returns_to_idle() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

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

        // Click to focus (NO programmatic focus-controller call).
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

        // Pre-condition: IME state machine starts Idle (one of the
        // load-bearing observables this seam asserts).
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert_eq!(
                runtime.ime_state(),
                ImeState::Idle,
                "PRE: IME state machine starts at Idle (no IME events yet)"
            );
        }

        // Drive the post-translate Preedit shape (winit Ime::Preedit
        // per event_translate.rs:334-340). The IME state machine
        // transitions Idle → Composing.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "ka".into(),
                cursor: Some((0, 2)),
            },
        );

        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "Real-input-path seam #14 (ARCH §3.10 row 15): Preedit \
                 must transition Idle→Composing. Got {:?}.",
                runtime.ime_state()
            );
        }

        // Drive the post-translate Commit shape. The IME state machine
        // transitions Composing → Idle; the committed text is
        // inserted into the focused TextField's model.
        let _ = app.on_event(WindowId::MAIN, &UiEvent::ImeCommit { text: "カ".into() });

        // Drive a paint pass so any post-event signal flush completes
        // before the read-back assertions.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text(),
            "カ",
            "Real-input-path seam #14 (ARCH §3.10 row 15): Commit must \
             mutate the focused TextField's model with the committed \
             text. Pre-P1.9.1 main: model stays empty even though IME \
             state transitions correctly, because Commit's payload \
             routes to no widget when focus is None. Got {:?}.",
            handle.text()
        );

        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert_eq!(
                runtime.ime_state(),
                ImeState::Idle,
                "Real-input-path seam #14 (ARCH §3.10 row 15): Commit \
                 must transition Composing→Idle. Got {:?}.",
                runtime.ime_state()
            );
        }
    });
}
