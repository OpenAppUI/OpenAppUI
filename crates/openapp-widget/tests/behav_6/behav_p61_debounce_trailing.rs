//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — Phase 6.1 (App Primitives) §D-B4 `debounce` combinator
//! ════════════════════════════════════════════════════════════════════════
//!
//! Authored at EXECUTION (card p61-05) now that `debounce` (built over
//! `timeout`) exists. This is the band-aid-immune downstream observable the
//! source-presence gate (`spec_red_p61_b4_debounce_api.rs`) is
//! necessary-but-not-sufficient for: it drives the PRODUCTION timer wheel +
//! signal flush and asserts the RECORDED output values (an
//! `Rc<RefCell<Vec<i32>>>`), NEVER a `tick_all`/`advance_intervals_at` return
//! value, a `NextWake`, or a deadline proxy (AP#15 T7).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (behavioral table).
//! Card: docs/build/phase6.1-AppPrimitives/p61-05-timeout-debounce.md.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The observable (one trailing output == last input)
//! ────────────────────────────────────────────────────────────────────────
//!
//! `let out = debounce(src, 200ms)`; a recording `effect` reading `out` pushes
//! every OBSERVED output value into an `Rc<RefCell<Vec<i32>>>`. A BURST
//! `src.set(1); src.set(2); src.set(3)` with NO tick crossing the delay
//! between the sets arms-and-cancels two pending one-shots; then a SINGLE tick
//! past `delay` fires the LAST surviving `timeout` → `out.set(3)` → flush. The
//! recorder must capture EXACTLY ONE post-burst output value `== 3` (the last
//! input), NOT one per `set`.
//!
//! Deterministic clock: a bare MAIN `Runtime` (no occlusion / power-pause)
//! ticked via `Runtime::advance_intervals_at(now)` at chosen `Instant`s — the
//! firing tick calls `SignalRuntime::flush()` internally so the debounce's
//! deferred `out.set` and the recorder effect both settle within the tick.
//! NO real sleep.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Revert the cancel-prior-`timeout`-on-each-change wiring (so each `set` arms
//! a surviving `timeout`) → the burst produces THREE trailing outputs (1,2,3)
//! instead of one → "exactly one == last" RE-REDs. Equivalently, reverting the
//! fire-once arm makes the surviving `timeout` re-fire repeatedly → re-RED.
//!
//! Touches the `openapp-signals` main-thread runtime, so it runs on the
//! singleton-worker thread pin (`on_main`) to dodge the `task_7cb0d392`
//! cross-thread `assert_main_thread` flake.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal};
use openapp_widget::timer::debounce;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the about_to_wait timer tests) ────────

use openapp_test_worker::on_main;

// ── Inert widget body — contributes nothing to the wake / tick decision ────────

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn fresh_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(InertBody))
}

