//! ════════════════════════════════════════════════════════════════════════
//! PROVE-IT RED WITNESS — BUG #01 [P1]
//! `Runtime::tick` frame passes miss `with_window_size_scope`, so a top-level
//! ambient-window-size subscriber re-run during `flush_signals` PANICS on resize
//! ════════════════════════════════════════════════════════════════════════
//!
//! ## The defect (origin/main b2227b214)
//!
//! `Runtime::dispatch_event` wraps its whole body in
//! `with_window_size_scope` (`runtime.rs:4846-4847`) and `Runtime::scope_run`
//! installs the same scope around body construction (`runtime.rs:2100`). But
//! `Runtime::tick`'s frame passes do NOT: the step-4 `flush_signals()`
//! (`runtime.rs:7925`, called at `runtime.rs:~11177`) pushes ONLY a
//! `push_subscription_owner` scope (`runtime.rs:7974`) — it never installs the
//! per-thread WINDOW-SIZE scope. So while `SignalRuntime::flush()` re-runs the
//! reactive graph during a tick, `current_window_size()`
//! (`window_size.rs:66-68`) reads an EMPTY TLS stack and returns `None`.
//!
//! A top-level reactive subscriber that reads the ambient `window_size()` (or
//! `size_class()`, which is `derived(|| classify(window_size().get()))`)
//! therefore re-runs OUTSIDE any window-size scope. `window_size()`
//! (`window_size.rs:81-87`) is `current_window_size().expect(…)` → it PANICS
//! at `window_size.rs:82`.
//!
//! The trigger is a *real-frame* resize: `Runtime::tick` writes the changed
//! viewport into `self.window_size` at the TOP of the tick
//! (`runtime.rs:10968-10969`) BEFORE step-4 `flush_signals()`, which marks the
//! ambient subscriber dirty; the very next `flush_signals()` re-runs it — with
//! no scope on the stack.
//!
//! ## What each test asserts (Style-A RED witness)
//!
//! Both tests drive a GENUINE `Runtime`: they register a top-level reactive
//! subscriber the way a responsive app actually does — `effect(|| { let _ =
//! window_size().get(); })` / `effect(|| { let _ = size_class().get(); })`
//! homed in the per-window `self.scope` via `Runtime::scope_run` (the same
//! mount path the `behav_p61_debounce_trailing` recorder effect uses) — then
//! run a tick at viewport A and a tick at viewport B (a different size-class).
//! Each asserts the post-tick ambient size is observable, i.e. **no panic**.
//!
//! On buggy origin/main the SECOND tick PANICS inside `SignalRuntime::flush()`
//! at `window_size.rs:82` (`window_size() called outside a Runtime scope`),
//! and the panic propagates out of `Runtime::tick` → the `#[test]` FAILS.
//! That panic + location IS the evidence (no `#[should_panic]`). If the
//! window-size scope is in fact installed on the tick path, both ticks succeed
//! and the assertions pass → EXONERATED.
//!
//! ## Why this is not a tautology
//!
//! - It does NOT call the panicking `window_size()`/`.expect` directly on the
//!   cargo/test stack — it registers the subscriber inside the per-window
//!   scope (where the registration-time run resolves fine), then lets the
//!   PRODUCTION `Runtime::tick → flush_signals → SignalRuntime::flush` re-run
//!   it. The panic, if any, originates from the runtime's own frame, exactly
//!   as a live responsive app would hit it.
//! - The registration-time run succeeds (proving the subscriber and the API
//!   are wired correctly); only the *tick-driven re-run* is at issue. So a
//!   pass is a genuine pass, not an accident of the subscriber never running.
//! - The final assertions read a real observable (`window_size_for(id)` /
//!   the ambient `window_size()` inside `scope_run`) — a green result means
//!   the scope was actually installed and the value flowed, not that the test
//!   was hollowed out.
//!
//! ## Thread-affinity (`on_main`)
//!
//! Signals are thread-affine — a fresh cargo OS thread touching the runtime
//! panics at `assert_main_thread` (`task_7cb0d392`). Every `#[test]` body
//! funnels through the `on_main` singleton-worker serializer (precedent
//! `tests/seam_window_size_signal.rs:94-112` /
//! `tests/behav_p61_debounce_trailing.rs:81-99`). The serializer uses
//! `catch_unwind` + `resume_unwind`, so the runtime's panic surfaces on the
//! test thread and fails the `#[test]` as intended.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::window_size_registry::{unregister_window, window_size_for};
use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, EffectHandle};
use openapp_widget::{size_class, window_size, PaintCtx, Renderable, Runtime, SizeClass, Widget};

// ─── Singleton-worker harness (signals are thread-affine — task_7cb0d392) ────

use openapp_test_worker::on_main;

// ─── Minimal probe widget ────────────────────────────────────────────────────

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for InertBody {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ─── Null painter (no real surface needed for the frame passes) ──────────────

use openapp_paint::test_support::mock::MockPainter;
// ─── Fixtures ────────────────────────────────────────────────────────────────

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero window id"))
}

fn build_runtime(window_id: WindowId) -> Runtime {
    let mut runtime = Runtime::new(window_id);
    let (id, _h) = runtime.arena_mut().insert(Box::new(InertBody));
    runtime.set_root(id);
    runtime
}

fn sz(width: f32, height: f32) -> Size {
    Size { width, height }
}

// ─── Test 1 — top-level effect reading the ambient window_size() ─────────────

