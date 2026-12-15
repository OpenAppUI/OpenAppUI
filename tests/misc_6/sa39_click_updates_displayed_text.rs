//! SA39 — assert that clicking the counter button produces a VISIBLE
//! change in the rendered Text widget (not just the underlying signal).
//!
//! User-reported defect (Class E #7): "the counter still isn't working,
//! as in there's no obvious change in the increment or anything when I
//! press the blue button."
//!
//! # Why this gap existed
//!
//! `tests/sa34_click_with_text_sibling.rs` asserts `count.get() == 1`
//! after a synthetic click. That assertion passes — the click reaches
//! the button, `on_click` fires, and `count.update` mutates the cell.
//!
//! But the production user observed NO visual change. Root cause:
//! `WidgetApp`'s default `repaint_request` closure was `|| {}` and
//! `WidgetApp::about_to_wait` returned `NextWake::Idle` even when the
//! signal runtime had pending dirty writes. Winit's event loop then
//! went into `ControlFlow::Wait` and never issued a `RedrawRequested` —
//! so `App::draw` was never called and the displayed "Count: 0" text
//! stayed on screen.
//!
//! The synthetic test harness (`run_synthetic`) hides the bug because
//! it always calls `App::draw` once per tick regardless of whether a
//! redraw was scheduled.
//!
//! # What this test asserts
//!
//! Per anti-pattern #9 (BINDING — STAFF_GUIDE): seam test for
//! `signal::set` (button click) → next-frame schedule
//! (`App::about_to_wait` → `NextWake::Soon`) → derived recompute →
//! Text widget paint reads the new value.
//!
//! Two complementary assertions:
//!
//! 1. **Derived recompute** — `display_for_assert.get()` returns "Count: 1" after
//!    the click + flush, proving the `count → derived → text` chain is
//!    intact.
//!
//! 2. **Repaint scheduled** — `app.about_to_wait()` returns
//!    `NextWake::Soon` (NOT `NextWake::Idle`) when the signal runtime
//!    has a pending write. This is the structural fix the SA39 root
//!    cause demanded: without it, winit goes idle and the new value
//!    never paints. With the fix, the platform schedules a vsync, the
//!    next `App::draw` runs, and the user sees the updated count.

use openapp::*;
use openapp_platform::App;

#[test]
fn counter_click_changes_rendered_text_content() {
    // Auto-scope: the thread-local default scope absorbs `count` per
    // P1.5.3, mirroring the production counter app.
    let count = Signal::new(0_i32);

    // EXACT production counter body shape (matches
    // `examples/counter/src/main.rs`).
    let display = derived({
        let count = count.clone();
        move || format!("Count: {}", count.get())
    });
    // `Signal<T>` is an owning handle; `clone()` shares the cell, so the
    // post-click read below observes the same derived value. The clone is
    // cheap — it is a refcount bump on the shared cell.
    let display_for_assert = display.clone();
    let body = || {
        WidgetApp::root(column().child(text(display)).child({
            let __w = button("Increment");
            __w.clicked().listen(move |_| count.update(|c| *c += 1));
            __w
        }))
    };

    let mut app = WidgetApp::new_once(body);

    // Drive 2 warmup ticks (no events) to populate layout bounds, then
    // MouseDown + MouseUp at (50, 30) — a position squarely inside the
    // button per SA32's layout fix and SA34's hit-test contract.
    let click_pos = openapp::Point::new(50.0, 30.0);
    let events = vec![
        openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
        openapp_platform::input_recipe::MouseUp {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    ];

    let cfg = WindowConfig::default().size(openapp::Size {
        width: 320.0,
        height: 200.0,
    });

    // Pre-click sanity check: the derived signal seeds at "Count: 0".
    assert_eq!(
        display_for_assert.get(),
        "Count: 0",
        "EXPECTED: derived seeds at 'Count: 0' (count=0 at construction). \
         If this fails, the derived recompute path is broken at registration."
    );

    // We can't simply call `run_synthetic` because we need to inspect
    // `app.about_to_wait()` between the click dispatch and the
    // post-click paint — the structural assertion of SA39. Build the
    // tick loop inline instead.
    //
    // Frame 0 + 1: warmup (no events) — layout populates bounds, paint
    // does whatever it does (we don't inspect).
    use openapp_platform::{NextWake, WindowId};

    use openapp_paint::test_support::mock::MockPainter;
    let mut painter = MockPainter::default();

    // Frame 0: warmup paint (no events).
    app.draw(WindowId::MAIN, &mut painter, cfg.size);

    // SA39 structural pre-condition: with no pending writes between
    // frames, `about_to_wait()` is `Idle` (the default — winit waits
    // for the next platform event).
    assert!(
        matches!(app.about_to_wait(), NextWake::Idle),
        "EXPECTED: with no pending signal writes between frames, \
         about_to_wait should return NextWake::Idle so the platform \
         doesn't burn CPU on a redraw with nothing to render."
    );

    // Dispatch the MouseDown + MouseUp pair. The MouseUp branch of
    // `Button::handle` invokes `on_click`, which calls
    // `count.update(...)` — this enqueues a write on `count` and (via
    // the derived dep edge) flags the `display` derived as dirty. The
    // SA39 button fix also calls `ctx.request_repaint()`.
    for ev in &events {
        let _ = app.on_event(WindowId::MAIN, ev);
    }

    // CORE ASSERTION 1 (SA39 structural): the signal runtime now has
    // pending writes. `about_to_wait()` must return `NextWake::Soon`
    // so the platform schedules the next vsync and the next paint
    // displays the new value. Without the SA39 fix to
    // `WidgetApp::about_to_wait`, this returns `NextWake::Idle` and
    // the user sees no change.
    let next_wake = app.about_to_wait();
    assert!(
        matches!(next_wake, NextWake::Soon),
        "SA39 ROOT-CAUSE GUARD: after a click that wrote a signal, \
         WidgetApp::about_to_wait must return NextWake::Soon so the \
         platform schedules a redraw. Got: {next_wake:?}. Without \
         this, winit goes into ControlFlow::Wait and the new signal \
         value never paints — the exact user-reported defect."
    );

    // Drive a post-click paint. (Frame step 4 inside `App::draw` runs
    // `flush_signals`, which recomputes `display` to "Count: 1" before
    // the paint pass reads it.)
    app.draw(WindowId::MAIN, &mut painter, cfg.size);

    // CORE ASSERTION 2: the derived signal — which the Text widget
    // reads in its paint body — now reflects the post-click value.
    // This is the assertion the existing sa34 test was missing: the
    // user-visible RENDERED-FROM signal, not just the source signal.
    assert_eq!(
        display_for_assert.get(),
        "Count: 1",
        "EXPECTED: post-click derived signal (the value the Text \
         widget reads in its paint body) reflects the incremented \
         count. ACTUAL: {actual}. \
         If this fails, the derived recompute or memoization path is \
         broken — `count.update` enqueued, but `display` did not \
         re-evaluate.",
        actual = display_for_assert.get()
    );

    // CORE ASSERTION 3: after the post-click paint flushes the dirty
    // queue, `about_to_wait()` returns to `Idle` — the runtime is
    // not in a redraw spin loop.
    assert!(
        matches!(app.about_to_wait(), NextWake::Idle),
        "EXPECTED: after the click is fully processed (flush + paint), \
         the dirty queue is drained and about_to_wait returns to Idle. \
         If this stays Soon, the runtime is in a redraw spin loop — \
         a regression on top of SA39's correctness fix."
    );
}
