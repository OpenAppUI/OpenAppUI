//! **Adversarial conformance — Card Z: infra top-ups via concrete widgets.**
//!
//! Card Z (P2 completeness, conditions C1/C4/C5) exercises four framework
//! *infrastructure* surfaces that the per-widget cards touch only obliquely —
//! `EffectHandle`, the `Animated<T>` animation API, and `popup_when` — through
//! their real runtimes, under the three adversarial axes named in the census
//! witness idiom:
//!
//!   * **Z1 [C1] EffectHandle drop mid-async-completion** — an effect subscribed
//!     to a signal is disposed (its `EffectHandle` dropped) while an async
//!     "completion" write to that signal is still *pending in the flush queue*.
//!     The disposed effect MUST NOT fire when the queued write is delivered.
//!     Oracle: `openapp-signals` `EffectHandle` doc — "Drop disposes the effect
//!     early — removes it from the runtime and unsubscribes its tracked
//!     dependencies." Band-aid-immune observable: an `Rc<Cell<u32>>` run counter
//!     the effect bumps; it must not advance past the dispose.
//!
//!   * **Z2 [C4] Animated value survives a theme + scale swap mid-flight** — a
//!     `Linear` `Animated<f32>` is ticked partway, then the runtime's `Theme`
//!     signal is flipped AND its scale-factor provider is swapped 1x→2x
//!     mid-animation, then it is ticked to completion. The interpolated value
//!     trajectory MUST match the analytical `Linear` curve exactly (theme/scale
//!     are orthogonal subsystems — animation is driven purely by
//!     `advance_animations` deltas + easing per `animation.rs`), landing on the
//!     target with `is_animating() == false`. Band-aid-immune observable:
//!     `Animated::value_signal().peek()` at each tick vs the analytical `target *
//!     elapsed/duration`, plus `runtime.scale_factor()` proving the swap took.
//!
//!   * **Z3 [C5] Animated rapid re-target faster than it settles** — the
//!     sprung/duration control's `animate_to` is called repeatedly mid-flight
//!     (each new target before the prior settles). The value MUST converge to
//!     the FINAL requested target with `is_animating() == false`, never stick on
//!     a stale intermediate. This is the `CrossFade` mid-fade-rekey analogue for
//!     the `Animated` API. Observable: `value().peek()` at quiescence.
//!
//!   * **Z4 [C5] popup_when rapid retoggle coalesced in one frame** — the
//!     `open: Signal<bool>` driving a `popup_when` host is toggled
//!     true/false/…/true several times BEFORE the frame's single flush. Per
//!     ARCH §4.2 (a `Signal::set` "queues invalidation for the next flush;
//!     subscribers run on the next flush, not synchronously"), the writes
//!     COALESCE last-wins: exactly ONE reconcile runs and the popup stack
//!     reflects the final value with NO stacked duplicates. Observable:
//!     `runtime.popup_stack_depth()` (real runtime popup stack).
//!
//! Every observable is read from the real `Runtime` / `Signal::peek()` /
//! `Animated::value_signal()` — never no-crash alone. All work is pinned to a
//! singleton main-thread worker (the signals runtime is main-thread-pinned).

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::{popup_when, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ─── main-thread worker (the signals runtime is main-thread-pinned) ────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0x5A_0000)); // "Z…"
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ─── minimal popup scaffold (mirrors behav_adv_c1_widget_opens_another) ────

/// Non-focusable popup content (pointer-only picker shape).
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// Minimal single-child structural container so the arena parents the popup
/// host and the layout pass registers its reactive subscription on `open`.
struct Host {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Host {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Host {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
    fn type_name(&self) -> &'static str {
        "Host"
    }
}

fn build(children: Vec<Box<dyn Widget>>) -> Runtime {
    let mut runtime = fresh_runtime();
    let host = Host {
        inline: Some(children),
        ids: Vec::new(),
    };
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(host));
    runtime.set_root(root_id);
    runtime.layout(SIZE);
    runtime
}

/// One frame: flush the signal graph to quiescence, then lay out.
fn frame(runtime: &mut Runtime) {
    SignalRuntime::flush();
    runtime.layout(SIZE);
}

// ═══════════════════════════════════════════════════════════════════════════
// Z1 [C1] — EffectHandle drop mid-async-completion.
// ═══════════════════════════════════════════════════════════════════════════

