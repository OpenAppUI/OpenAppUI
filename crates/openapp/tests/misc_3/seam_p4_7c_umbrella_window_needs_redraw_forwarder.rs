//! **P4.7c anti-false-green ship-gate — the UMBRELLA `openapp::WidgetApp`
//! must forward `App::window_needs_redraw` to its inner
//! `openapp_widget::WidgetApp` (the per-window wake gate, Option A).**
//!
//! # The production bug this witness pins (and why every existing test missed it)
//!
//! `openapp::WidgetApp` (`crates/openapp/src/widget_app.rs`) is NOT a re-export
//! of `openapp_widget::WidgetApp` — it is a NEWTYPE wrapper (`self.inner`). It
//! implements `openapp_platform::App` by forwarding each trait method to
//! `self.inner`. The inner type carries the P4.7c Option A per-window wake
//! override (`openapp_widget/src/app.rs:2118` — `window_needs_redraw` returns
//! `false` for a window that owns no pending paint + no dirty widgets +
//! nothing animating). The `App` trait's DEFAULT `window_needs_redraw`
//! (`openapp-platform/src/app.rs:237`) returns `true` UNCONDITIONALLY.
//!
//! If the umbrella's `impl App for WidgetApp` does NOT explicitly forward
//! `window_needs_redraw`, the always-`true` trait DEFAULT shadows the inner
//! override for EVERY real binary (every app + the counter use
//! `openapp::WidgetApp`). That is exactly the regression the live-debug pass
//! found: the per-window wake gate was DEAD in production since the
//! flameflood/storm fixes, because the keystone witness
//! (`openapp-devtools/tests/p4_7c_redx_cross_window_spurious_wake.rs`) drives
//! the INNER `openapp_widget::WidgetApp` directly — so it false-greened the
//! umbrella forwarder for the whole project.
//!
//! This witness closes that gap: it exercises `window_needs_redraw` THROUGH the
//! umbrella `openapp::WidgetApp` (the type production runs), NOT the inner type.
//!
//! # The litmus (band-aid-immune / anti-false-green)
//!
//! Mentally revert the forwarder at `crates/openapp/src/widget_app.rs` (delete
//! the `fn window_needs_redraw(&self, window) { self.inner.window_needs_redraw(
//! window) }` arm of `impl App for openapp::WidgetApp`). With it gone the trait
//! DEFAULT runs and `window_needs_redraw` returns `true` for ANY window —
//! including a quiescent MAIN and an inspected MAIN whose only owed paint lives
//! in a SECOND window. Both arms below then go RED:
//!
//! - **ARM A (quiescent → false).** After quiescing a freshly-constructed
//!   `openapp::WidgetApp` (clean arena, no pending paint, nothing animating),
//!   `app.window_needs_redraw(MAIN)` MUST be `false`. The platform default
//!   returns `true` — so this alone catches a missing forwarder.
//! - **ARM B (per-window discrimination).** Drive a REAL reactive mutation in a
//!   SECOND window ONLY (a `MouseDown` flipping pseudo-state →
//!   `Runtime::mark_paint_dirty`, attributed to the second window under
//!   `dispatch_event`'s `WakeWindowScope`). Through the umbrella,
//!   `window_needs_redraw(SECOND)` MUST be `true` (it owes the frame) while
//!   `window_needs_redraw(MAIN)` MUST be `false` (it owes nothing). The trait
//!   default cannot DISCRIMINATE — it returns `true` for both — so the
//!   `MAIN == false` half is the load-bearing forwarder pin and the
//!   `SECOND == true` half is the anti-over-correction pin.
//!
//! A record-suppression / getter band-aid cannot satisfy these: the assertions
//! read the production `App::window_needs_redraw` decision on the UMBRELLA type
//! directly, the same call the platform handler makes on a `NextWake::Soon`
//! wake.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=production-wake-decision-witness;
//! mechanism=`openapp::WidgetApp` (umbrella newtype) forwards
//! `App::window_needs_redraw` to `self.inner` so the P4.7c Option A per-window
//! wake gate is LIVE for production binaries (not shadowed by the always-true
//! `App::window_needs_redraw` trait default).

#![forbid(unsafe_code)]

