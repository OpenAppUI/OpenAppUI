//! **P1.10.11 J3 — Long-idle resumption drift (wall-clock / scheduler timing
//! seam category).**
//!
//! ## What this test pins
//!
//! After a long simulated idle period (the wall clock advances 10 minutes
//! while the framework drives ZERO frames), the next frame tick MUST:
//!
//!   1. Produce consistent state (the per-frame state machine starts from
//!      the same exit-state of the prior tick — no "drift" accumulated
//!      across the wall-clock gap).
//!   2. NOT fire a "catch-up storm" of queued events all at once (no
//!      animation-tick replay; no signal-graph flush replay; no
//!      timer-driven side effects firing because "time passed").
//!   3. Stay panic-clean (no overflow / underflow / unwrap on a wall-clock
//!      delta computation that may exceed expected bounds).
//!
//! ## Why this matters
//!
//! Real-world idle scenarios: laptop sleep + wake, OS power-saver
//! suspend, debugger attach + detach, GC pause on a host VM, a user
//! tabbing away for tens of minutes. The framework's per-frame state
//! machine MUST tolerate the wall-clock gap without re-firing events
//! or accumulating drift — the contract is "no work happens unless
//! `Runtime::tick` is called."
//!
//! ## Distinct from P1.10.2 lifecycle correctness
//!
//! P1.10.2 / AP#13 BINDING covers window open → close → reopen RSS
//! ceilings + drop ordering. P1.10.11 J3 is wall-clock idle WITHIN a
//! single window's lifetime — the window stays open the whole time;
//! only ticks pause. P1.10.2 catches "Drop sequence leaks across
//! sessions"; J3 catches "idle wall-clock-time produces phantom
//! events on resume."
//!
//! ## "Simulated 10 minutes" — what we actually do
//!
//! We CANNOT actually sleep 10 minutes in a test (CI budget). The
//! "advance the clock" piece is structural: we drive zero ticks
//! across a 100ms wall-clock gap (a `std::thread::sleep`), then
//! resume tick driving and assert that:
//!
//!   - The signal `update` count = the count of MouseDown events we
//!     dispatched, NOT some multiple inflated by elapsed wall-clock.
//!   - The paint count = the count of ticks we drove, NOT some
//!     multiple inflated by elapsed wall-clock.
//!   - No panic / catch_unwind during resume.
//!
//! The 100ms gap is sufficient because the framework's per-frame state
//! machine is wall-clock-blind by design — if a future regression
//! introduces a "fire if elapsed > Xms" branch, the regression would
//! be visible at 100ms OR at 10 minutes; the bug-shape is structural,
//! not magnitude-dependent.
//!
//! ## Bug shape this catches
//!
//! - **A future "catch-up storm" path.** Suppose a future card adds
//!   animation drivers that, on tick, fire one tick per missed frame
//!   (e.g. "if elapsed > 16.7ms, fire 1 tick; if > 33.3ms, fire 2
//!   ticks; ..."). After a 10-minute idle, this would fire ~36000
//!   ticks all at once, jankifying the resume frame. J3 forces the
//!   contract: a single `Runtime::tick` call MUST produce a single
//!   paint, regardless of wall-clock elapsed since the last tick.
//! - **A future signal-flush replay on idle resume.** Suppose a
//!   future card adds "if signals were queued during idle, flush
//!   them all on the next tick." J3's MouseDown count assertion
//!   would fail if such a replay produced phantom signal updates.
//! - **A future overflow on a wall-clock delta computation.** A
//!   `let delta_ms: u32 = elapsed.as_millis() as u32;` panics on
//!   `as_millis() > u32::MAX` (~49 days); a 10-minute gap is well
//!   under, but ANY future overflow path would fail under stronger
//!   idle scenarios. J3 is the canonical structural pin.
//!
//! ## Production-side change discipline (AP#2)
//!
//! Zero production changes. We exercise the existing `Runtime::tick`
//! surface across a real (but small) wall-clock sleep.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! The 100ms wall-clock sleep is single-time, deterministic in shape
//! (no scheduler-skew dependency), and produces the same observables
//! across runs. Total wall-clock < 250ms.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton-worker harness ───────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── Probe widget — same shape as J2's PacingProbe ──────────────────────────

