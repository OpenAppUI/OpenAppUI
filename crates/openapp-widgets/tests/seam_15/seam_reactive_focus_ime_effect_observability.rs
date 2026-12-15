//! reactive-focus CARD-4 — File 2: the GOAL observability witness.
//!
//! GOAL: make the IME cursor-area publisher's focus + caret reads a
//! reactive signal-graph edge (a `root_effect` whose tracked deps include
//! the focused widget's caret signal), so the trace shows the caret ->
//! publish causation rather than a per-paint poll with hand-rolled change
//! detection.
//!
//! **FORBIDDEN — span-presence-only assertion.** "An `effect::run` span is
//! present in the ring" is NOT a valid gate and MUST NOT be used here:
//! `effect::run` is emitted (openapp-signals graph.rs:803) for ANY effect,
//! and the pre-existing `subscribe_theme` effect fires on the first flush
//! of every full `WidgetApp::draw`. So a presence-only assertion is
//! GREEN-on-main even with the IME effect fully reverted. It is band-aid-
//! greenable and is deliberately not used.
//!
//! **The band-aid-immune form — the DELTA SHAPE on a caret-only mutation.**
//! A non-IME caret move (no focus change, no IME dispatch arm) is invisible
//! to the theme effect; it can only cause an `effect::run` re-fire if the
//! IME effect TRACKS the caret signal. So we measure, per frame:
//!   - `effect::run` span count, and
//!   - `ime::set_cursor_area` event count.
//! On a caret-only frame, both must increment iff the IME effect's tracked
//! caret edge exists. WITHOUT the tracked edge (revert CARD-3's install or
//! CARD-4's registration or CARD-1's mirror) the caret-only frame produces
//! NO `effect::run` re-fire delta and NO republish.
//!
//! AP#18 revert-replay:
//!   - revert CARD-4's `register_drop_targets` overrides -> no registered
//!     caret signal -> the effect tracks nothing for this widget -> the
//!     caret-only frame yields effect_delta 0 / publish_delta 0 -> RED.
//!   - revert CARD-3's `install_ime_focus_effect` (stub to no-op) -> no IME
//!     effect at all -> same RED, and the deleted poll cannot republish.
//!   - revert CARD-1's `position_usv` mirror -> the registered signal never
//!     changes on a move -> no re-fire -> RED.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_trace::TestSubscriber;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_field, TextFieldHandle};

// ── Singleton-worker harness (main-thread pin; task_7cb0d392 class) ──────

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

/// Build a focused `TextField`, drive it to steady state, return the app +
/// the handle so the test can drive a non-IME caret move.
fn focused_field(
    viewport: Size,
) -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
    let builder = text_field(model);
    let handle = builder.handle();
    let body = || WidgetApp::root(builder.build());
    let mut app = WidgetApp::new_once(body);

    let mut painter = MockPainter::default();
    app.draw(WindowId::MAIN, &mut painter, viewport);

    let id = handle
        .widget_id()
        .expect("TextField must have a WidgetId after WidgetApp::new");

    // Click to focus (production focus path; installs the production caret).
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

    (app, handle)
}

/// THE GOAL WITNESS. A non-IME caret move on the focused registered field
/// re-fires the IME effect (an `effect::run` delta the theme effect cannot
/// produce on a caret move) AND republishes the cursor area exactly once.
#[test]
fn ime_publish_re_fires_and_republishes_on_caret_only_mutation() {
    on_main(|| {
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let (mut app, handle) = focused_field(viewport);

        // Reach steady state with the focus already settled.
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Install the subscriber AFTER setup so the counts below reflect
        // only the two frames we drive. Drain at each frame boundary.
        let mut trace_guard = TestSubscriber::install();

        // ── Baseline frame: no mutation. ────────────────────────────────
        trace_guard.subscriber_mut().drain();
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let effect_run_count_0 = trace_guard.subscriber().count_spans_named("effect::run");
        let publish_count_0 = trace_guard
            .subscriber()
            .count_events_named("ime::set_cursor_area");

        // ── Caret-only frame: move the caret via the public Caret API
        //    (NO focus change, NO IME dispatch arm). ─────────────────────
        trace_guard.subscriber_mut().drain();
        let caret = handle.caret().expect("caret installed post-click");
        caret.set_position(openapp_text::CaretPos(3));
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let effect_run_count = trace_guard.subscriber().count_spans_named("effect::run");
        let publish_count = trace_guard
            .subscriber()
            .count_events_named("ime::set_cursor_area");

        // (a) The IME effect re-fired on the caret move: at least one MORE
        //     `effect::run` span than the no-mutation baseline. The theme
        //     effect is blind to a caret move, so this delta isolates the
        //     IME effect's TRACKED caret edge — the behavioral consequence
        //     of "the caret read is a signal-graph dep", not a string.
        assert!(
            effect_run_count > effect_run_count_0,
            "reactive-focus GOAL: a caret-only mutation MUST re-fire the IME \
             effect (effect::run delta >= 1). baseline={}, caret-frame={}. \
             Without the tracked caret edge (revert CARD-1/3/4) this delta is \
             0 -> RED. (A span-presence-only check is FORBIDDEN — the theme \
             effect emits effect::run on every full draw.)",
            effect_run_count_0,
            effect_run_count
        );

        // (b) The publisher republished EXACTLY ONCE on the caret-only frame
        //     (the re-fire set dirty; step 7 emitted one fresh rect).
        assert_eq!(
            publish_count - publish_count_0,
            1,
            "reactive-focus GOAL: a caret-only mutation MUST republish the \
             cursor area exactly once. baseline={}, caret-frame={}. The \
             deleted poll is gone; only the tracked caret edge can drive this.",
            publish_count_0,
            publish_count
        );
    });
}
