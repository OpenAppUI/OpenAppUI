//! **Option A — per-window WAKE attribution, generalized to N windows.**
//! INTENTIONAL RED at HEAD (runtime-assertion red, NOT a compile error).
//!
//! # The bug this pins (probe-confirmed against HEAD)
//!
//! A pseudo-state transition (HOVER / ACTIVE / FOCUS) in window A flips an
//! arena pseudo-state bit and calls
//! [`openapp_widget::Runtime::mark_paint_dirty`] (`runtime.rs:2665`), which
//! wakes the framework via the PROCESS-GLOBAL
//! [`openapp_signals::SignalRuntime::mark_pending_paint`] (`runtime.rs:2694`
//! → `signals/runtime.rs:296`). The global `pending_paint` flag carries NO
//! window attribution.
//!
//! `WidgetApp::window_needs_redraw` arm(1) (`app.rs:2115`) reads that ONE
//! global flag:
//!
//! ```ignore
//! if SignalRuntime::has_pending_paint() { return true; }   // arm(1)
//! ```
//!
//! so a pseudo-state event in window A makes `window_needs_redraw(B)` AND
//! `window_needs_redraw(C)` return `true` — every other window is woken into
//! a full unguarded frame even though its arena owns ZERO dirty widgets. On
//! a `NextWake::Soon` wake the platform handler
//! (`openapp-platform/src/app.rs`) fans `request_redraw` to exactly the
//! windows `window_needs_redraw` reports, so B and C each tick a spurious
//! frame. This is the §15.5 no-feedback-loop violation through the WAKE
//! channel, generalized: it is NOT a DevTools special-case — ANY multi-window
//! app suffers it (a hover in one window repaints all the others).
//!
//! NOTE: the SIGNAL-DIRTY arm is ALREADY window-scoped at HEAD — arm(2)
//! (`app.rs:2137`) reads `owner_has_pending_widget_dirty(owner) ||
//! runtime.needs_redraw()`. Only the pseudo-state / `pending_paint` arm(1)
//! is still global. Option A closes arm(1) by switching it to
//! `owner_has_pending_paint(window.raw().get())` (attributing the
//! pending-paint via the dispatch_event `WakeWindowScope`), with a
//! conservative global-broadcast fallback for genuinely-unattributable marks.
//!
//! # Why this is band-aid-immune
//!
//! The witness reads the PRODUCTION wake decision `App::window_needs_redraw`
//! for each window — the exact predicate the platform `Soon` fan-out
//! consults — NOT a per-test flag, NOT a trace proxy, NOT a getter the fix
//! could fake. A record-suppression band-aid cannot satisfy
//! `window_needs_redraw(B) == false`: the only way B reports `false` is for
//! the wake itself to stop being attributed to B at the source.
//!
//! # The arms
//!
//! From a quiesced THREE-window topology (A = MAIN, B, C — each with its own
//! interactive body):
//!
//! - **(1) ISOLATION (RED at HEAD).** A pseudo-state `MouseDown` in window A
//!   must wake ONLY A: `window_needs_redraw(A) == true`,
//!   `window_needs_redraw(B) == false`, `window_needs_redraw(C) == false`.
//!   RED at HEAD because arm(1)'s global `has_pending_paint()` wakes B + C.
//! - **(2) SYMMETRY (RED at HEAD).** Repeat the drive from window B (after a
//!   re-quiesce): a pseudo-state event in B must wake ONLY B — A + C stay
//!   `false`. Proves the isolation is N-window-general, keyed on the opaque
//!   window id, not hard-wired to MAIN.
//! - **(3) NOT BLINDED (anti-false-negative, must stay GREEN).** The window
//!   that DID receive the event (A in arm 1) MUST still be woken — a
//!   per-window-only gate that wrongly drops the pending-paint entirely would
//!   blind A to its own hover/press/focus frame, a worse defect than the
//!   flood. Pinned by asserting `window_needs_redraw(A) == true` in arm 1.
//!
//! DO NOT `#[ignore]` or delete this test. It is an honest RED ship-gate for
//! the Option A per-window-wake fix; greens when arm(1) attributes the
//! pending-paint to its emitting window.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=production-wake-decision-witness;
//! mechanism=App::window_needs_redraw returns true ONLY for the window that
//! emitted a pseudo-state (MouseDown) event, false for the other N-1 windows
//! — drives the real WidgetApp 3-window topology + the production
//! window_needs_redraw predicate (NOT a return-value / getter / span proxy).

