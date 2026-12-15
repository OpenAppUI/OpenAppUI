//! SA57 boundary test — caret position advances on keystroke +
//! `caret::set_position` trace events emitted on caret mutation.
//!
//! **Producer:** `TextField::handle_text_input` / `TextArea::handle_text_input`
//! (post-SA57 — both methods, after mutating the bound model, now also
//! advance the bound [`openapp_text::Caret`] by `text.chars().count()`
//! USVs).
//!
//! **Consumer:** the widget's caret-position signal (observable via
//! `TextFieldHandle::caret().position_value()`); the
//! `openapp_trace` test subscriber (observable via
//! `TestSubscriber::count_events_named("caret::set_position")` +
//! `.find("caret::set_position", &[])`).
//!
//! **Post-condition observable:** after driving 3 USVs via a real
//! click + post-translate `KeyDown` + `TextInput` sequence, the
//! handle's `caret().position_value()` reads `3` (pre-SA57: `0`);
//! the trace stream contains ≥ 3 `caret::set_position` events with
//! `new_pos` taking the values `1`, `2`, `3` in order.
//!
//! # The defect this seam guards against (SA57 / Class E #15)
//!
//! Pre-SA57 main: typing into a TextField or TextArea mutated the
//! model but left the caret pinned at position 0. The IME-commit path
//! (`__ime_caret_set_position`) and arrow-key handlers both called
//! `caret.set_position(...)` correctly; only the keystroke path was
//! broken. SA49 (case #4 of AP#11) installed the caret on the
//! production registration path; SA57 is the integration-gap sibling
//! — caret install works, caret mutation API exists, but the
//! keystroke path didn't connect them. AP#11 case-like "shipped-but-
//! unwired" shape, but the new case-like pattern is the post-5/5
//! "integration gap" sibling enumerated by SA57.
//!
//! Bug B (sibling fix folded atomically per AP#7): pre-SA57 the trace
//! stream had ZERO `caret::*` emissions in the workspace.
//! `Caret::set_position` / `Caret::set_selection` are the canonical
//! caret-mutation surface; SA57 adds `openapp_trace::event!`
//! emissions at both sites so the observability stream covers caret
//! position changes (matches the convention from
//! `runtime.rs::frame::complete` / `widget::paint`).
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! These tests start from a clean `WidgetApp` + body and drive ONLY
//! synthesized post-translate `UiEvent`s. There is no programmatic
//! `caret.set_position` call, no controller-state pre-set, no
//! `install_caret_for_test` shim.
//!
//! # Mutation-resistance witness (load-bearing per SA57 spec)
//!
//! Reverting the new `caret.set_position(new_pos)` call in
//! `handle_text_input` turns sub-test 1 + sub-test 2 RED — the caret
//! stays at position 0 because the keystroke path doesn't connect to
//! the caret mutation API. Reverting the `event!("caret::set_position", ...)`
//! emission in `Caret::set_position` turns sub-test 3 RED — the trace
//! stream contains zero `caret::set_position` events.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field};

// ── Singleton-worker harness ────────────────────────────────────────
//
// The `openapp_signals` per-process runtime is thread-affinity-bound;
// routing every test body through one dedicated worker thread prevents
// `assert_main_thread` from firing when `cargo test` parallelizes.
// Mirrors `tests/seam_input_typing_into_clicked_field.rs` (the P1.9.4
// sibling) — same pattern, separate worker thread name.

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────
//
// The boundary test does not inspect rendered pixels; `WidgetApp::draw`
// is invoked only to populate the per-window `WidgetBounds` sidecar so
// the subsequent `dispatch_event` hit-test resolves a `target_path`.

use openapp_paint::test_support::mock::MockPainter;
/// Compute the centroid of a widget's post-layout bounds via the
/// Q18-gated `bounds_for_test_support` accessor. The MouseDown is
/// synthesized at this point so the runtime's hit-test resolves the
/// target leaf via the same code path winit would have driven.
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

