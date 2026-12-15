//! §3.10 CONFORMANCE — Seam-map row 10: "Signal write → widget repaint
//! visible content".
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)",
//! row 10.
//!
//! DOC-CLAIMED CONTRACT (row 10 test-type column): "structural
//! assertion: `App::about_to_wait` returns `NextWake::Soon` when
//! `SignalRuntime::has_pending()`". Producer: `Signal::set` /
//! `Signal::update`; consumer: the text widget paint reads the new
//! value.
//!
//! This is the cross-crate scheduling seam that makes reactivity
//! observable: openapp-signals (the pending-write queue) → openapp-
//! widget (`WidgetApp::about_to_wait`) → openapp-platform (`NextWake`).
//! Without `Soon`, winit goes idle and the new value never repaints.
//!
//! The conformance assertion is the doc's structural one, exercised
//! through the real `WidgetApp` consumer (NOT a hand-built mock): a
//! signal write must flip the wake hint to `Soon`, and a drained queue
//! must return it to `Idle`.

use openapp::*;
use openapp_paint::test_support::MockPainter;
use openapp_platform::{App, NextWake};

/// Row 10 — DOC FEATURE: "`App::about_to_wait` returns `NextWake::Soon`
/// when `SignalRuntime::has_pending()`". A `Signal::update` from inside
/// a widget event handler enqueues a pending write; the very next
/// `about_to_wait` poll MUST return `Soon` so the platform schedules
/// the repaint. After the runtime drains the queue, it MUST return to
/// `Idle`.
///
/// CONFORMANT → GREEN. `WidgetApp::about_to_wait` at
/// `crates/openapp-widget/src/app.rs:1481` returns `NextWake::Soon`
/// iff `SignalRuntime::has_pending()` (app.rs:1599-1602).
#[test]
fn s10_signal_write_flips_about_to_wait_to_soon_then_back_to_idle() {
    let count = Signal::new(0_i32);
    let display = derived({
        let count = count.clone();
        move || format!("Count: {}", count.get())
    });
    let body = || {
        WidgetApp::root(column().child(text(display)).child({
            let __w = button("Increment");
            __w.clicked().listen(move |_| count.update(|c| *c += 1));
            __w
        }))
    };

    let mut app = WidgetApp::new_once(body);

    // Drive warmup ticks (no events) so layout bounds exist before the
    // click hit-tests against the button. Like `run_synthetic`, we route
    // straight to MAIN via on_event/draw — the WidgetApp lazily creates
    // the MAIN runtime on first touch (no window_created needed). Per the
    // SA39 carrier, layout bounds must be populated by a couple of draw
    // passes before a MouseDown can resolve onto the button leaf.
    for _ in 0..3 {
        let mut painter = MockPainter::new();
        app.draw(WindowId::MAIN, &mut painter, cfg_size());
    }

    // Quiescent baseline: with no pending signal writes the wake hint
    // is `Idle` (the platform waits for the next OS event).
    {
        let mut stopped = false;
        for i in 0..16 {
            if matches!(app.about_to_wait(), NextWake::Idle) {
                assert!(i + 1 < 16, "signal cascade reached its bound");
                stopped = true;
                break;
            }
            let mut painter = MockPainter::new();
            app.draw(WindowId::MAIN, &mut painter, cfg_size());
        }
        assert!(stopped, "signal cascade never reached Idle");
    }
    assert!(
        matches!(app.about_to_wait(), NextWake::Idle),
        "ARCH §3.10 row 10: with no pending signal writes, WidgetApp::about_to_wait \
         MUST return NextWake::Idle (got {:?})",
        app.about_to_wait()
    );

    // Producer: dispatch a real click that runs the on_click handler,
    // which calls `count.update(...)` — enqueuing a pending write.
    let click = Point::new(50.0, 30.0);
    app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseDown {
            pos: click,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::MouseUp {
            pos: click,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );

    // Consumer/seam: the pending write MUST flip the wake hint to Soon.
    let next = app.about_to_wait();
    assert!(
        matches!(next, NextWake::Soon),
        "ARCH §3.10 row 10: after a Signal::update from a widget handler, \
         WidgetApp::about_to_wait MUST return NextWake::Soon so the platform \
         schedules the repaint (got {next:?})"
    );

    // After the runtime drains the dirty queue, the hint returns to
    // Idle — the seam is edge-triggered, not stuck-on.
    {
        let mut stopped = false;
        for i in 0..16 {
            if matches!(app.about_to_wait(), NextWake::Idle) {
                assert!(i + 1 < 16, "signal cascade reached its bound");
                stopped = true;
                break;
            }
            let mut painter = MockPainter::new();
            app.draw(WindowId::MAIN, &mut painter, cfg_size());
        }
        assert!(stopped, "signal cascade never reached Idle");
    }
    assert!(
        matches!(app.about_to_wait(), NextWake::Idle),
        "ARCH §3.10 row 10: once the pending queue is drained, about_to_wait \
         MUST return to NextWake::Idle (got {:?})",
        app.about_to_wait()
    );
}

// Tick the app until its wake hint settles to `Idle` (bounded), so the
// next assertion starts from a quiescent baseline. Mirrors the SA39
// carrier's inline drain loop.
// w6-06b5: explicit per-window live loop samples preserve the wake/paint ordering.

fn cfg_size() -> Size {
    Size {
        width: 320.0,
        height: 200.0,
    }
}