#![forbid(unsafe_code)]

use openapp_geo::Point;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, Modifiers, MouseButton, NextWake, Size, WindowConfig, WindowHandle, WindowId,
};
use openapp_signals::SignalRuntime;
use openapp_widget::{Widget, WidgetApp};

// ── Singleton main-thread worker (the SignalRuntime is thread-affine;
//    every body must run on the SAME thread that first touched it). ─────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// No-op painter over a real raster surface — we read the production wake
/// decision, not the pixels.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((320, 240), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Build a production THREE-window topology. Each window's body is an
/// interactive `Text` widget (the keystone-proven pseudo-state target — a
/// `MouseDown` on it flips its ACTIVE bit → `mark_paint_dirty`). Window A is
/// `WindowId::MAIN` (allocated by `WidgetApp::new`); B and C are opened via
/// the production `WindowHandle::open` deferred-creation path.
fn build_three_window_app() -> (WidgetApp, WindowId, WindowId, WindowId) {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _dispatcher = install_production_dispatcher_for_test_support();

    let mut app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::text("window-a body")))
        .with_per_window_body(|_id: WindowId| -> Box<dyn Widget> {
            Box::new(openapp_widgets::text("per-window body"))
        });

    let handle_b =
        WindowHandle::open(WindowConfig::default().title("window-b")).expect("open window B");
    let handle_c =
        WindowHandle::open(WindowConfig::default().title("window-c")).expect("open window C");
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        2,
        "[setup] two non-MAIN windows must be pending after two WindowHandle::open calls"
    );
    for (id, config) in &pending {
        let h = empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }

    let window_a = WindowId::MAIN;
    let window_b = handle_b.id();
    let window_c = handle_c.id();
    assert_ne!(
        window_a, window_b,
        "[setup] A and B must be distinct windows"
    );
    assert_ne!(
        window_b, window_c,
        "[setup] B and C must be distinct windows"
    );
    assert_ne!(
        window_a, window_c,
        "[setup] A and C must be distinct windows"
    );

    // Warmup paint per window so the bodies have layout bounds (so the
    // pseudo-state hit-test below resolves to a real widget).
    let mut p = make_painter();
    app.draw(window_a, &mut p, VIEWPORT);
    app.draw(window_b, &mut p, VIEWPORT);
    app.draw(window_c, &mut p, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(p);

    (app, window_a, window_b, window_c)
}

/// Quiesce all three windows by painting them until the wake decision
/// settles to `Idle` and no window owes a redraw — a clean pre-condition.
fn quiesce(app: &mut WidgetApp, a: WindowId, b: WindowId, c: WindowId) {
    for _ in 0..4 {
        let mut p = make_painter();
        app.draw(a, &mut p, VIEWPORT);
        app.draw(b, &mut p, VIEWPORT);
        app.draw(c, &mut p, VIEWPORT);
        let _ = openapp_paint::test_support::drain_test_painter(p);
    }
}

/// Assert the topology is fully quiescent: `about_to_wait() == Idle`,
/// `has_pending() == false`, and NO window owes a redraw.
fn assert_quiescent(app: &mut WidgetApp, a: WindowId, b: WindowId, c: WindowId, phase: &str) {
    let wake = app.about_to_wait();
    let pending = SignalRuntime::has_pending();
    let (ra, rb, rc) = (
        app.window_needs_redraw(a),
        app.window_needs_redraw(b),
        app.window_needs_redraw(c),
    );
    eprintln!(
        "WITNESS [{phase}] quiescent: wake={wake:?} has_pending={pending} \
         needs_redraw A={ra} B={rb} C={rc}"
    );
    assert!(
        matches!(wake, NextWake::Idle),
        "[setup/{phase}] from a quiesced 3-window topology about_to_wait() must be \
         Idle (got {wake:?}); the arms below measure the wake CAUSED by the event"
    );
    assert!(
        !ra && !rb && !rc,
        "[setup/{phase}] no window may owe a redraw when quiescent \
         (A={ra} B={rb} C={rc})"
    );
}