use openapp::{App, NextWake, Point, Size, WidgetApp, WidgetId, WindowConfig, WindowId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalRuntime;
use std::num::NonZeroU64;

// ───────────────────────────────────────────────────────────────────────
// Single-threaded worker harness — mirrors
// `crates/openapp/tests/seam_widget_app_new_auto_installs_default_factories.rs`.
// `openapp-signals::SignalRuntime` asserts single-thread affinity (ARCH §4.3);
// cargo runs tests on multiple threads, so each test routes its body through a
// stable worker thread to keep `WidgetApp::new` (which constructs a
// `SignalScope` transitively) + every signal touch on one thread.
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

/// Viewport for the headless windows — big enough that the `Button` body lays
/// out a hit-testable rect at the top-left so a `MouseDown@(40,40)` lands on a
/// pseudo-state-bearing widget.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// No-op painter over a real raster surface; the witness reads the production
/// `window_needs_redraw` DECISION, not pixels. `build_test_painter` is the
/// cross-crate `__test-support` seam (mirrors the devtools keystone helper).
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((600, 400), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Draw `window` once through the umbrella's `App::draw` (constructs + drains a
/// test-mode Skia painter — the production frame shape).
fn draw_window(app: &mut WidgetApp, window: WindowId) {
    let mut p = make_painter();
    app.draw(window, &mut p, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(p);
}

/// Count widgets in `window`'s arena carrying a paint/layout dirty bit, read
/// through the public `arena.dirty_bits_for(id)` accessor (no internal state).
fn dirty_widget_count(app: &WidgetApp, window: WindowId) -> usize {
    let runtime = app
        .inner()
        .runtime(window)
        .expect("runtime registered for window");
    let arena = runtime.arena();
    let mut total = 0usize;
    for raw in 1..=arena.len() as u64 {
        let Some(nz) = NonZeroU64::new(raw) else {
            continue;
        };
        if let Some(bits) = arena.dirty_bits_for(WidgetId::from_raw(nz)) {
            if bits.paint_dirty() || bits.layout_dirty() {
                total += 1;
            }
        }
    }
    total
}

/// Build a TWO-WINDOW production topology on the UMBRELLA `openapp::WidgetApp`:
/// MAIN hosts a `Button` body; a SECOND window hosts its own `Button` body (via
/// `with_per_window_body`). Both windows are registered through the production
/// `App::window_created` hook and warmed with one draw each so layout exists.
fn build_two_window_app() -> (WidgetApp, WindowId, WindowId) {
    openapp_platform::window::take_open_window_request_count_for_test_support();
    let _dispatcher = install_production_dispatcher_for_test_support();

    // A real interactive widget so the second-window MouseDown in ARM B flips a
    // PRESS pseudo-state → `Runtime::mark_paint_dirty` (the per-window owed-paint
    // channel Option A attributes to the firing window).
    let main_body = || WidgetApp::root(openapp::button("main"));
    let mut app = WidgetApp::new(main_body).with_per_window_body(
        |_id: WindowId| -> Box<dyn openapp::Widget> { Box::new(openapp::button("second")) },
    );

    // Allocate + register the SECOND window's per-window Runtime via the
    // production `App::window_created` hook ALONE (mirrors the platform's
    // window-open path + the devtools keystone's `build_two_window_inspector`).
    //
    // We deliberately do NOT call `create_window` here: `create_window` inserts
    // the per-window Runtime, after which `window_created` sees
    // `runtime_was_present == true` and SKIPS the `with_per_window_body` factory
    // mount (openapp-widget/src/app.rs:2336) — leaving the second window's arena
    // EMPTY. The platform never double-allocates a window this way; it pre-
    // allocates the id (here a fresh NonZeroU64) and calls `window_created` once,
    // which both allocates the Runtime AND runs the per-window body factory.
    let second = WindowId::from_raw(NonZeroU64::new(2).expect("2 is non-zero"));
    assert_ne!(
        second,
        WindowId::MAIN,
        "the second window must be distinct from MAIN"
    );
    let handle = empty_window_handle_for_test_support(second);
    app.window_created(second, &WindowConfig::default(), &handle);
    assert!(
        app.inner().runtime(second).is_some(),
        "window_created must register the second window's per-window runtime"
    );
    assert!(
        !app.inner()
            .runtime(second)
            .expect("second runtime")
            .arena()
            .is_empty(),
        "[setup] window_created must run the with_per_window_body factory so the \
         second window's arena holds the button body (got an empty arena — the \
         factory was skipped)"
    );

    // Warmup paint per window so each arena has laid-out, hit-testable widgets.
    draw_window(&mut app, WindowId::MAIN);
    draw_window(&mut app, second);

    (app, WindowId::MAIN, second)
}

/// Quiesce both windows by pumping the PRODUCTION wake decision until
/// `about_to_wait()` settles to `Idle` and no widget is dirty. Each round drives
/// `about_to_wait` (consuming any scheduled wake / DevTools ring-wake epoch) and
/// draws every window the per-window gate currently selects — exactly the
/// `about_to_wait → window_needs_redraw → draw` fan-out the real event loop runs.
/// Bounded so a non-settling bug fails loudly instead of hanging.
fn quiesce(app: &mut WidgetApp, main: WindowId, second: WindowId) {
    for _ in 0..16 {
        if app.window_needs_redraw(main) {
            draw_window(app, main);
        }
        if app.window_needs_redraw(second) {
            draw_window(app, second);
        }
        if matches!(app.about_to_wait(), NextWake::Idle) {
            return;
        }
    }
    panic!(
        "[setup] the two-window umbrella topology never settled to NextWake::Idle \
         within the bounded quiesce loop (last wake = {:?})",
        app.about_to_wait()
    );
}

// ════════════════════════════════════════════════════════════════════════
//  ARM A — quiescent MAIN through the UMBRELLA must NOT need a redraw.
//  (The `App::window_needs_redraw` trait DEFAULT returns true — so a missing
//   umbrella forwarder makes this RED.)
// ════════════════════════════════════════════════════════════════════════

#[test]
fn umbrella_window_needs_redraw_is_false_for_quiescent_main() {
    on_worker(|| {
        let (mut app, main, second) = build_two_window_app();
        quiesce(&mut app, main, second);

        let wake = app.about_to_wait();
        let main_wake = app.window_needs_redraw(main);
        let main_dirty = dirty_widget_count(&app, main);
        eprintln!(
            "WITNESS ARM_A quiescent: about_to_wait={wake:?} \
             window_needs_redraw(MAIN)={main_wake} main_dirty_widgets={main_dirty}"
        );

        assert!(
            matches!(wake, NextWake::Idle),
            "[setup] from a quiesced topology about_to_wait() must be Idle (got {wake:?})"
        );
        assert_eq!(
            main_dirty, 0,
            "[setup] quiescent MAIN must own zero dirty widgets (got {main_dirty})"
        );

        // THE FORWARDER PIN. The inner `openapp_widget::WidgetApp::window_needs_redraw`
        // returns false for a quiescent window; the `App` trait default returns
        // true. Reading the UMBRELLA's decision proves it routes to the inner
        // override — revert the forwarder and the always-true default makes this RED.
        assert!(
            !main_wake,
            "UMBRELLA FORWARDER BINDING: `openapp::WidgetApp::window_needs_redraw(MAIN)` \
             returned {main_wake} for a QUIESCENT window. The umbrella newtype must \
             forward `App::window_needs_redraw` to `self.inner` (the P4.7c Option A \
             per-window wake gate). Without the explicit forward the always-`true` \
             `App::window_needs_redraw` trait default shadows the inner override — the \
             exact production regression that silently re-enabled cross-window spurious \
             wakes for every binary built on `openapp::WidgetApp`."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  ARM B — per-window DISCRIMINATION through the UMBRELLA: a real mutation in
//  the SECOND window must wake ONLY the second window. The trait default
//  cannot discriminate (returns true for both), so `MAIN == false` is the
//  forwarder pin and `SECOND == true` is the anti-over-correction pin.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn umbrella_window_needs_redraw_discriminates_per_window() {
    on_worker(|| {
        let (mut app, main, second) = build_two_window_app();
        quiesce(&mut app, main, second);

        // Pre-condition: both windows quiescent through the umbrella.
        assert!(
            !app.window_needs_redraw(main) && !app.window_needs_redraw(second),
            "[setup] both windows must be quiescent before the second-window mutation \
             (MAIN={}, SECOND={})",
            app.window_needs_redraw(main),
            app.window_needs_redraw(second),
        );

        // Drive a REAL reactive mutation in the SECOND window ONLY: a MouseDown
        // flips the button's PRESS pseudo-state → `Runtime::mark_paint_dirty`,
        // attributed to the SECOND window under `dispatch_event`'s WakeWindowScope.
        let _ = app.on_event(second, &{
            let __w606_input_0 = 40.0;
            let __w606_input_1 = 40.0;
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

        let main_wake = app.window_needs_redraw(main);
        let second_wake = app.window_needs_redraw(second);
        let main_dirty = dirty_widget_count(&app, main);
        let has_pending = SignalRuntime::has_pending();
        eprintln!(
            "WITNESS ARM_B after-SECOND-mutation: window_needs_redraw(MAIN)={main_wake} \
             window_needs_redraw(SECOND)={second_wake} main_dirty_widgets={main_dirty} \
             has_pending={has_pending}"
        );

        // The second window owes the frame — it must be woken (no over-correction).
        assert!(
            second_wake,
            "UMBRELLA FORWARDER (no over-correction): a REAL MouseDown in the SECOND \
             window must mark it as needing a redraw through the umbrella — \
             `window_needs_redraw(SECOND)` returned {second_wake}. The forwarded inner \
             gate attributes the owed paint to the firing window (Option A)."
        );

        // THE LOAD-BEARING FORWARDER PIN. MAIN owns nothing dirty — only the inner
        // per-window gate returns false for it. The trait default would return true
        // (it cannot tell the windows apart), so a missing forwarder makes this RED.
        assert!(
            !main_wake,
            "UMBRELLA FORWARDER BINDING (per-window discrimination): after a mutation in \
             the SECOND window ONLY, `openapp::WidgetApp::window_needs_redraw(MAIN)` \
             returned {main_wake}. MAIN owns zero dirty widgets and owes no frame, so the \
             forwarded inner Option-A gate must report false. The always-`true` `App` \
             trait default cannot discriminate between windows — it would wake MAIN \
             spuriously. This is the cross-window flood the umbrella forwarder closes."
        );
        assert_eq!(
            main_dirty, 0,
            "the SECOND-window mutation must leave MAIN's arena with zero dirty widgets \
             (got {main_dirty}) — the write targets the second window's widgets only."
        );
    });
}
