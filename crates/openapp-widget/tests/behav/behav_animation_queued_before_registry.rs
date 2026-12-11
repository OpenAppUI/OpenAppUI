//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — ANIMATION QUEUE-AND-ARM (the twin of card C1)
//! ════════════════════════════════════════════════════════════════════════
//!
//! The defect (the exact twin of the `timer.rs` one card C1 fixed):
//! `animation.rs`'s `animated()` and `spring()` both did
//!
//! ```ignore
//! let registry_handle = current_animation_registry().map(|registry| { …register… });
//! ```
//!
//! When NO animation scope is on the thread's TLS stack,
//! `current_animation_registry()` is `None`, `.map` yields `None`, and the
//! animation is SILENTLY never registered — never ticked, never completes, no
//! error, no panic. A silent no-op in a public API: the error-prone-design
//! class the house forbids.
//!
//! **This is reachable in production, not just "tests only".** A tick's step-4
//! `Runtime::flush_signals` (`runtime.rs`) is wrapped ONLY in
//! `with_window_size_scope_self`; the first `with_animation_scope` wrap comes
//! later in the frame. So an EFFECT BODY that re-runs inside that flush — and
//! builds an `Animated<T>` — sees no animation registry at all. `timer.rs`'s
//! `debounce` already documents and hand-works-around exactly this hole for the
//! timer registry ("flush has no timer scope"); nothing did so for animations.
//!
//! The fix: a call made while no registry exists is QUEUED, and the first
//! `with_animation_scope` on the thread drains the queue and ARMS it against
//! that registry. The call can no longer silently fail to register.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The observables
//! ────────────────────────────────────────────────────────────────────────
//!
//! 1. **Armed before any scope → armed + ADVANCING after the first scope.**
//!    `animated()` with an empty scope stack, then a `Runtime` whose
//!    `scope_run` (= `with_animation_scope`) opens the first scope. The
//!    registry then holds the entry (read from the registry's REAL state via
//!    `animation_registry_len_for_test`, not a timing guess) and
//!    `advance_animations(half the duration)` moves the value to the exact
//!    linear midpoint. At HEAD the entry never registers, the registry stays
//!    empty and the value never moves — RED for the right reason.
//! 2. **Live path unchanged.** An `animated()` built INSIDE `scope_run`
//!    registers directly and advances exactly as before — the queue must not
//!    perturb the already-working path.
//! 3. **Dropped before the drain never arms and never ticks.** Build with no
//!    scope, DROP the handle, then open a scope: the registry stays EMPTY and
//!    the value never moves. The queue holds only a `Weak`, so a dropped
//!    handle self-cancels. **Band-aid immunity:** a fix whose queue held a
//!    STRONG `Rc` would keep the dropped animation alive, arm it here, and
//!    tick it — failing this test. (Its no-LEAK sibling — the pending queue
//!    returning to baseline LENGTH — lives in the `animation.rs` inline unit
//!    tests, which can read the private TLS queue.)
//! 4. **The reachable path itself.** An effect that builds an `Animated<T>`
//!    when it re-runs inside `Runtime::flush_signals` — where no animation
//!    scope exists — takes effect: nothing arms during the flush (correct: no
//!    registry yet), and the next scope on the thread drains + arms it, after
//!    which it advances. At HEAD the animation built in the flush is lost
//!    forever.
//!
//! Every arm reads the per-runtime registry of THIS `Runtime`. **Band-aid
//! immunity:** a "fix" that armed against some global/process-wide registry
//! would leave `animation_registry_len_for_test()` on this runtime at 0 and
//! fail observable 1.
//!
//! Deterministic clock: `Runtime::advance_animations(delta)` takes the delta
//! directly — no real sleep, no wall-clock read.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Reverting the queue-or-arm seam in `animation.rs` (back to
//! `current_animation_registry().map(..)`) RE-REDs observables 1 and 4.
//! Observables 2 and 3 stay green under the revert (a never-armed animation
//! also never ticks), which is the point: they are the regression + band-aid
//! guards, not the defect's own witness.
//!
//! Runs pinned to a singleton worker thread (`on_main`), the standing idiom for
//! this crate's `openapp-signals`-touching integration tests.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Animated, Easing};
use openapp_widget::Runtime;

// ── Singleton-worker thread pin (mirrors seam_animated_value_lifecycle.rs) ────

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

/// 0 → 10 over 200ms linear; half a duration in ⇒ exactly 5.0.
const DURATION: Duration = Duration::from_millis(200);
const HALF: Duration = Duration::from_millis(100);