#[test]
fn debounce_burst_produces_exactly_one_trailing_output_equal_to_last_input() {
    on_main(|| {
        let mut app = fresh_app();

        // The recorder of every OBSERVED output value (the band-aid-immune
        // observable — a real recorded buffer, never a tick return).
        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        // Build the source signal, the debounce output, and a recording effect
        // INSIDE the MAIN runtime's scope (so the debounce's internal
        // `root_effect` + `timeout` register with this runtime's TimerRegistry
        // and the recorder effect lives in this runtime's signal graph).
        let (src, _out_keepalive) = {
            let observed_for_effect = Rc::clone(&observed);
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(move || {
                let src = Signal::new(0i32);
                let out = debounce(src.clone(), Duration::from_millis(200));
                // The recorder: every time `out` changes, push its value. Held
                // alive (returned) so the scope does not sweep it before the
                // ticks below.
                let recorder = guarded_effect(move || {
                    let v = out.get();
                    observed_for_effect.borrow_mut().push(v);
                });
                (src, recorder)
            })
        };

        // Settle the construction-time effects/initial debounce arm. The
        // recorder fires once on registration capturing the seed value (0).
        // Record the count AFTER this baseline so the assertion counts only
        // POST-BURST trailing outputs.
        openapp_signals::SignalRuntime::flush();
        let baseline_len = observed.borrow().len();

        let construct = Instant::now();

        // ── BURST: three sets with NO tick crossing the delay between them ──
        // Each `set` re-runs the debounce effect, which CANCELS the prior
        // pending one-shot and arms a fresh `timeout(200ms, …)`. So after the
        // burst exactly ONE one-shot is armed (for value 3).
        src.set(1);
        openapp_signals::SignalRuntime::flush(); // re-run debounce effect (arm for 1)
        src.set(2);
        openapp_signals::SignalRuntime::flush(); // cancel 1, arm for 2
        src.set(3);
        openapp_signals::SignalRuntime::flush(); // cancel 2, arm for 3

        // No `out` write has happened yet (no tick reached a deadline) — the
        // recorder saw nothing new beyond the baseline.
        assert_eq!(
            observed.borrow().len(),
            baseline_len,
            "[p61-05 / B4] no debounce output must be written DURING the burst \
             (the pending one-shot has not fired yet). Got {:?}",
            observed.borrow()
        );

        // ── CANCEL-AND-REPLACE discriminator (band-aid-immune, coalescing-
        // independent): after a 3-set burst there must be EXACTLY ONE armed
        // one-shot registered — the debounce dropped the prior pending
        // `TimerHandle` before arming each fresh one. Reverting the
        // cancel-and-replace wiring leaves one entry PER set (3), so a single
        // tick would fire all three (their `out.set`s value-coalesce to one
        // flushed observation — which is why we count the REGISTERED ENTRIES,
        // not the flushed values). `Signal::set` coalescing cannot hide the
        // entry count. AP#18: revert cancel-and-replace → this is 3 → RE-RED.
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert_eq!(
                rt.interval_registry_len_for_test(),
                1,
                "[p61-05 / B4] after a 3-set debounce burst EXACTLY ONE one-shot \
                 must remain registered (cancel-and-replace dropped the prior \
                 pending TimerHandle on each change). More than one means each \
                 set armed a SURVIVING timeout — AP#18 revert of the \
                 cancel-and-replace wiring RE-REDs here."
            );
        }

        // ── Single tick PAST the delay → the surviving one-shot fires once →
        // out.set(3) → the firing tick's flush re-runs the recorder. ──
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        // Drain any residual reactive work (flush is idempotent).
        openapp_signals::SignalRuntime::flush();

        let trailing: Vec<i32> = observed.borrow()[baseline_len..].to_vec();
        assert_eq!(
            trailing.len(),
            1,
            "[p61-05 / B4] a debounce burst of 3 sets must produce EXACTLY ONE \
             trailing output (only the LAST surviving timeout fires) — got {} \
             trailing values {:?}. More than one means each set armed a \
             surviving timeout (the cancel-and-replace wiring was reverted — \
             AP#18 RE-RED).",
            trailing.len(),
            trailing
        );
        assert_eq!(
            trailing[0], 3,
            "[p61-05 / B4] the single trailing debounce output must equal the \
             LAST input (3), not an earlier burst value. Got {}.",
            trailing[0]
        );

        // FIRE-ONCE discriminator: after the surviving one-shot fired, its
        // entry flipped period=None, so the registry reports NO armed entry —
        // the debounce settled and will not re-fire. Reverting the fire-once
        // arm (re-anchor) leaves it ARMED here → AP#18 RE-RED. This is
        // Option-mask-independent registry state (the surviving timeout's
        // `out.set(3)` FnOnce is already consumed, so a re-fire would NOT
        // change the value — only the armed-state reveals the regression).
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.interval_registry_has_armed_for_test(),
                "[p61-05 / B4] after the debounce's surviving one-shot fires, no \
                 timer entry must remain ARMED (the fire-once arm set \
                 period=None). A still-armed entry means it re-anchored like an \
                 interval — AP#18 revert of the fire-once arm RE-REDs here."
            );
        }

        // ── A further tick well past the delay must NOT emit a new value. ──
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(5));
        }
        openapp_signals::SignalRuntime::flush();
        let trailing_after: Vec<i32> = observed.borrow()[baseline_len..].to_vec();
        assert_eq!(
            trailing_after.len(),
            1,
            "[p61-05 / B4] after the debounce settled (one trailing output), a \
             further tick must NOT emit again — the one-shot fired once and \
             self-evicted. Got {:?}.",
            trailing_after
        );
    });
}