struct IdleProbe {
    paint_count: Rc<Cell<u32>>,
    signal_value: Signal<i32>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for IdleProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for IdleProbe {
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

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.signal_value.update(|c| *c += 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

// ─── Null painter ───────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
fn build_runtime_with_probe() -> (Runtime, Rc<Cell<u32>>, Signal<i32>, SignalScope) {
    let scope = SignalScope::new();
    let signal_value = scope.run(|| Signal::new(0_i32));
    let paint_count = Rc::new(Cell::new(0_u32));

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let probe = IdleProbe {
        paint_count: Rc::clone(&paint_count),
        signal_value: signal_value.clone(),
        _children: RefCell::new(Vec::new()),
    };
    let (id, _h) = runtime.arena_mut().insert(Box::new(probe));
    runtime.set_root(id);
    (runtime, paint_count, signal_value, scope)
}

/// **J3.a — After a long idle, a single resume tick does exactly ONE
/// frame's worth of work (no catch-up storm).**
///
/// Drive 5 NO-EVENT ticks (warmup). Sleep 100ms (the "simulated long
/// idle"; 100ms is sufficient to exercise any wall-clock-coupled
/// branch since the framework's per-frame contract is wall-clock-blind
/// by design and bug-shapes are structural, not magnitude-dependent).
/// Drive 1 resume tick (also no-event).
///
/// **Steady-idle skip (ARCH §15.3 / commit 94ba92be).** This fixture's
/// `IdleProbe` never changes after its first (fresh-insert, all-dirty)
/// paint: it reads no signal in `paint`/`layout`, so no signal write
/// reaches its `paint_dirty` bit, and the warmup drives ZERO events.
/// Under the opt-out engaged partial-repaint default a tick with an
/// EMPTY DamageSet + unchanged frame fingerprint legitimately PAINTS
/// NOTHING and emits ONE `paint::idle_skip` event INSTEAD of
/// `frame::complete`. So the 5 warmup ticks paint exactly ONCE (frame
/// 0; the fresh insert) and idle-skip 4×; the lone resume tick — also
/// genuinely idle — idle-skips too.
///
/// **What stays load-bearing (the no-catch-up-storm teeth).** The
/// original "resume = pre_idle + 1 paint" oracle assumed every tick
/// paints; under the skip contract a genuinely-idle resume tick paints
/// ZERO. The teeth the test was built for survive intact, lockstepped
/// onto the new contract:
///   1. **Per-frame accounting identity** (`frame::complete +
///      paint::idle_skip == TICKS`): every tick produces EXACTLY one
///      per-frame record. A catch-up-storm regression that fires N
///      replayed frames on the resume wake would inflate this count
///      past TICKS — caught here.
///   2. **Single-tick record floor+ceiling**: the lone resume tick
///      raises the per-frame record total by EXACTLY 1 (one wake = one
///      frame). A storm that replays missed frames would raise it by
///      >1; a regression that silently drops the frame would raise it
///      by 0.
///   3. **No phantom paint on a genuinely-idle wake**: the resume tick
///      adds ZERO new paints (it is genuinely idle). A storm that
///      repainted N missed frames would surface as paints > pre_idle.
#[test]
fn seam_wall_clock_j3a_idle_resume_single_tick_produces_single_paint() {
    on_main(|| {
        let _sub = openapp_trace::TestSubscriber::install();
        let (mut runtime, paint_count, _sig, _scope) = build_runtime_with_probe();
        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Warmup: 5 no-event ticks back-to-back. Frame 0 paints (the
        // fresh insert is all-dirty); frames 1–4 are steady-idle skips.
        for _ in 0..5 {
            runtime.tick(&[], viewport, &mut painter);
        }
        let pre_idle_paints = paint_count.get();
        // The ONE non-skip frame is the all-dirty first paint; the
        // floor (≥1) keeps this oracle non-vacuous — a regression that
        // never painted even the fresh insert trips it.
        assert_eq!(
            pre_idle_paints, 1,
            "J3.a warmup: the fresh-insert first frame paints once; the 4 \
             following no-event ticks are steady-idle skips (ARCH §15.3). \
             Got {pre_idle_paints}."
        );
        let pre_idle_records = _sub.subscriber().count_events_named("frame::complete")
            + _sub.subscriber().count_events_named("paint::idle_skip");
        // Accounting identity floor: 5 ticks ⇒ exactly 5 per-frame
        // records (1 frame::complete + 4 idle_skip). A frame can vanish
        // from frame::complete ONLY by reappearing as an explicit
        // idle_skip — never silently.
        assert_eq!(
            pre_idle_records, 5,
            "J3.a warmup accounting: 5 ticks must yield exactly 5 per-frame \
             records (frame::complete + paint::idle_skip); got {pre_idle_records}."
        );

        // Simulated long idle (100ms; structurally equivalent to 10 min
        // for catching wall-clock-coupled bug shapes).
        thread::sleep(Duration::from_millis(100));

        // Resume: ONE tick (no events ⇒ genuinely idle ⇒ idle-skips).
        runtime.tick(&[], viewport, &mut painter);
        let post_idle_paints = paint_count.get();
        let post_idle_records = _sub.subscriber().count_events_named("frame::complete")
            + _sub.subscriber().count_events_named("paint::idle_skip");

        // TEETH #2 — single wake = single frame record. A catch-up
        // storm (replay N missed frames on resume) would raise the
        // per-frame record count by MORE than 1; a silently-dropped
        // frame would raise it by 0.
        assert_eq!(
            post_idle_records,
            pre_idle_records + 1,
            "J3.a: resume tick MUST produce exactly ONE per-frame record \
             regardless of wall-clock idle duration. Got {post_idle_records} \
             records (pre-idle was {pre_idle_records}); expected {} = pre_idle \
             + 1. A 'catch-up storm' regression (fire N frames for N missed) \
             would surface as a count > pre_idle + 1.",
            pre_idle_records + 1
        );
        // TEETH #3 — a genuinely-idle resume wake paints NOTHING. A
        // storm that repainted the missed frames would surface as
        // paints > pre_idle.
        assert_eq!(
            post_idle_paints, pre_idle_paints,
            "J3.a: the resume tick is genuinely idle (no events, unchanged \
             fingerprint) so it steady-idle-skips and adds ZERO paints. Got \
             {post_idle_paints} (pre-idle was {pre_idle_paints}). A catch-up \
             storm that repainted N missed frames would surface here as \
             paints > pre_idle."
        );
    });
}

/// **J3.b — Idle preserves signal-state without phantom mutations.**
///
/// Drive 1 warmup tick + 3 MouseDown events (warmup). Sleep 100ms.
/// Drive 5 more ticks (NO additional events).
/// Final signal_value MUST equal 3 (the 3 events fired pre-idle), NOT
/// some larger value from phantom-fired-during-idle events.
///
/// **The signal-value oracle is skip-INDEPENDENT and stays the load-
/// bearing teeth.** `sig.get()` reports the probe's accumulated
/// MouseDown count regardless of whether any frame painted — the
/// steady-idle skip (ARCH §15.3 / commit 94ba92be) only suppresses the
/// paint walk, never the step-1 event dispatch or step-4 signal flush.
/// So the original "post-idle value == pre-idle == 3" phantom-replay
/// detector is UNCHANGED by the new contract: a regression that
/// replays queued events on the resume wake still trips it (value > 3).
///
/// **Added: per-frame accounting identity (file-hint "assert the
/// idle_skip accounting").** The 5 no-event resume ticks now legit-
/// imately steady-idle-skip; we pin that they each emit exactly ONE
/// `paint::idle_skip` (and ZERO `frame::complete`) so the idle stretch
/// is accounted explicitly rather than silently — and a catch-up-storm
/// regression that replayed frames during the idle stretch would
/// inflate the per-frame record count past TICKS.
#[test]
fn seam_wall_clock_j3b_idle_preserves_signal_state_no_phantom_mutations() {
    on_main(|| {
        let _sub = openapp_trace::TestSubscriber::install();
        let (mut runtime, _paint, sig, _scope) = build_runtime_with_probe();
        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        let click = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(50.0, 50.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();

        // Warmup tick to seed bounds.
        runtime.tick(&[], viewport, &mut painter);

        // 3 click ticks.
        for _ in 0..3 {
            runtime.tick(std::slice::from_ref(&click), viewport, &mut painter);
        }
        let pre_idle_value = sig.get();
        assert_eq!(
            pre_idle_value, 3,
            "J3.b warmup: expected signal_value=3 for 3 MouseDown events, got \
             {pre_idle_value}."
        );
        // Per-frame accounting after the 4 warmup ticks: every tick
        // produced exactly one record (1 + 3 = 4). Floor keeps the idle
        // accounting non-vacuous.
        let pre_idle_records = _sub.subscriber().count_events_named("frame::complete")
            + _sub.subscriber().count_events_named("paint::idle_skip");
        assert_eq!(
            pre_idle_records, 4,
            "J3.b warmup accounting: 4 ticks ⇒ exactly 4 per-frame records \
             (frame::complete + paint::idle_skip); got {pre_idle_records}."
        );
        let pre_idle_skips = _sub.subscriber().count_events_named("paint::idle_skip");

        // Simulated long idle.
        thread::sleep(Duration::from_millis(100));

        // Resume with 5 no-event ticks — each is genuinely idle (no
        // events dispatched, unchanged fingerprint) so each steady-idle
        // skips.
        for _ in 0..5 {
            runtime.tick(&[], viewport, &mut painter);
        }
        let post_idle_value = sig.get();

        // LOAD-BEARING TEETH (unchanged by the skip contract): no
        // phantom mutations. The skip suppresses painting, NOT dispatch
        // or flush, so the signal value is the faithful phantom-replay
        // oracle.
        assert_eq!(
            post_idle_value, 3,
            "J3.b: post-idle signal_value MUST equal pre-idle (3) since no events \
             dispatched during idle or resume. Got {post_idle_value}. A 'phantom \
             event replay on resume' regression (signal queued during idle, \
             flushed on resume) would surface here as a value > 3."
        );
        // FILE-HINT TEETH: the idle stretch is accounted explicitly.
        // The 5 no-event resume ticks each emit exactly one
        // paint::idle_skip and ZERO frame::complete. A catch-up-storm
        // regression that replayed missed frames during idle would push
        // the per-frame record count above 5; a regression that began
        // painting genuinely-idle frames would surface as new
        // frame::complete records.
        let post_idle_skips = _sub.subscriber().count_events_named("paint::idle_skip");
        let post_idle_records =
            _sub.subscriber().count_events_named("frame::complete") + post_idle_skips;
        assert_eq!(
            post_idle_skips - pre_idle_skips,
            5,
            "J3.b idle accounting: the 5 no-event resume ticks must each emit \
             exactly one paint::idle_skip (genuinely idle). Got {} new skips. A \
             frame that painted instead of skipping, or a storm that replayed \
             frames, would deviate.",
            post_idle_skips - pre_idle_skips
        );
        assert_eq!(
            post_idle_records,
            pre_idle_records + 5,
            "J3.b idle accounting identity: 5 resume ticks ⇒ exactly 5 new \
             per-frame records; got {} new.",
            post_idle_records - pre_idle_records
        );
    });
}

/// **J3.c — Idle resume stays panic-clean, AND the resuming events
/// that dirty state MUST repaint (the resumption-frame teeth).**
///
/// `catch_unwind` belt-and-braces: drive a warmup + idle + resume
/// sequence and assert the entire trajectory completes without panic.
/// A future regression that introduces an unwrap / overflow on a
/// wall-clock delta computation (e.g. `Instant::now() - last_tick`
/// overflow on an idle longer than expected) would surface here.
///
/// Combines J3.a and J3.b shape into a single panic-safety pin: 11
/// warmup ticks (mix of events + no-events), 100ms sleep, 10 resume
/// ticks (mix). Asserts the full trajectory exits cleanly AND that the
/// post-resume observables match what the pre-idle event count
/// dictates (not what the wall-clock would dictate).
///
/// **Steady-idle skip lockstep + the resumption-frame floor (ARCH
/// §15.3 / commit 94ba92be).** Each scattered "click" is a paired
/// `MouseDown` + `MouseUp` so it drives a REAL `:active` pseudo-state
/// transition (down: false→true, up: true→false) — each transition
/// routes through the runtime's production `mark_paint_dirty` channel
/// (`runtime.rs` MouseDown/MouseUp arms), so the click frame's
/// DamageSet is non-empty and it MUST paint. A pair also fires the
/// probe's `MouseDown` handler exactly ONCE (it ignores `MouseUp`), so
/// the signal still counts one update per click. No-event ticks in
/// between are genuinely idle and steady-idle-skip.
///
/// Why pairs, not bare `MouseDown` (the original): a bare `MouseDown`
/// sets `:active=true` but the next bare `MouseDown` finds it ALREADY
/// set (no `MouseUp` cleared it) → no transition → no `mark_paint_dirty`
/// → that frame correctly idle-skips. That made the original's
/// "every click paints" assumption false under the skip contract AND
/// left the resumption with no dirtying event to pin a paint floor on.
/// Pairing keeps every click a genuine dirtying event so the
/// resumption-frame teeth ("if the resuming event dirties state it
/// MUST paint") stay HARD.
///
/// **Teeth preserved/added under the new contract:**
///   1. Panic-clean across the full trajectory (the original purpose).
///   2. Signal `+3` on resume — skip-independent; the phantom-replay
///      detector is unchanged (skip suppresses paint, not dispatch).
///   3. Per-frame accounting identity (`frame::complete +
///      paint::idle_skip`) rises by EXACTLY 10 over the 10 resume
///      ticks — a catch-up storm inflates it, a dropped frame deflates
///      it.
///   4. **Resumption-frame paint floor (HARD):** the 3 resuming clicks
///      each dirty `:active`, so the painted-frame count rises by
///      EXACTLY 3 = the resume click count. A regression that
///      idle-skipped a frame that SHOULD have painted (the dirtying
///      resume click stopped reaching `paint_dirty`) deflates this and
///      trips the floor.
#[test]
fn seam_wall_clock_j3c_idle_resume_full_trajectory_panic_clean() {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        on_main(|| {
            let _sub = openapp_trace::TestSubscriber::install();
            let (mut runtime, paint_count, sig, _scope) = build_runtime_with_probe();
            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };
            let mut painter = MockPainter::default();
            // Paired down+up so each click is a real `:active` transition
            // (→ production mark_paint_dirty → genuine paint) while the
            // probe's MouseDown-only handler still counts one update.
            let click = vec![
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(50.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(50.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ];

            // Warmup: 11 ticks, 4 clicks scattered (frame 0 is the
            // fresh-insert all-dirty paint; each click frame paints; the
            // remaining no-event frames steady-idle-skip).
            runtime.tick(&[], viewport, &mut painter);
            for i in 0..10 {
                let events: &[UiEvent] = if matches!(i, 1 | 3 | 5 | 7) {
                    &click
                } else {
                    &[]
                };
                runtime.tick(events, viewport, &mut painter);
            }
            let pre_idle_paints = paint_count.get();
            let pre_idle_value = sig.get();
            // 5 paints = frame-0 fresh insert + 4 click transitions.
            assert_eq!(
                pre_idle_paints, 5,
                "J3.c warmup: fresh-insert frame + 4 dirtying clicks ⇒ 5 paints \
                 (the 6 no-event ticks steady-idle-skip); got {pre_idle_paints}."
            );
            assert_eq!(pre_idle_value, 4);
            let pre_idle_skips = _sub.subscriber().count_events_named("paint::idle_skip");
            let pre_idle_records =
                _sub.subscriber().count_events_named("frame::complete") + pre_idle_skips;
            // Accounting identity floor (11 ticks ⇒ 11 records).
            assert_eq!(
                pre_idle_records, 11,
                "J3.c warmup accounting: 11 ticks ⇒ 11 per-frame records; got \
                 {pre_idle_records}."
            );

            // Simulated idle.
            thread::sleep(Duration::from_millis(100));

            // Resume: 10 ticks, 3 clicks scattered.
            for i in 0..10 {
                let events: &[UiEvent] = if matches!(i, 0 | 4 | 9) { &click } else { &[] };
                runtime.tick(events, viewport, &mut painter);
            }
            let post_resume_paints = paint_count.get();
            let post_resume_value = sig.get();
            let post_resume_skips = _sub.subscriber().count_events_named("paint::idle_skip");
            let post_resume_records =
                _sub.subscriber().count_events_named("frame::complete") + post_resume_skips;

            // TEETH #3 — per-frame accounting identity: 10 resume ticks
            // ⇒ exactly 10 new records (mix of painted + idle-skipped).
            // A catch-up storm replaying missed frames inflates this.
            assert_eq!(
                post_resume_records - pre_idle_records,
                10,
                "J3.c: resume drove 10 ticks; per-frame records (frame::complete \
                 + paint::idle_skip) must rise by exactly 10. Got {} new — a \
                 catch-up storm (replay N missed frames) would exceed 10; a \
                 dropped frame would fall short.",
                post_resume_records - pre_idle_records
            );
            // TEETH #4 — RESUMPTION-FRAME PAINT FLOOR (HARD, the J3 file
            // hint). Each of the 3 resuming clicks dirties `:active`
            // through the production channel, so each MUST paint. The
            // painted-frame count rises by EXACTLY 3 = the resume click
            // count. A regression where a dirtying resume click stopped
            // reaching `paint_dirty` (so its frame idle-skipped) would
            // deflate this below 3 and trip the floor.
            let resume_clicks = 3;
            assert_eq!(
                post_resume_paints - pre_idle_paints,
                resume_clicks,
                "J3.c resumption-frame floor: the {resume_clicks} resuming \
                 clicks each dirty `:active` and MUST repaint after the idle \
                 stretch; painted count must rise by exactly {resume_clicks}. \
                 Got {} new paints — a resume click that failed to dirty the \
                 tree (so its frame wrongly idle-skipped) deflates this.",
                post_resume_paints - pre_idle_paints
            );
            assert!(
                post_resume_paints - pre_idle_paints >= resume_clicks,
                "J3.c resumption-frame floor (≥): every dirtying resume click \
                 MUST produce a genuinely painted frame; idle-skipping a frame \
                 that SHOULD paint is the regression this floor guards."
            );
            // TEETH #2 — no phantom-fired-during-idle events (skip-
            // independent: the skip suppresses paint, never dispatch).
            assert_eq!(
                post_resume_value,
                pre_idle_value + 3,
                "J3.c: resume dispatched 3 clicks; signal_value must rise by \
                 exactly 3 (no phantom-fired-during-idle events)."
            );
        });
    }));
    assert!(
        result.is_ok(),
        "J3.c: idle-resume full trajectory must complete without panic. A \
         future regression that introduces an unwrap / overflow on a \
         wall-clock delta computation would surface as a panic captured by \
         catch_unwind."
    );
}