// ════════════════════════════════════════════════════════════════════════
//  The witness — N=3 wake isolation (process-per-test under nextest so the
//  process-global SignalRuntime pending state is clean).
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** A pseudo-state event in one window must wake ONLY that
/// window, never the other N-1 windows. RED at HEAD because
/// `window_needs_redraw` arm(1) reads the process-global `has_pending_paint()`
/// (set by ANY window's `mark_paint_dirty`), so a `MouseDown` in window A
/// wakes B and C too. GREEN when Option A attributes the pending-paint to its
/// emitting window (arm(1) → `owner_has_pending_paint(window)`).
#[test]
fn pseudo_state_event_wakes_only_its_own_window_across_three_windows() {
    on_main(|| {
        let (mut app, a, b, c) = build_three_window_app();

        // ── ARM 1: a pseudo-state MouseDown in window A. ──
        quiesce(&mut app, a, b, c);
        assert_quiescent(&mut app, a, b, c, "arm1-pre");

        // A MouseDown on A's body flips its ACTIVE pseudo-state bit →
        // Runtime::mark_paint_dirty → SignalRuntime::mark_pending_paint (the
        // GLOBAL wake). This is the exact channel a per-window gate must
        // attribute to window A and NOT broadcast to B + C.
        let _ = app.on_event(a, &{
            let __w606_input_0 = 20.0;
            let __w606_input_1 = 20.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        let wake_after = app.about_to_wait();
        let (ra, rb, rc) = (
            app.window_needs_redraw(a),
            app.window_needs_redraw(b),
            app.window_needs_redraw(c),
        );
        eprintln!(
            "WITNESS ARM1 after MouseDown(A): wake={wake_after:?} \
             needs_redraw A={ra} B={rb} C={rc} \
             has_pending_paint={}",
            SignalRuntime::has_pending_paint(),
        );

        // (3) NOT BLINDED — the window that received the event MUST wake.
        assert!(
            ra,
            "anti-false-negative: a pseudo-state MouseDown in window A MUST mark \
             A as needing a redraw — window_needs_redraw(A) returned {ra}. The fix \
             must attribute the pending-paint to its emitting window, not drop it \
             (dropping it would blind A to its own hover/press/focus frame — a \
             worse defect than the flood)."
        );

        // (1) ISOLATION — the OTHER windows must NOT wake. RED at HEAD.
        assert!(
            !rb,
            "OPTION A wake-isolation BINDING (band-aid-immune): a pseudo-state \
             event in window A must NOT wake window B — window_needs_redraw(B) \
             returned {rb}. At HEAD `window_needs_redraw` arm(1) (app.rs:2115) \
             reads the process-GLOBAL `SignalRuntime::has_pending_paint()`, which \
             A's `mark_paint_dirty` set, so B is spuriously woken into a full \
             unguarded frame. The fix attributes the pending-paint to its emitting \
             window (arm(1) → owner_has_pending_paint(window))."
        );
        assert!(
            !rc,
            "OPTION A wake-isolation BINDING (band-aid-immune): a pseudo-state \
             event in window A must NOT wake window C — window_needs_redraw(C) \
             returned {rc}. Same global-`pending_paint` root cause as B; this third \
             window proves the leak is N-window-general, not a 2-window artifact."
        );

        // ── ARM 2: SYMMETRY — repeat the drive from window B. ──
        quiesce(&mut app, a, b, c);
        assert_quiescent(&mut app, a, b, c, "arm2-pre");

        let _ = app.on_event(b, &{
            let __w606_input_0 = 20.0;
            let __w606_input_1 = 20.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let (ra2, rb2, rc2) = (
            app.window_needs_redraw(a),
            app.window_needs_redraw(b),
            app.window_needs_redraw(c),
        );
        eprintln!("WITNESS ARM2 after MouseDown(B): needs_redraw A={ra2} B={rb2} C={rc2}");

        assert!(
            rb2,
            "anti-false-negative (symmetry): a pseudo-state MouseDown in window B \
             MUST mark B as needing a redraw — got {rb2}."
        );
        assert!(
            !ra2,
            "OPTION A wake-isolation (symmetry, band-aid-immune): a pseudo-state \
             event in window B must NOT wake window A — window_needs_redraw(A) \
             returned {ra2}. Proves the per-window attribution is keyed on the \
             opaque window id, not hard-wired to MAIN."
        );
        assert!(
            !rc2,
            "OPTION A wake-isolation (symmetry, band-aid-immune): a pseudo-state \
             event in window B must NOT wake window C — window_needs_redraw(C) \
             returned {rc2}."
        );
    });
}
