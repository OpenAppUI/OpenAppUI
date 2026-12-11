//! reactive-focus CARD-4 — File 1: caret signal self-registration witness.
//!
//! Each of the 4 caret-owning widgets (`TextField`, `TextArea`,
//! `RichTextArea`, `RichTextField`) gains a `register_drop_targets`
//! override that self-registers its `caret.position_usv()`
//! (`Signal<usize>`) into the arena's `caret_position_registry`, keyed by
//! the canonical `WidgetId`. The runtime's IME focus effect resolves the
//! focused widget's signal via `WidgetArena::caret_position_signal(id)` and
//! reads its edge so the trace shows the caret -> publish causation.
//!
//! These witnesses drive the **production insert path** (`WidgetApp::new`
//! -> `WidgetArena::insert_dyn`, which fires `register_text_model` then
//! `register_drop_targets`) — NOT the `install_caret_for_test` shim, which
//! bypasses both hooks and would never register. After a draw they assert
//! `arena.caret_position_signal(widget_id).is_some()` AND that the registered
//! signal's `.peek()` equals the caret's current USV position.
//!
//! AP#18 revert-replay: reverting the 4 `register_drop_targets` overrides
//! turns each `*_registers_caret_position_signal` test RED (the registry
//! is empty for the canonical id). Reverting CARD-1's `position_usv`
//! mirror leaves the signal pinned at 0 so the `.peek() == position`
//! sub-assertion stays GREEN at 0 (the registration itself is the load
//! here; the value-tracking edge is proven in File 2/3).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_text_area, rich_text_field, text_area, text_field};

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

/// Assert that after a production insert + draw, the focused widget's
/// caret-position signal is registered in the arena keyed by its canonical
/// id, and the registered signal's `.peek()` matches the caret's current
/// USV position.
fn assert_registered(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId, expected_pos: usize) {
    // The registered caret-position handle is a read-only derived projection
    // of the canonical caret Signal; its `.peek()` agrees with a public
    // `set_position` only after derived settlement (docs/selection-text-
    // inventory.md, "Settlement and command semantics": read-only projections
    // "do not synchronously refresh themselves when a source is written …
    // read it after normal derived settlement"). A live IME dispatch settles
    // on its own; a bare `Caret::set_position` in a test does not.
    openapp_signals::SignalRuntime::settle_derived();
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let signal = runtime.arena().caret_position_signal(widget_id);
    assert!(
        signal.is_some(),
        "reactive-focus: caret position signal MUST be registered for the \
         widget's canonical id after the production insert_dyn path \
         (register_drop_targets override). Revert the override -> RED."
    );
    assert_eq!(
        // Lane-A closer: the registered signal is the caret's placement.
        signal.unwrap().peek().usv,
        expected_pos,
        "registered caret signal mirrors the caret's current USV position"
    );
}

#[test]
fn text_field_registers_caret_position_signal() {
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

        let id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        // The caret's USV position is 0 immediately after registration.
        assert_registered(&mut app, id, 0);
    });
}

#[test]
fn text_area_registers_caret_position_signal() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::from("multi\nline"));
        let builder = text_area(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle
            .widget_id()
            .expect("TextArea must have a WidgetId after WidgetApp::new");

        assert_registered(&mut app, id, 0);
    });
}

#[test]
fn rich_text_area_registers_caret_position_signal() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = StyledString::with_text("rich area", RichStyle::default());
        let builder = rich_text_area(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle
            .widget_id()
            .expect("RichTextArea must have a WidgetId after WidgetApp::new");

        assert_registered(&mut app, id, 0);
    });
}

#[test]
fn rich_text_field_registers_caret_position_signal() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = StyledString::with_text("rich field", RichStyle::default());
        let builder = rich_text_field(model);
        let handle = builder.handle();
        let body = || WidgetApp::root(builder.build());
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let id = handle
            .widget_id()
            .expect("RichTextField must have a WidgetId after WidgetApp::new");

        assert_registered(&mut app, id, 0);
    });
}

/// Cross-cutting: after a click-to-focus + a public caret move, the
/// registered signal tracks the moved USV position (proving the registered
/// handle is the LIVE caret signal, not a stale snapshot). Drives only
/// `TextField` (the other 3 share the identical override + CARD-1 helper).
#[test]
fn registered_signal_tracks_public_caret_move() {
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

        let id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        // Focus via click so the caret is the production-installed one.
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

        // Move the caret via the public Caret API (non-IME path).
        let caret = handle.caret().expect("caret installed post-click");
        caret.set_position(openapp_text::CaretPos(3));

        // The registered signal is the SAME signal the caret writes; its
        // peek reflects the moved position WITHOUT another insert.
        assert_registered(&mut app, id, 3);
    });
}