/// Z1a — dispose the handle, THEN deliver the async completion: the dead
/// effect never fires.
#[test]
fn z1a_effecthandle_drop_then_async_write_does_not_fire_dead_effect() {
    on_main(|| {
        let sig = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let runs_c = Rc::clone(&runs);
        // V2 signals are owning handles: the effect body takes its own clone of
        // the SAME cell, so the write below reaches the cell the effect observed.
        let sig_c = sig.clone();
        let h = guarded_effect(move || {
            // Subscribe to `sig` and record each run.
            let _ = sig_c.get();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        let baseline = runs.get();
        assert_eq!(
            baseline, 1,
            "effect() runs once at registration to capture its dep set"
        );

        // The consumer unmounts mid-flight: drop the EffectHandle -> the effect
        // is disposed (removed + deps unsubscribed) per the EffectHandle doc.
        drop(h);

        // The async operation now completes and writes the signal.
        sig.set(42);
        SignalRuntime::flush();

        assert_eq!(
            runs.get(),
            baseline,
            "a disposed effect MUST NOT fire when a later async completion \
             writes the signal it used to observe"
        );
        assert_eq!(
            sig.peek(),
            42,
            "writing a signal with no live subscribers is fail-clean (the value \
             still lands; nothing panics)"
        );
    });
}

/// Z1b — the SHARP ordering: the async completion write is already QUEUED, then
/// the handle is dropped BEFORE the flush that would deliver it. The mid-flight
/// dispose wins: the pending write does not resurrect the dead effect.
#[test]
fn z1b_dispose_before_flush_of_a_queued_completion_write_is_clean() {
    on_main(|| {
        let sig = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let runs_c = Rc::clone(&runs);
        let sig_c = sig.clone();
        let h = guarded_effect(move || {
            let _ = sig_c.get();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        let baseline = runs.get();

        // Async completion arrives and QUEUES its invalidation (not yet flushed).
        sig.set(7);
        // The consumer unmounts in the SAME frame, before the flush: dispose.
        drop(h);
        // Now the frame flushes the pending write.
        SignalRuntime::flush();

        assert_eq!(
            runs.get(),
            baseline,
            "disposing the EffectHandle while a completion write is still queued \
             removes the subscriber; the pending flush must not run the dead \
             effect"
        );
        assert_eq!(sig.peek(), 7, "the queued write still lands on the signal");
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Z2 [C4] — Animated value survives a theme + scale swap mid-flight.
// ═══════════════════════════════════════════════════════════════════════════

/// The four Linear ticks land at t = 0.3, 0.6, 0.9, 1.0 over a 100ms curve
/// stepped in 30ms deltas (the 4th clamps to 1.0). Analytical value at each is
/// `target * t`.
const LINEAR_DUR_MS: u64 = 100;
const STEP_MS: u64 = 30;

/// Z2 — a mid-flight `Theme` flip + scale-provider swap (1x→2x) does NOT
/// perturb the interpolation: the value tracks the analytical Linear curve and
/// lands exactly on target, quiescent. Theme/scale are orthogonal to the
/// wall-clock/easing-driven `Animated` integrator.
#[test]
fn z2_animated_value_unperturbed_by_theme_and_scale_swap_mid_flight() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();

        // Wire a live theme signal so the mid-flight flip runs the real
        // subscribe_theme reactive path (whole-window paint-dirty).
        let theme = Signal::new(Theme::light());
        runtime.subscribe_theme(theme.clone());

        // Start at scale 1x.
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_scale_provider(Rc::new(|| 1.0)),
        ));
        assert_eq!(runtime.scale_factor(), 1.0, "precondition: 1x scale");

        let anim = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(LINEAR_DUR_MS), Easing::Linear);
            a.animate_to(100.0);
            a
        });
        let value = anim.value_signal();

        let expected = |t: f32| 100.0_f32 * t;
        let eps = 1e-3_f32;

        // Tick 1 (t=0.3), BEFORE any env swap — the control point.
        runtime.advance_animations(Duration::from_millis(STEP_MS));
        let v1 = value.peek();
        assert!(
            (v1 - expected(0.3)).abs() < eps,
            "tick1 Linear value must be ~30 (analytical); got {v1}"
        );
        assert!(anim.is_animating(), "still animating after tick 1");

        // ── ADVERSITY: swap theme AND scale factor mid-animation. ──
        theme.set(Theme::dark());
        SignalRuntime::flush(); // deliver the theme flip (marks window paint-dirty)
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_scale_provider(Rc::new(|| 2.0)),
        ));
        assert_eq!(
            runtime.scale_factor(),
            2.0,
            "the scale swap took effect (2x) — the adversity is real"
        );

        // Tick 2 (t=0.6) AFTER the swap — value must be unaffected.
        runtime.advance_animations(Duration::from_millis(STEP_MS));
        let v2 = value.peek();
        assert!(
            (v2 - expected(0.6)).abs() < eps,
            "tick2 value after a theme+scale swap must STILL be ~60 (the swap is \
             orthogonal to the animation clock); got {v2}"
        );
        assert!(
            v2 > v1,
            "monotone progression across the env swap (v2 {v2} > v1 {v1})"
        );

        // Tick 3 (t=0.9) — flip theme back for good measure.
        theme.set(Theme::light());
        SignalRuntime::flush();
        runtime.advance_animations(Duration::from_millis(STEP_MS));
        let v3 = value.peek();
        assert!(
            (v3 - expected(0.9)).abs() < eps,
            "tick3 value must be ~90; got {v3}"
        );

        // Tick 4 — clamp to duration: lands exactly on target, quiescent.
        runtime.advance_animations(Duration::from_millis(STEP_MS));
        let v4 = value.peek();
        assert!(
            (v4 - 100.0).abs() < eps,
            "final tick must land the target exactly (100.0) despite the \
             mid-flight theme+scale churn; got {v4}"
        );
        assert!(
            !anim.is_animating(),
            "the animation completed (is_animating() == false) — no freeze, no \
             restart from the env swap"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Z3 [C5] — Animated rapid re-target faster than it settles.
// ═══════════════════════════════════════════════════════════════════════════

/// Z3 — `animate_to` called repeatedly mid-flight (each new target before the
/// prior settles) converges to the FINAL requested target, never sticks on a
/// stale intermediate. The `CrossFade` mid-fade-rekey analogue for `Animated`.
#[test]
fn z3_animated_rapid_retarget_converges_to_final_target() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();

        let anim = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(LINEAR_DUR_MS), Easing::Linear);
            a.animate_to(100.0);
            a
        });
        let value = anim.value_signal();

        // Re-target several times, each after only a partial tick — faster than
        // the 100ms curve can settle.
        for &target in &[100.0_f32, 25.0, 80.0, 10.0, 60.0] {
            anim.animate_to(target);
            runtime.advance_animations(Duration::from_millis(20)); // partial (t=0.2)
            assert!(
                anim.is_animating(),
                "still mid-flight between re-targets (target {target})"
            );
        }

        // The FINAL requested target is 60.0. Drive to quiescence.
        // A generous settle budget (well past one 100ms duration) with no
        // further re-targets.
        for _ in 0..10 {
            runtime.advance_animations(Duration::from_millis(30));
        }

        let final_v = value.peek();
        assert!(
            (final_v - 60.0).abs() < 1e-3,
            "after rapid re-targeting the value must converge to the FINAL \
             requested target (60.0), not any stale intermediate; got {final_v}"
        );
        assert!(
            !anim.is_animating(),
            "the last animation settled (is_animating() == false) — no \
             stuck-on-stale from the rapid re-targets"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Z4 [C5] — popup_when rapid retoggle coalesced in one frame.
// ═══════════════════════════════════════════════════════════════════════════

/// Z4a — several open-toggles BEFORE the frame's single flush coalesce
/// last-wins to OPEN: exactly one modal mounts, no stacked duplicates.
#[test]
fn z4a_popup_when_rapid_toggle_coalesces_last_wins_open() {
    on_main(|| {
        let open = Signal::new(false);
        let mut runtime = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);
        assert_eq!(runtime.popup_stack_depth(), 0, "closed baseline");

        // Rapid retoggle faster than the frame settles — all in ONE batch,
        // final value = true.
        open.set(true);
        open.set(false);
        open.set(true);
        open.set(false);
        open.set(true);

        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "coalesced last-wins to OPEN: exactly one modal mounts on the single \
             post-batch frame — no duplicate for each intermediate write"
        );
        assert!(open.peek(), "the open signal reads its final (true) value");

        // A redundant frame with the value unchanged does not stack a second.
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "idempotent reconcile: still exactly one modal, no double-mount"
        );
    });
}

