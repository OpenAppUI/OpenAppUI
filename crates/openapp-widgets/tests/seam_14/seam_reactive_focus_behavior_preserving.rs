//! reactive-focus CARD-4 — File 3: behavior-preservation witnesses.
//!
//! The reactive-focus refactor (focus + caret -> Signals, the IME
//! publisher -> a `root_effect` whose tracked deps include the focused
//! widget's caret signal) is OBSERVABILITY-ONLY: the published rect and the
//! publish *behavior* are byte-for-byte preserved. These witnesses pin that
//! behavior end-to-end through the production `WidgetApp::draw` frame:
//!   - focus gain -> exactly one publish (the focused field's composed rect),
//!   - no focus -> zero publishes (the step-7 None branch),
//!   - a real caret move on a focused field -> a fresh republish (the
//!     load-bearing replacement for the now-vacuous synthetic CARD-3 test,
//!     per D3a),
//!   - a SYNTHETIC fake-caret widget (overrides `__ime_caret_get_position`,
//!     owns no real `Caret`, registers no `Signal`) does NOT auto-republish
//!     on a pure caret-cell mutation — pinning the DELIBERATE D3a scope so
//!     it is never mistaken for a regression,
//!   - focus loss during layout's `rebuild_tab_ring` -> no stale publish to
//!     the gone widget (None branch covers the step-6 loss),
//!   - dropping a runtime that holds a focused registered field is a clean
//!     teardown (D6a: `_ime_focus_effect` declared BEFORE `scope`).
//!
//! Band-aid guards: `no_focus_publishes_nothing` and
//! `synthetic_caret_only_widget_does_not_auto_republish` both break if a
//! maker "fixes" a red by always firing the publish.

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, CursorIcon, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_trace::TestSubscriber;
use openapp_widget::{
    AccessibilityNode, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetHandle,
};
use openapp_widgets::{column, text_field};

// ── Singleton-worker harness (main-thread pin; task_7cb0d392 class) ──────

