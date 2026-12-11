//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — CARD C1: `interval()` armed BEFORE `WidgetApp::new`
//! ════════════════════════════════════════════════════════════════════════
//!
//! The consumer defect (measured, CoWriterOA docs/GAPS.md, upgraded from
//! papercut to real-defect): a production autosave `interval()` was called
//! BEFORE `WidgetApp::new`. At that point no timer registry exists, so
//! `current_timer_registry()` returned `None`, the interval registered with
//! NOTHING, nothing errored, and the autosave beat NEVER fired in any real
//! launch — crash-recovery was silently non-functional while 796 tests passed
//! over it. A silent no-op in a public API is the exact error-prone-design
//! class the house forbids.
//!
//! The fix (card C1): a call made before the registry exists is QUEUED, and the
//! moment the registry comes up (the first `Runtime::scope_run` /
//! `with_timer_scope` — which `WidgetApp::new` runs during construction) the
//! queued interval is ARMED against that registry. The call can no longer
//! silently no-op.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The three observables (all on a live spy `Rc<Cell<u32>>`)
//! ────────────────────────────────────────────────────────────────────────
//!
//! 1. **Armed-before-`WidgetApp::new` fires after the app starts** — the
//!    consumer's EXACT ordering. Call `interval(3s, …)` with NO app / registry
//!    yet, THEN build the app (`WidgetApp::new`, which runs `scope_run` and so
//!    drains the queue into MAIN's registry). A tick BEFORE the deadline does
//!    not fire; a tick PAST the deadline fires; a further tick a period later
//!    fires again (it is a repeating interval, not a one-shot). At HEAD the
//!    interval never armed, so the spy stays `0` — RED for the right reason.
//! 2. **After-start is unchanged** — an `interval()` armed INSIDE the running
//!    app's `scope_run` (the already-working Live path) still fires on tick.
//!    A regression guard: the queue path must not perturb the live path.
//! 3. **Dropped-before-registry cancels cleanly** — call `interval()` with no
//!    registry, DROP the handle before the app exists, then build the app and
//!    tick past the deadline: the spy stays `0` (no fire) and the registry
//!    reports NO armed entry (the dropped handle was never armed). The queue
//!    holds only a `Weak`, so a dropped handle self-cancels.
//!
//! Deterministic clock: a bare MAIN `Runtime` (not occluded / power-paused) is
//! ticked via `Runtime::advance_intervals_at(now)` at chosen `Instant`s — the
//! same injected-instant seam the J6 interval + p61-05 timeout tests use; NO
//! real sleep.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Revert the queue-or-arm seam in `timer.rs` (so a pre-registry `interval()`
//! falls back to the old `current_timer_registry().map(..)` no-op) → the
//! before-`WidgetApp::new` interval never arms → observable 1's `spy == 1`
//! RE-REDs. Observable 3 stays green under the revert (a never-armed interval
//! also never fires), so its load-bearing arm — the no-leak / never-arm — is
//! pinned in the timer.rs inline unit tests, which can read the pending queue.
//!
//! Touches the `openapp-signals` main-thread runtime indirectly through the
//! MAIN `Runtime`, so it runs on the singleton-worker thread pin (`on_main`)
//! to dodge the `task_7cb0d392` cross-thread `assert_main_thread` flake.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_widget::timer::interval;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the p61-05 timeout tests) ────────────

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

/// Observable 1 — the consumer's exact ordering: `interval()` armed BEFORE
/// `WidgetApp::new` fires after the app starts.
#[test]
fn interval_armed_before_widgetapp_new_fires_after_start() {
    on_main(|| {
        let spy = Rc::new(Cell::new(0u32));
        let construct = Instant::now();

        // ── The defect's ordering: arm the interval with NO app / registry. ──
        let _handle = {
            let spy_for_action = Rc::clone(&spy);
            interval(Duration::from_secs(3), move || {
                spy_for_action.set(spy_for_action.get() + 1);
            })
        };

        // Now the app starts. `WidgetApp::new` runs `Runtime::scope_run`, whose
        // `with_timer_scope` drains the pending queue into MAIN's registry.
        let mut app = fresh_app();

        // The queued interval is now ARMED against MAIN's registry.
        {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            assert!(
                rt.interval_registry_has_armed_for_test(),
                "[C1] an interval() armed before WidgetApp::new must be ARMED \
                 against MAIN's registry once the app starts — a silent no-op is \
                 the defect this card fixes"
            );
        }

        // (a) tick BEFORE the deadline ⇒ does not fire (anchored at
        // construct(real-now)+3s, slightly after `construct`).
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        assert_eq!(
            spy.get(),
            0,
            "[C1] the queued interval must NOT fire 1s in (deadline is ~3s out)"
        );

        // (b) tick PAST the deadline ⇒ fires.
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(4));
        }
        assert_eq!(
            spy.get(),
            1,
            "[C1] the interval armed BEFORE WidgetApp::new must fire after the \
             app starts — at HEAD it silently no-ops and this stays 0"
        );

        // (c) a further tick one period later fires AGAIN — it is a repeating
        // interval, not a one-shot (the J3 re-anchor still holds through the
        // queue path).
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(7));
        }
        assert_eq!(
            spy.get(),
            2,
            "[C1] the queued interval keeps its repeating beat after arming"
        );
    })
}

/// Observable 2 — after-start Live path is unchanged (regression guard).
#[test]
fn interval_armed_after_start_is_unchanged() {
    on_main(|| {
        let mut app = fresh_app();
        let spy = Rc::new(Cell::new(0u32));
        let construct = Instant::now();

        let _handle = {
            let spy_for_action = Rc::clone(&spy);
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            rt.scope_run(move || {
                interval(Duration::from_secs(3), move || {
                    spy_for_action.set(spy_for_action.get() + 1);
                })
            })
        };

        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        assert_eq!(
            spy.get(),
            0,
            "[C1] Live interval does not fire before its deadline"
        );

        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(4));
        }
        assert_eq!(
            spy.get(),
            1,
            "[C1] the already-working Live path (interval inside scope_run) still fires"
        );
    })
}

/// Observable 3 — dropped-before-registry cancels cleanly (no fire).
#[test]
fn interval_handle_dropped_before_registry_never_fires() {
    on_main(|| {
        let spy = Rc::new(Cell::new(0u32));
        let construct = Instant::now();

        // Arm with no registry, then DROP the handle before the app exists.
        {
            let spy_for_action = Rc::clone(&spy);
            let handle = interval(Duration::from_secs(3), move || {
                spy_for_action.set(spy_for_action.get() + 1);
            });
            drop(handle);
        }

        // The app starts and drains the queue — but the dropped handle's
        // entry is a dead `Weak`, so nothing arms.
        let mut app = fresh_app();
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.interval_registry_has_armed_for_test(),
                "[C1] a handle dropped before the registry existed must NOT arm"
            );
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(100));
        }
        assert_eq!(
            spy.get(),
            0,
            "[C1] a dropped-before-registry interval must never fire"
        );
    })
}
