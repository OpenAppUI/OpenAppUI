//! P1.10.13 L13 seam — caret trace event field correlates with actual
//! position (P1.10.3 D2 pattern).
//!
//! **Producer:** typing keystrokes that mutate the caret.
//!
//! **Consumer:** `caret::set_position` trace event emission (SA57 Bug B)
//! + the actual caret state post-mutation.
//!
//! # The caret-state-transition this test pins
//!
//! For every `Caret::set_position(N)` call, the emitted trace event's
//! `new_pos` field MUST equal N AND the caret's `position()` Signal
//! MUST equal N at emission time. This pins the correlation between
//! the trace stream and the actual caret state — without this, the
//! trace stream could fire with hardcoded values (or stale values
//! captured before the Signal write completes) and observability
//! would be silently incorrect.
//!
//! P1.10.3 D2 pattern (outcome trace correlation) is the canonical
//! template: emission consistency, not just emission count.
//!
//! SA57's `seam_caret_emits_set_position_trace_event` already asserts
//! emission happens; L13 asserts emission CORRELATES with actual state.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a refactor that emits the trace event BEFORE
//! the Signal write completes (e.g., emit `event!("caret::set_position",
//! new_pos => self.position.peek())` BEFORE `mutate_primary` returns)
//! would capture stale values. The trace stream would show stale
//! positions; post-hoc analyses would silently produce wrong results.
//!
//! # Mutation-resistance witness
//!
//! Mutate the trace event to fire with a HARDCODED `new_pos: 99` at
//! `caret.rs:517` and this test FAILS (event values 99/99/99/99/99
//! diverge from actual position values 1/2/3/4/5).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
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

/// **L13 — trace event field correlates with actual caret position.**
#[test]
fn seam_caret_trace_event_field_correlates_with_actual_position() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let trace_guard = TestSubscriber::install();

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

        let field_id = handle.widget_id().expect("widget_id");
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

        // Type "abcde" — 5 caret position changes 0→1→2→3→4→5.
        for ch in ['a', 'b', 'c', 'd', 'e'] {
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

        // Final caret state — load-bearing observable.
        //
        // **Phase 3.1 D1 BINDING.** `caret.position_value()` returns
        // `CaretPos` (USV-counted). Wrap the expected value as
        // `CaretPos(5)` for the type-checked equality.
        let caret = handle.caret().expect("caret installed");
        let final_pos = caret.position_value();
        assert_eq!(
            final_pos,
            openapp_text::CaretPos(5),
            "L13 sanity: caret at 5 after 5 USVs"
        );

        // Collect ALL caret::set_position events.
        let records = trace_guard.subscriber().find("caret::set_position", &[]);
        let mut emitted_positions: Vec<u64> = records
            .iter()
            .filter_map(|r| {
                r.fields.iter().find_map(|(k, v)| {
                    if k == "new_pos" {
                        if let OwnedFieldValue::U64(n) = v {
                            Some(*n)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
            })
            .collect();

        // The trace stream must include EXACTLY the values 1, 2, 3, 4,
        // 5 (one per USV inserted). Sort + dedup to verify presence;
        // do NOT assert order-of-emission directly (other set_position
        // calls from focus / IME setup may interleave; the L13 CORE
        // observable is value-correlation, not emission ordering — D2
        // pattern).
        emitted_positions.sort_unstable();
        emitted_positions.dedup();

        for expected in [1u64, 2, 3, 4, 5] {
            assert!(
                emitted_positions.contains(&expected),
                "L13 BINDING: caret::set_position event stream MUST \
                 include a record with new_pos = {} (the per-USV \
                 caret advance). Each typed character produces a \
                 set_position call whose trace event's new_pos field \
                 MUST equal the post-mutation caret position. \
                 Observed unique new_pos values: {:?}",
                expected,
                emitted_positions
            );
        }

        // The MAX emitted position MUST equal the final caret position.
        // This is the load-bearing CORRELATION assertion: if the event
        // fires with a hardcoded value, the max would diverge.
        let max_emitted = emitted_positions.iter().copied().max().unwrap_or(0);
        // **Phase 3.1 D1 BINDING.** `final_pos.0` extracts the USV
        // count from the `CaretPos` for the type-checked equality
        // against the trace event's u64 value.
        assert_eq!(
            max_emitted as usize, final_pos.0,
            "L13 BINDING (D2 pattern correlation): the MAX new_pos \
             value observed in the trace stream MUST equal the actual \
             caret position post-mutation. Reverting the trace event \
             to fire with a hardcoded `new_pos: 99` would surface here \
             as max=99 != actual=5. Got max_emitted={}, final_pos={}.",
            max_emitted, final_pos
        );

        drop(trace_guard);
    });
}