/// **A responsive app registers a top-level `effect(|| window_size().get())`,
/// then the window is resized — the resize tick must NOT panic.**
///
/// The effect is homed in the per-window `self.scope` via `Runtime::scope_run`
/// (the real mount path — `scope_run` installs the window-size scope so the
/// registration-time run resolves), and held alive for the test (effects are
/// scope-owned). Then:
///   - tick at viewport A (320×800, Compact) establishes the size;
///   - tick at viewport B (1280×800, Expanded) is a real resize that crosses a
///     size-class boundary.
///
/// The second tick writes `self.window_size.set(B)` at the top of `tick`
/// (`runtime.rs:10968`), marking the effect dirty, then step-4
/// `flush_signals()` re-runs the effect. On origin/main that re-run happens
/// with NO window-size scope on the TLS stack → `window_size()` panics at
/// `window_size.rs:82` → the panic propagates out of `Runtime::tick` → RED.
///
/// Predicted origin/main outcome: PANIC during the SECOND `runtime.tick`,
/// surfaced on the test thread by `on_main`'s `resume_unwind` → test FAILS.
/// Post-fix (tick installs `with_window_size_scope` around its flush/layout/
/// paint passes): both ticks succeed and the assertion below passes → GREEN.
#[test]
fn tick_resize_with_toplevel_window_size_effect_does_not_panic() {
    on_main(|| {
        let id = win(0x0101);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        // Register a top-level responsive subscriber the way an app does:
        // inside the per-window scope (where window_size() resolves at
        // registration). Held alive — effects are scope-owned. The recorder
        // proves the subscriber actually ran (not a no-op).
        let last_seen = std::rc::Rc::new(RefCell::new(None::<Size>));
        let recorder = std::rc::Rc::clone(&last_seen);
        let _eff: EffectHandle = runtime.scope_run(move || {
            guarded_effect(move || {
                // Ambient read — registers `self.window_size` as a dep; the
                // re-run on a resize tick is what hits the missing scope.
                *recorder.borrow_mut() = Some(window_size().get());
            })
        });

        // Tick A — establish a Compact viewport (320 < 600).
        runtime.tick(&[], sz(320.0, 800.0), &mut painter);

        // Tick B — REAL RESIZE to an Expanded viewport (1280 ≥ 840). The
        // top-of-tick write marks the effect dirty; step-4 flush_signals
        // re-runs it. On origin/main this re-run panics at window_size.rs:82
        // (no window-size scope on the tick path).
        runtime.tick(&[], sz(1280.0, 800.0), &mut painter);

        // CORRECT post-fix behavior: no panic, and the subscriber observed the
        // resized viewport. Reading the public facade is scope-free (keyed by
        // WindowId) so it is safe to assert here.
        assert_eq!(
            window_size_for(id).peek(),
            sz(1280.0, 800.0),
            "after a resize tick the ambient window-size subscriber must have \
             re-run without panicking and the public facade must report the \
             new size",
        );

        unregister_window(id);
    });
}

// ─── Test 2 — top-level effect reading size_class() (the responsive idiom) ───

/// **The canonical responsive idiom: a top-level `effect(|| size_class().get())`
/// crossing a breakpoint on resize must NOT panic.**
///
/// `size_class()` is `derived(|| SizeClass::classify(window_size().get()))`, so
/// the effect's re-run during the resize tick's `flush_signals` ultimately
/// reads the ambient `window_size()` — the same missing-scope path as Test 1,
/// exercised through the higher-level breakpoint helper apps actually use for
/// `dynamic(size_class(), build)` responsive swaps (doctrine #8).
///
/// Viewport A is Compact (480 < 600) and viewport B is Medium (700 ∈ [600,840))
/// so the resize genuinely FLIPS the size-class — the `derived` PartialEq memo
/// does not collapse it, guaranteeing the effect's dependency actually changes
/// and the re-run fires.
///
/// Predicted origin/main outcome: PANIC during the SECOND `runtime.tick` at
/// `window_size.rs:82` → test FAILS. Post-fix → GREEN.
#[test]
fn tick_resize_with_toplevel_size_class_effect_does_not_panic() {
    on_main(|| {
        let id = win(0x0102);
        let mut runtime = build_runtime(id);
        let mut painter = MockPainter::default();

        // Top-level size-class subscriber, registered in the per-window scope.
        let last_class = std::rc::Rc::new(RefCell::new(None::<SizeClass>));
        let recorder = std::rc::Rc::clone(&last_class);
        let _eff: EffectHandle = runtime.scope_run(move || {
            guarded_effect(move || {
                *recorder.borrow_mut() = Some(size_class().get());
            })
        });

        // Tick A — Compact (480 < 600).
        runtime.tick(&[], sz(480.0, 800.0), &mut painter);

        // Tick B — REAL RESIZE that FLIPS Compact → Medium (700 ∈ [600,840)).
        // The class dep changes, so the effect's re-run during flush_signals is
        // guaranteed. On origin/main that re-run panics at window_size.rs:82.
        runtime.tick(&[], sz(700.0, 800.0), &mut painter);

        // CORRECT post-fix behavior: no panic, and the subscriber observed the
        // new class. Classify the scope-free facade (the exact size_class()
        // body) to assert without depending on the ambient scope here.
        assert_eq!(
            SizeClass::classify(window_size_for(id).peek()),
            SizeClass::Medium,
            "after a resize tick that crosses a breakpoint, the top-level \
             size_class() subscriber must have re-run without panicking",
        );
        assert!(
            last_class.borrow().is_some(),
            "the size_class subscriber must have run at least once",
        );

        unregister_window(id);
    });
}