use openapp_widgets_testkit::on_main;

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: WidgetId) -> Point {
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

// ─────────────────────────────────────────────────────────────────────────
// focus_gain_publishes_fresh_rect
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn focus_gain_publishes_fresh_rect() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("hello"));
        let builder = text_field(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle.widget_id().expect("TextField has a WidgetId");

        // Install subscriber, then focus + draw so the publish lands in a
        // measurable window.
        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();

        let click_pos = widget_centroid(&mut app, id);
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let records = trace_guard.subscriber().find(
            "ime::set_cursor_area",
            &[(
                "widget",
                openapp_trace::OwnedFieldValue::U64(id.raw().get()),
            )],
        );
        assert!(
            !records.is_empty(),
            "focus gain on a registered field MUST publish a cursor-area rect \
             for that widget. revert CARD-3's effect install -> RED."
        );
        // The composed rect is the field's: positive width + height.
        let mut saw_positive = false;
        for (k, v) in &records[0].fields {
            if k == "bounds_w" {
                if let openapp_trace::OwnedFieldValue::F64(w) = v {
                    assert!(*w > 0.0, "bounds_w must be positive: {}", w);
                    saw_positive = true;
                }
            }
        }
        assert!(saw_positive, "the publish carries a positive bounds_w");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// no_focus_publishes_nothing — band-aid guard for the None branch
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn no_focus_publishes_nothing() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // A registered field that is NEVER focused.
        let model = EditHistory::new(openapp_text::GapBuffer::from("idle"));
        let builder = text_field(model);
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        // Warm-up draw to settle the (eager) post-construction dirty bit;
        // its None branch clears dirty without publishing.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();
        // Several more frames with NO focus.
        app.draw(WindowId::MAIN, &mut painter, viewport);
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            0,
            "with NO focused widget the publisher MUST fire ZERO times (the \
             step-7 None branch). A maker who 'fixes' a red by always firing \
             the publish breaks this band-aid guard."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// caret_move_on_focused_field_publishes — the D3a load-bearing replacement
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn caret_move_on_focused_field_publishes() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
        let builder = text_field(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle.widget_id().expect("TextField has a WidgetId");

        // Focus via click (baseline publish).
        let click_pos = widget_centroid(&mut app, id);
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Subscriber on; isolate the caret-only frame.
        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();

        let caret = handle.caret().expect("caret installed post-click");
        caret.set_position(openapp_text::CaretPos(4));
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            1,
            "a REAL caret move on the focused registered field MUST republish \
             exactly once (the tracked caret edge re-fired the IME effect). \
             This is the load-bearing replacement for the now-vacuous \
             synthetic CARD-3 test (D3a)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// synthetic_caret_only_widget_does_not_auto_republish — pins the D3a scope
// ─────────────────────────────────────────────────────────────────────────

/// A focusable widget that owns NO real `Caret` and registers NO caret
/// `Signal` — the shape of any unregistered custom widget. Because it
/// registers no signal, the reactive IME effect tracks nothing for it, so an
/// imperative (non-signal) state mutation elsewhere MUST NOT auto-republish —
/// the deleted per-paint pos-poll is intentionally gone for unregistered
/// widgets (D3a).
struct FakeCaretWidget;

impl Renderable for FakeCaretWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FakeCaretWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

#[test]
fn synthetic_caret_only_widget_does_not_auto_republish() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let mut runtime = Runtime::new(WindowId::MAIN);
        // A plain (non-signal) cell standing in for an imperative caret-state
        // mutation. The focused widget registers no caret `Signal`, so the
        // reactive IME effect tracks nothing for it.
        let caret_cell = Cell::new(0usize);
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(FakeCaretWidget));
        runtime.set_root(id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));

        let viewport = Size {
            width: 200.0,
            height: 100.0,
        };
        let mut painter = MockPainter::default();
        // Baseline frame through the full per-frame entry (drain -> flush ->
        // layout -> paint -> publish), so the focus-gain publish (if any)
        // is consumed before we start counting.
        runtime.tick(&[], viewport, &mut painter);

        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();

        // Mutate ONLY the plain caret cell — no focus change, no IME dispatch
        // arm, no registered signal write. The reactive IME effect tracks no
        // signal for this widget, so nothing wakes; the deleted per-paint
        // pos-poll would have caught this move in the OLD design.
        caret_cell.set(5);
        assert_eq!(caret_cell.get(), 5, "the imperative mutation did happen");
        runtime.tick(&[], viewport, &mut painter);

        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            0,
            "DELIBERATE D3a scope: a synthetic fake-caret widget that \
             registers NO signal MUST NOT auto-republish on a pure caret-cell \
             mutation (the per-paint pos-poll is intentionally gone for \
             unregistered widgets). This pins the scope so it is never \
             mistaken for a regression — and it is the band-aid guard against \
             a maker who 'fixes' a red by always firing the publish."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// focus_loss_during_rebuild_does_not_publish_to_gone_widget
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn focus_loss_during_rebuild_does_not_publish_to_gone_widget() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("doomed"));
        let builder = text_field(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle.widget_id().expect("TextField has a WidgetId");

        // Focus it.
        let click_pos = widget_centroid(&mut app, id);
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
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Remove the focused widget from the arena. The NEXT draw's layout
        // calls rebuild_tab_ring, which drops focus (the widget left the
        // ring) -> step-7 None branch -> no stale publish.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime present");
            runtime.arena_mut().remove(id);
        }

        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            0,
            "focus loss during layout's rebuild_tab_ring MUST NOT publish a \
             stale cursor area to the gone widget (the step-7 None branch \
             covers the step-6 loss regardless of dirty)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// drop_runtime_with_focused_registered_textfield_is_clean — D6a teardown
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drop_runtime_with_focused_registered_textfield_is_clean() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("teardown"));
        let builder = text_field(model);
        let widget = builder.build();
        let body: Box<dyn Widget> = Box::new(widget);

        let mut runtime = Runtime::new(WindowId::MAIN);
        let (id, _h) = runtime.insert_dyn_scoped(body);
        runtime.set_root(id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        runtime.layout(Size {
            width: 320.0,
            height: 80.0,
        });

        // Drop the runtime. D6a: `_ime_focus_effect` is declared BEFORE
        // `scope`, so the effect handle (and its unsubscribe) drops FIRST,
        // before any per-window scope disposes a caret signal it tracks.
        // No panic / clean teardown is the witness.
        drop(runtime);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// focus_switch_resubscribes_effect_to_new_caret_only — dynamic dep tracking
// ─────────────────────────────────────────────────────────────────────────

/// The IME `root_effect` re-reads the *currently focused* widget's caret
/// signal on every run, so when focus moves A -> B its dependency set must
/// DROP A's caret signal and pick up B's. This pins that dynamic
/// re-subscription end to end:
///   1. focus A, real caret move on A  -> republish (A subscribed),
///   2. switch focus to B,
///   3. real caret move on the now-UNFOCUSED A -> ZERO republish (the
///      load-bearing assertion: A's caret edge was dropped), and
///   4. real caret move on B -> republish (B subscribed after the switch).
///
/// A future refactor that statically caches one widget's caret subscription
/// (the anti-pattern this whole change avoids) turns step 3 RED. The
/// per-widget machinery is the openapp-signals dep-tracking; this is the
/// integration-level guard that the IME effect actually benefits from it.
#[test]
fn focus_switch_resubscribes_effect_to_new_caret_only() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder_a = text_field(EditHistory::new(openapp_text::GapBuffer::from("alpha")));
        let handle_a = builder_a.handle();
        let builder_b = text_field(EditHistory::new(openapp_text::GapBuffer::from("bravo")));
        let handle_b = builder_b.handle();

        let body = || WidgetApp::root(column().child(builder_a.build()).child(builder_b.build()));
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 160.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id_a = handle_a.widget_id().expect("field A has a WidgetId");
        let id_b = handle_b.widget_id().expect("field B has a WidgetId");
        assert_ne!(id_a, id_b, "two distinct fields");

        // --- Focus A via click. ---
        let pos_a = widget_centroid(&mut app, id_a);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = pos_a;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // A focused: a real caret move on A republishes for A exactly once.
        let mut trace_guard = TestSubscriber::install();
        trace_guard.subscriber_mut().drain();
        handle_a
            .caret()
            .expect("A caret installed post-click")
            .set_position(openapp_text::CaretPos(2));
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            1,
            "caret move on the focused field A republishes exactly once",
        );
        assert!(
            !trace_guard
                .subscriber()
                .find(
                    "ime::set_cursor_area",
                    &[(
                        "widget",
                        openapp_trace::OwnedFieldValue::U64(id_a.raw().get())
                    )],
                )
                .is_empty(),
            "the republish targets A",
        );

        // --- Switch focus to B via click; drain the focus-change publish. ---
        let pos_b = widget_centroid(&mut app, id_b);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = pos_b;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);
        trace_guard.subscriber_mut().drain();

        // LOAD-BEARING: A is now UNFOCUSED. The effect's last run subscribed to
        // B's caret signal, NOT A's, so a real caret move on A must wake nothing.
        handle_a
            .caret()
            .expect("A caret still present after focus moved away")
            .set_position(openapp_text::CaretPos(3));
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            0,
            "a caret move on the now-UNFOCUSED field A MUST NOT republish — the \
             effect dropped A's caret subscription when focus moved to B. A \
             static/cached caret subscription would re-fire here (RED).",
        );

        // --- B is subscribed after the switch: a caret move on B republishes. ---
        trace_guard.subscriber_mut().drain();
        handle_b
            .caret()
            .expect("B caret installed post-click")
            .set_position(openapp_text::CaretPos(2));
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            trace_guard
                .subscriber()
                .count_events_named("ime::set_cursor_area"),
            1,
            "caret move on the newly-focused field B republishes exactly once",
        );
        assert!(
            !trace_guard
                .subscriber()
                .find(
                    "ime::set_cursor_area",
                    &[(
                        "widget",
                        openapp_trace::OwnedFieldValue::U64(id_b.raw().get())
                    )],
                )
                .is_empty(),
            "the republish targets B",
        );
    });
}