/// Z4b — the same batch ending on FALSE coalesces last-wins to CLOSED: the
/// modal never even mounts, and the stack stays balanced at 0.
#[test]
fn z4b_popup_when_rapid_toggle_coalesces_last_wins_closed() {
    on_main(|| {
        let open = Signal::new(false);
        let mut runtime = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);

        // Pre-open so there IS something to (not) tear down under the churn.
        open.set(true);
        frame(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "pre-open");

        // Rapid retoggle ending on FALSE, all before one flush.
        open.set(false);
        open.set(true);
        open.set(false);
        open.set(true);
        open.set(false);

        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "coalesced last-wins to CLOSED: the modal is dismissed exactly once, \
             stack balanced at 0 — no leak from the intermediate opens"
        );
        assert!(
            !open.peek(),
            "the open signal reads its final (false) value"
        );
    });
}

// A tiny compile-time anchor so an accidental unused-import regression on the
// reactive scaffolding is caught by the test crate.
#[test]
fn z_scaffold_smoke() {
    on_main(|| {
        let _cell = RefCell::new(0_u8);
        let open = Signal::new(false);
        let runtime = build(vec![Box::new(popup_when(open.clone(), || EmptyLeaf))]);
        assert_eq!(runtime.popup_stack_depth(), 0);
    });
}