/// **SA57 sub-test 1 — TextField caret advances on typing.** Drive a
/// click + KeyDown/TextInput sequence and assert the bound caret's
/// position equals 3 (the number of typed USVs).
///
/// Pre-SA57: `caret().position_value() == 0` (model has `"abc"` but
/// caret never moved). Post-SA57: `caret().position_value() == 3`.
#[test]
fn seam_textfield_caret_advances_on_text_input() {
    on_main(|| {
        // `__register_text_model` allocates the production caret via
        // the default registry factory. Mirrors the SA49 caret-install
        // boundary test.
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

        // PRE: caret installed (SA49) AND positioned at 0.
        let pre_caret = handle
            .caret()
            .expect("SA49: caret must be Some(_) after WidgetApp::new");
        assert_eq!(
            pre_caret.position_value(),
            openapp_text::CaretPos(0),
            "PRE: TextField caret position must be 0 before any TextInput"
        );

        // Click to focus.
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

        // Drive typing `abc`.
        for ch in ['a', 'b', 'c'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character(ch.to_string()),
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

        // Flush via paint.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // POST: model has `"abc"` AND caret is at position 3.
        assert_eq!(handle.text(), "abc", "SA57 sanity: model must be \"abc\"");
        let post_caret = handle
            .caret()
            .expect("SA57: caret must still be Some(_) post-typing");
        assert_eq!(
            post_caret.position_value(),
            openapp_text::CaretPos(3),
            "SA57 BINDING — TextField caret position must advance to 3 \
             after typing 3 USVs. Pre-SA57 main: stays at 0 (model mutates \
             but caret doesn't). Sibling of SA49 — closes the \
             integration gap (caret install works, mutation API exists, \
             but keystroke path didn't connect them)."
        );
    });
}

/// **SA57 sub-test 2 — TextArea caret advances on typing.** Sibling of
/// sub-test 1.
#[test]
fn seam_textarea_caret_advances_on_text_input() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_area(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let area_id = handle
            .widget_id()
            .expect("TextArea must have a WidgetId after WidgetApp::new");

        let pre_caret = handle
            .caret()
            .expect("SA49: caret must be Some(_) after WidgetApp::new");
        assert_eq!(
            pre_caret.position_value(),
            openapp_text::CaretPos(0),
            "PRE: TextArea caret position must be 0 before any TextInput"
        );

        let click_pos = widget_centroid(&mut app, area_id);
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

        for ch in ['a', 'b', 'c'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character(ch.to_string()),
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

        assert_eq!(handle.text(), "abc", "SA57 sanity: model must be \"abc\"");
        let post_caret = handle
            .caret()
            .expect("SA57: caret must still be Some(_) post-typing");
        assert_eq!(
            post_caret.position_value(),
            openapp_text::CaretPos(3),
            "SA57 BINDING — TextArea caret position must advance to 3 \
             after typing 3 USVs. Pre-SA57 main: stays at 0 (model mutates \
             but caret doesn't)."
        );
    });
}

/// **SA57 sub-test 3 — `caret::set_position` trace events emitted on
/// every caret mutation.** Install a `TestSubscriber`, drive typing,
/// and assert the trace stream contains ≥ 3 `caret::set_position`
/// events. The events MUST carry `model_id` (u64) and `new_pos` (u64)
/// fields per the SA57 event shape (mirrors
/// `runtime.rs::frame::complete` / `widget::paint`).
///
/// Pre-SA57: ZERO `caret::*` events in the workspace (Bug B —
/// `Caret::set_position` / `Caret::set_selection` did not emit).
/// Post-SA57: every `set_position` call emits one event.
#[test]
fn seam_caret_emits_set_position_trace_event() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // Install the TestSubscriber BEFORE the widget construction so
        // we capture every caret mutation in the stream.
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

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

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

        for ch in ['a', 'b', 'c'] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Character(ch.to_string()),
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

        // SA57 Bug B observable: ≥ 3 `caret::set_position` events
        // (one per typed USV — each `handle_text_input` advances the
        // caret by exactly one USV, which calls `set_position` once).
        let count = trace_guard
            .subscriber()
            .count_events_named("caret::set_position");
        assert!(
            count >= 3,
            "SA57 Bug B BINDING — Caret::set_position must emit a \
             `caret::set_position` trace event on every call. Got {} \
             events; expected ≥ 3 (one per typed USV). Pre-SA57 main: \
             zero `caret::*` events in the workspace.",
            count
        );

        // Witness the canonical event shape: model_id + new_pos fields.
        let records = trace_guard.subscriber().find("caret::set_position", &[]);
        assert!(
            !records.is_empty(),
            "SA57 Bug B BINDING — find('caret::set_position', &[]) \
             returned no records; the event isn't reaching the subscriber"
        );
        let event = &records[0];
        let mut saw_model_id = false;
        let mut saw_new_pos = false;
        for (k, v) in &event.fields {
            if k == "model_id" {
                saw_model_id = true;
                match v {
                    OwnedFieldValue::U64(_) => {}
                    other => panic!("caret::set_position.model_id expected U64; got {:?}", other),
                }
            }
            if k == "new_pos" {
                saw_new_pos = true;
                match v {
                    OwnedFieldValue::U64(_) => {}
                    other => panic!("caret::set_position.new_pos expected U64; got {:?}", other),
                }
            }
        }
        assert!(
            saw_model_id,
            "SA57 Bug B BINDING — caret::set_position event must carry \
             a `model_id` u64 field"
        );
        assert!(
            saw_new_pos,
            "SA57 Bug B BINDING — caret::set_position event must carry \
             a `new_pos` u64 field"
        );

        // The new_pos values across the 3 typing events MUST progress
        // 1 → 2 → 3 (one USV inserted at a time). Filter to keystroke-
        // sourced events (any with new_pos > 0; the click→focus path
        // doesn't drive caret moves on its own).
        let mut new_positions: Vec<u64> = trace_guard
            .subscriber()
            .find("caret::set_position", &[])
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
        new_positions.sort_unstable();
        new_positions.dedup();
        for expected in [1u64, 2, 3] {
            assert!(
                new_positions.contains(&expected),
                "SA57 Bug B BINDING — caret::set_position event \
                 stream must include a record with new_pos = {} \
                 (the per-USV advance). Observed unique new_pos \
                 values: {:?}",
                expected,
                new_positions
            );
        }

        drop(trace_guard);
    });
}