/// Observable 1 — armed before ANY animation scope existed, armed + advancing
/// once the first scope opens.
#[test]
fn animation_armed_before_any_scope_arms_on_first_scope_and_advances() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        // ── The defect's ordering: build the animation with NO registry. ──
        let a = animated::<f32>(0.0, DURATION, Easing::Linear);
        a.animate_to(10.0);
        assert!(
            a.is_animating(),
            "[queue-and-arm] animate_to marks it animating even with no registry \
             — the state machine was never the broken half"
        );

        let mut runtime = make_runtime();
        assert_eq!(
            runtime.animation_registry_len_for_test(),
            0,
            "[queue-and-arm] precondition: a fresh Runtime's animation registry is empty"
        );

        // The first animation scope on the thread. `Runtime::scope_run` IS
        // `with_animation_scope` — the drain seam.
        runtime.scope_run(|| {});

        assert_eq!(
            runtime.animation_registry_len_for_test(),
            1,
            "[queue-and-arm] an animated() built before any registry existed must be \
             ARMED against THIS runtime's registry once the first scope opens — at \
             HEAD it silently no-ops and this stays 0"
        );

        let still_active = runtime.advance_animations(HALF);
        assert!(
            still_active,
            "[queue-and-arm] half-way through a 200ms tween is still active"
        );
        let v = a.value_signal().peek();
        assert!(
            (v - 5.0).abs() < 1e-3,
            "[queue-and-arm] the drained animation must ADVANCE: 0→10 linear at \
             t=0.5 is 5.0, got {v}"
        );

        // And it completes on the second half — a full, normal tween.
        let still_active = runtime.advance_animations(HALF);
        assert!(
            !still_active,
            "[queue-and-arm] the tween settles at its duration"
        );
        let v = a.value_signal().peek();
        assert!(
            (v - 10.0).abs() < 1e-3,
            "[queue-and-arm] the drained animation lands exactly on its target, got {v}"
        );
    })
}

/// Observable 2 — the Live path is unchanged (regression guard).
#[test]
fn animation_armed_inside_a_scope_is_unchanged() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();

        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, DURATION, Easing::Linear);
            a.animate_to(10.0);
            a
        });

        assert_eq!(
            runtime.animation_registry_len_for_test(),
            1,
            "[queue-and-arm] the Live path registers directly, exactly as before"
        );

        let _ = runtime.advance_animations(HALF);
        let v = a.value_signal().peek();
        assert!(
            (v - 5.0).abs() < 1e-3,
            "[queue-and-arm] the already-working in-scope path still advances, got {v}"
        );

        drop(a);
        assert_eq!(
            runtime.animation_registry_len_for_test(),
            0,
            "[queue-and-arm] dropping a Live handle still unregisters it"
        );
    })
}

/// Observable 3 — dropped before the drain: never arms, never ticks.
/// **A strong-ref queue fails HERE.**
#[test]
fn animation_dropped_before_the_drain_never_arms_and_never_ticks() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        // Build with no registry, launch the tween, then DROP the handle —
        // keeping only the value signal so we can prove nothing ever wrote it.
        let value = {
            let a = animated::<f32>(0.0, DURATION, Easing::Linear);
            a.animate_to(10.0);
            let v = a.value_signal();
            drop(a);
            v
        };

        let mut runtime = make_runtime();
        runtime.scope_run(|| {});

        assert_eq!(
            runtime.animation_registry_len_for_test(),
            0,
            "[queue-and-arm] a handle dropped before the drain must arm NOTHING — a \
             queue holding a STRONG Rc would keep it alive and arm it here"
        );
        let still_active = runtime.advance_animations(HALF);
        assert!(
            !still_active,
            "[queue-and-arm] nothing is registered, so nothing is active"
        );
        assert_eq!(
            value.peek(),
            0.0,
            "[queue-and-arm] the dropped animation's signal must never be written — a \
             STRONG queue ref would have ticked it to 5.0"
        );
    })
}

/// Observable 4 — THE REACHABLE PATH. An effect that re-runs inside
/// `Runtime::flush_signals` (frame step 4, wrapped only in the window-size
/// scope) builds an `Animated<T>` where no animation registry exists. At HEAD
/// that animation is lost forever; with the queue it arms at the next scope.
#[test]
fn animation_built_by_an_effect_rerun_inside_flush_signals_takes_effect() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();

        let trigger = Signal::new(0u32);
        let holder: Rc<RefCell<Option<Animated<f32>>>> = Rc::new(RefCell::new(None));

        // The effect's FIRST run happens inside `scope_run` (a live animation
        // scope) but builds nothing — so the only build happens later, in the
        // scope-less flush.
        let _eff = {
            let holder = Rc::clone(&holder);
            let trigger = trigger.clone();
            runtime.scope_run(move || {
                guarded_effect(move || {
                    if trigger.get() > 0 {
                        *holder.borrow_mut() = Some(animated::<f32>(0.0, DURATION, Easing::Linear));
                    }
                })
            })
        };
        assert!(
            holder.borrow().is_none(),
            "[queue-and-arm] precondition: the first effect run builds nothing"
        );
        assert_eq!(runtime.animation_registry_len_for_test(), 0);

        // ── Frame step 4. No animation scope is on the stack here. ──
        trigger.set(1);
        let _ = runtime.flush_signals();
        assert!(
            holder.borrow().is_some(),
            "[queue-and-arm] precondition: the effect re-ran inside flush_signals and \
             built the Animated"
        );
        assert_eq!(
            runtime.animation_registry_len_for_test(),
            0,
            "[queue-and-arm] flush_signals pushes no animation scope, so nothing can \
             be armed YET — the animation is QUEUED, not registered"
        );

        // The next `with_animation_scope` on the thread drains + arms it.
        runtime.scope_run(|| {});
        assert_eq!(
            runtime.animation_registry_len_for_test(),
            1,
            "[queue-and-arm] the flush-built animation arms against THIS runtime's \
             registry — at HEAD it was silently dropped and this stays 0"
        );

        holder
            .borrow()
            .as_ref()
            .expect("built in the flush")
            .animate_to(10.0);
        let _ = runtime.advance_animations(HALF);
        let v = holder
            .borrow()
            .as_ref()
            .expect("built in the flush")
            .value_signal()
            .peek();
        assert!(
            (v - 5.0).abs() < 1e-3,
            "[queue-and-arm] the flush-built animation actually ticks, got {v}"
        );
    })
}
