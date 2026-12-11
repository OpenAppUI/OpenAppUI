//! **hu-09 — record & replay (`InputTrace`).** A whole scripted session —
//! pointer, text, IME (preedit → commit → disabled), a 300 ms gap and two
//! trackpad scrolls, 12 inputs with explicit callback boundaries — is built as an [`InputTrace`], text-round-trips
//! (`to_string` → `parse` reproduces it exactly), and REPLAYS through the
//! production dispatch path into a live `column()[text_field, scroll_area]`
//! mount.
//!
//! The observables are widget/model/pixel state the replay mechanism must
//! reach, never the trace's own step count or events:
//!
//! * the text field's committed model equals the scripted keystrokes +
//!   IME commit (`Hi你!?`);
//! * the scroll controller's offset advanced off the top (the two `scroll`
//!   steps landed);
//! * replaying the SAME trace into a SECOND fresh mount yields a
//!   BYTE-IDENTICAL final frame (`snapshot().diff(...).is_empty()` — the
//!   determinism claim without hu-11 machinery, which is not landed here).
//!
//! Reverting the production `replay` / `to_ui_event` wiring turns the model
//! and frame assertions red (the AP#18 arm).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::{mount, on_main};
use openapp_widgets::Accessible as _;

use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_platform::input_trace::{InputTrace, TraceEvent, TraceStep};
use openapp_platform::{Modifiers, MouseButton};
use openapp_text::EditHistory;
use openapp_widgets::{column, scroll_area, text, text_field, ScrollController};

const SIZE: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// The scripted 12-input session with callback boundaries, parameterised on the discovered field-focus
/// point and a point inside the scroll area (layout is deterministic, but we
/// read the real bounds so the trace is not pixel-guessed).
fn scripted_trace(focus: Point, scroll_pt: Point) -> InputTrace {
    let z = Duration::ZERO;
    let step = |delta: Duration, event: TraceEvent| TraceStep { delta, event };
    InputTrace {
        window: SIZE,
        scale: 1.0,
        steps: vec![
            // 1–2: click the field to focus it.
            step(
                z,
                TraceEvent::Down {
                    button: MouseButton::Left,
                    pos: focus,
                    mods: Modifiers::NONE,
                    click_count: 1,
                },
            ),
            step(
                z,
                TraceEvent::Up {
                    button: MouseButton::Left,
                    pos: focus,
                    mods: Modifiers::NONE,
                },
            ),
            // 3–4: two keystrokes.
            step(z, TraceEvent::Text("H".to_string())),
            step(z, TraceEvent::Text("i".to_string())),
            // 5–6: an IME composition that commits a CJK glyph.
            step(
                z,
                TraceEvent::Preedit {
                    text: "ni".to_string(),
                    cursor: Some((0, 2)),
                },
            ),
            step(z, TraceEvent::Commit("你".to_string())),
            // 7: another keystroke after the commit.
            step(z, TraceEvent::Text("!".to_string())),
            // 8: move the pointer into the scroll area.
            step(
                z,
                TraceEvent::Move {
                    pos: scroll_pt,
                    mods: Modifiers::NONE,
                },
            ),
            // 9: a 300 ms gap, then the first scroll.
            step(
                Duration::from_millis(300),
                TraceEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    dx: 0.0,
                    dy: 120.0,
                    pos: scroll_pt,

                    mods: Modifiers::NONE,
                },
            ),
            // 10: a second scroll.
            step(
                z,
                TraceEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    dx: 0.0,
                    dy: 60.0,
                    pos: scroll_pt,

                    mods: Modifiers::NONE,
                },
            ),
            // 11: a final keystroke (the field is still focused).
            step(z, TraceEvent::Text("?".to_string())),
            // 12: the OS drops the IME context (no-op while idle).
            step(z, TraceEvent::ImeDisabled),
        ]
        .into_iter()
        .flat_map(|event| {
            [
                event,
                step(z, TraceEvent::PrepareFrame),
                step(z, TraceEvent::Frame),
                step(z, TraceEvent::Update),
            ]
        })
        .collect(),
    }
}

/// Build the app under test: a text field over a tall scroll area.
fn mount_app() -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    ScrollController,
) {
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
    let handle = builder.handle();
    let ctrl = ScrollController::new();
    let c = ctrl.clone();
    let h = mount(SIZE, move || {
        let mut col = column();
        for i in 0..60 {
            col = col.child(text(format!("row {i}")));
        }
        column()
            .child(builder.build())
            .child(scroll_area(col).with_controller(c))
    });
    (h, handle, ctrl)
}

fn center(r: openapp_geo::Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

#[test]
fn input_trace_round_trips_through_text() {
    // A representative point set; round-trip is pure text, no mount needed.
    let focus = Point::new(40.0, 12.0);
    let scroll_pt = Point::new(160.0, 200.0);
    let trace = scripted_trace(focus, scroll_pt);
    let text = trace.to_string();
    let reparsed = InputTrace::parse(&text).expect("parse round-trips");
    assert_eq!(reparsed, trace, "to_string → parse reproduces the trace");
    assert_eq!(
        reparsed.to_string(),
        text,
        "the serialization is stable across a round-trip"
    );
    assert_eq!(
        trace.steps.len(),
        48,
        "12 inputs each with three explicit callback boundaries"
    );
}

#[test]
fn replay_drives_the_real_widgets() {
    on_main(|| {
        let (mut h, handle, ctrl) = mount_app();
        let field_id = handle.widget_id().expect("field id");
        let focus = center(h.widget_bounds(field_id).expect("field bounds"));
        // A point well inside the scroll area (below the field).
        let scroll_pt = Point::new(SIZE.width / 2.0, SIZE.height - 20.0);

        let trace = scripted_trace(focus, scroll_pt);
        let steps = h.replay(&trace);
        assert_eq!(steps, 48, "replay reports every operation applied");

        assert_eq!(
            handle.text(),
            "Hi你!?",
            "the keystrokes + IME commit reached the focused field"
        );
        assert!(
            ctrl.offset_signal().peek().y > 0.0,
            "the two scroll steps advanced the offset off the top, got {}",
            ctrl.offset_signal().peek().y
        );
    });
}

#[test]
fn same_trace_replays_to_a_byte_identical_frame() {
    on_main(|| {
        // First run: discover the focus point and capture the final frame.
        let (mut h1, handle1, _c1) = mount_app();
        let field_id = handle1.widget_id().expect("field id");
        let focus = center(h1.widget_bounds(field_id).expect("field bounds"));
        let scroll_pt = Point::new(SIZE.width / 2.0, SIZE.height - 20.0);
        let trace = scripted_trace(focus, scroll_pt);
        h1.replay(&trace);
        let frame1 = h1.snapshot();

        // Second, fresh mount: replay the identical trace.
        let (mut h2, _handle2, _c2) = mount_app();
        h2.replay(&trace);
        let frame2 = h2.snapshot();

        assert!(
            frame1.diff(&frame2).is_empty(),
            "the same trace replayed into a fresh mount paints an identical frame"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=actual recorder bytes replay double-click selection through production dispatch
#[test]
fn recorded_double_click_replays_the_same_word_selection() {
    use openapp_platform::input_trace::Recorder;
    use openapp_widget::Styled;
    use openapp_widgets::text_field;
    on_main(|| {
        let build = || {
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "hello world".to_string(),
            )))
            .accessibility_label("Editor")
            .font_size(20.0);
            let handle = field.handle();
            (mount(SIZE, move || column().child(field.build())), handle)
        };
        let mut bytes = Vec::new();
        {
            let (mut live, handle) = build();
            let rect = live
                .find(openapp_platform::query::Query::label("Editor"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            let point = Point::new(rect.origin.x + 20.0, rect.origin.y + rect.size.height / 2.0);
            let events = [
                openapp_platform::input_recipe::MouseDown {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
                openapp_platform::input_recipe::MouseDown {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 2,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
                openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
            ];
            let mut recorder = Recorder::new(&mut bytes, SIZE, 1.0).unwrap();
            for event in events {
                recorder.record(&event).unwrap();
                live.dispatch_event(&event);
                recorder.record_prepare_frame().unwrap();
                recorder.record_frame().unwrap();
                recorder.record_update().unwrap();
                live.tick();
            }
            assert_eq!(
                handle.text(),
                "X world",
                "live typing replaces the double-clicked word"
            );
        }
        let trace = InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        let (mut replay, handle) = build();
        replay.replay(&trace);
        assert_eq!(
            handle.text(),
            "X world",
            "replayed typing replaces the same double-clicked word"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=replayed repeated shortcut preserves exactly-once activation
#[test]
fn recorded_held_shortcut_does_not_activate_again_on_repeat() {
    use openapp_platform::{input_trace::Recorder, Key, Shortcut};
    use openapp_signals::Signal;
    use openapp_widgets::button;
    on_main(|| {
        // Exercise the global accelerator path in both live dispatch and replay.
        let count = Signal::new(0_u32);
        let action_count = count.clone();
        let mut h = mount(SIZE, move || {
            let save =
                button("Save").shortcut(Shortcut::new(Modifiers::CMD, Key::Character("s".into())));
            save.clicked()
                .listen(move |_| action_count.set(action_count.peek() + 1));
            column().child(save)
        });
        let button_id = h
            .find(openapp_platform::query::Query::role(
                openapp_widget::AxRole::Button,
                None,
            ))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .set_focus(Some(button_id));
        h.tick();
        let mut bytes = Vec::new();
        {
            let mut recorder = Recorder::new(&mut bytes, SIZE, 1.0).unwrap();
            for repeat in [false, true, true] {
                recorder
                    .record(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Character("s".into()),
                            modifiers: Modifiers::CMD,
                            repeat,
                        }
                        .build(),
                    )
                    .unwrap();
            }
            recorder
                .record(
                    &openapp_platform::input_recipe::KeyUp {
                        key: Key::Character("s".into()),
                        modifiers: Modifiers::CMD,
                    }
                    .build(),
                )
                .unwrap();
            recorder.record_update().unwrap();
            recorder.record_prepare_frame().unwrap();
            recorder.record_frame().unwrap();
        }
        let trace = InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        // Establish the live action baseline before comparing replay.
        for repeat in [false, true, true] {
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("s".into()),
                    modifiers: Modifiers::CMD,
                    repeat,
                }
                .build(),
            );
            h.tick();
        }
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyUp {
                key: Key::Character("s".into()),
                modifiers: Modifiers::CMD,
            }
            .build(),
        );
        h.tick();
        assert_eq!(count.peek(), 1, "live held shortcut fires once");
        count.set(0);
        h.replay(&trace);
        assert_eq!(
            count.peek(),
            1,
            "a held shortcut fires once, not once per repeat"
        );
    });
}
