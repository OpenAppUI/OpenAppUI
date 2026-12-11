//! **P1.10.11 J2 — Frame pacing variance (wall-clock / scheduler timing
//! seam category).**
//!
//! ## What this test pins
//!
//! Per-frame state mutation count MUST be proportional to FRAME count,
//! NOT to wall-clock elapsed time. The framework is a per-frame state
//! machine (`Runtime::tick` increments `frame_counter` once per call,
//! drives signals through `SignalRuntime::flush`, then runs layout +
//! paint per ARCH §12.1 steps 1 → 4 → 6 → 8); any logic that scales
//! state mutation with wall-clock time (e.g. an "auto-increment if more
//! than 1s elapsed since last frame" branch) would silently introduce
//! a behavioral divergence between 30 Hz and 120 Hz simulated frame
//! cadence.
//!
//! ## Steady-idle skip lockstep (ARCH §15.3 `paint::idle_skip`)
//!
//! Commit 94ba92be landed the STEADY-IDLE SKIP: under engaged partial
//! repaint (opt-out default), a frame whose `DamageSet` is EMPTY (no
//! arena widget paint-dirty) with an unchanged frame fingerprint skips
//! the whole-canvas clear + widget walk and emits ONE
//! `paint::idle_skip` trace event INSTEAD of `frame::complete`
//! (ARCH §15.3 names table). Genuinely-idle frames now legitimately
//! paint NOTHING — so a back-to-back tick loop with no state change no
//! longer drives one `paint()` per tick.
//!
//! The pacing contract is therefore restated in terms of **per-frame
//! RECORDS**, not forced repaints: for `N` ticks, `painted + idle_skip
//! == N` (every frame is accounted for as exactly one of the two
//! mutually-exclusive per-frame records). Pacing is about FRAMES, not
//! about forcing a repaint on every tick. The teeth that catch the
//! wall-clock-coupling regression are preserved three ways:
//!
//!   1. **Accounting identity** `painted + idle_skip == N` — a
//!      wall-clock-coupled path that fired an EXTRA paint/skip (e.g. an
//!      `Instant::now()`-gated animation tick) would push the per-frame
//!      record total above `N`; a frame that vanished entirely (neither
//!      painted nor skip-recorded) would push it below.
//!   2. **Painted-frame floor** — every frame that carries genuine
//!      dirt (the all-dirty first frame; the first `:active`-transition
//!      MouseDown) MUST paint. An idle-skip swallowing a dirt-carrying
//!      frame is the regression this floor catches.
//!   3. **Cross-run equality** — the painted count AND the idle-skip
//!      count are identical at simulated 30 Hz and 120 Hz. A wall-clock
//!      delta leaking into `Runtime::tick` would diverge the two runs;
//!      because the framework is wall-clock-blind, the skip pattern is
//!      identical regardless of (simulated) cadence.
//!
//! Each `paint::idle_skip` is counted via an installed
//! [`TestSubscriber`] (the canonical idle-skip accounting subscriber —
//! same shape as `tests/phase1_8_outcome_trace.rs` and
//! `tests/phase1_counter_e2e.rs`). It is installed INSIDE the
//! `on_main` worker so the thread-affine global subscriber slot
//! captures the events the worker emits.
//!
//! ## Distinct from P1.10.1 cross-frame state stability
//!
//! P1.10.1 / AP#12 BINDING covers the **frame-relative** seam: state
//! persisted across frames (matrix, clip, save, paint, allocation)
//! must not leak frame N's mutations into frame N+1's begin_frame.
//! P1.10.11 J2 covers the **wall-clock-relative** seam: state
//! mutation count must scale with N (the frame count), NOT with the
//! wall-clock elapsed between frame 0 and frame N.
//!
//! Both are correctness invariants, but they catch different bug
//! shapes:
//!
//!   - P1.10.1 catches "frame N+1's begin_frame inherits frame N's
//!     dirty state" (the SA48 zoom-on-open carrier).
//!   - P1.10.11 J2 catches "the framework conflates frame ticks with
//!     wall-clock progress" — a future card adding an
//!     animation-driver-style frame-time-delta computation could
//!     introduce this if the delta is read from `Instant::now()`
//!     instead of being passed as a parameter or derived from
//!     `frame_counter`.
//!
//! ## Bug shape this catches
//!
//! - **A future runtime feature that ticks signals based on wall-clock
//!   delta.** Suppose a future card adds "if `Instant::now() - last_tick`
//!   exceeds 100ms, fire the queued animation tick." Such a hot-loop
//!   would behave correctly when frames arrive on a 60 Hz cadence but
//!   would silently produce DIFFERENT per-frame-record / state-mutation
//!   counts at 30 Hz (fewer per second of wall-clock) vs 120 Hz (more
//!   per second of wall-clock). J2 drives 30 ticks at a simulated 30 Hz
//!   cadence and 30 ticks at a simulated 120 Hz cadence — the per-frame
//!   record total (`painted + idle_skip`), the painted count, the
//!   idle-skip count, AND the event-driven signal-mutation count MUST
//!   match in both runs.
//! - **A future signal-flush optimization that batches across N
//!   wall-clock ms instead of per-tick.** Same regress shape — J2
//!   forces the contract.
//!
//! ## Why "simulated" cadence
//!
//! We do NOT need to actually wait 33ms or 8.3ms between ticks. The
//! framework's per-frame state machine is wall-clock-blind by design;
//! the SIMULATED cadence is the canonical "drive 30 ticks back-to-back"
//! shape that all existing per-frame tests use (e.g.
//! `runtime_observe_next_frame.rs`, `phase1_10_lifecycle_soak.rs`).
//! What changes between 30 Hz and 120 Hz in a REAL run is the
//! `Instant::now()` reading between calls; J2 establishes that ANY
//! observable on the framework SHOULD NOT vary with that delta.
//!
//! ## Production-side change discipline (AP#2)
//!
//! Zero production changes. The Runtime's `frame_counter` is the
//! per-frame observable; we read its consequence as the count of
//! `paint()` calls on a probe widget PLUS the `paint::idle_skip` events
//! the steady-idle skip emits in place of the widget walk. Their sum is
//! the per-frame record total, which scales 1:1 with `Runtime::tick`
//! calls (one record per frame, mutually exclusive).
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! Pure-logic + std + the per-window worker thread. No skia / winit.
//! Wall-clock < 50 ms total.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_trace::TestSubscriber;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton-worker harness ───────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── Probe widget — counts paint + signal-update interactions ────────────────

/// A minimal Widget that:
///   - Increments `paint_count` on every `paint()` call (one per frame).
///   - On `MouseDown`, increments a `Signal<i32>` counter (one per
///     dispatched click).
///
/// `paint_count` is the canonical "frames driven" observable.
/// `signal_value` is the canonical "events dispatched" observable.
/// Both MUST scale with N (the count of ticks / events), NOT with
/// any wall-clock delta.
struct PacingProbe {
    paint_count: Rc<Cell<u32>>,
    signal_value: Signal<i32>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for PacingProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for PacingProbe {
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
/// Build a runtime + PacingProbe pair. Returns `(runtime, paint_count_cell,
/// signal_value_for_read)`.
///
/// `signal_value_for_read` is a separate `Signal<i32>` handle (cheap Copy);
/// the probe holds its own clone. Reading via `.get()` after a flush
/// captures the latest value.
fn build_runtime_with_probe() -> (Runtime, Rc<Cell<u32>>, Signal<i32>, SignalScope) {
    let scope = SignalScope::new();
    let signal_value = scope.run(|| Signal::new(0_i32));
    let paint_count = Rc::new(Cell::new(0_u32));

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let probe = PacingProbe {
        paint_count: Rc::clone(&paint_count),
        signal_value: signal_value.clone(),
        _children: RefCell::new(Vec::new()),
    };
    let (id, _h) = runtime.arena_mut().insert(Box::new(probe));
    runtime.set_root(id);
    (runtime, paint_count, signal_value, scope)
}

/// Number of ticks each pacing run drives. The pacing contract is
/// "`painted + idle_skip == TICKS`" — one per-frame record per tick.
const TICKS: u32 = 30;

/// **J2.a — Per-frame RECORD count scales with FRAME count, NOT
/// wall-clock.**
///
/// Drive `TICKS` (30) ticks back-to-back at a "simulated 30 Hz"
/// cadence (no sleep — the simulated cadence is the count of ticks).
/// Drive 30 ticks at a "simulated 120 Hz" cadence. The probe is given
/// NO events and writes NO signal — every frame after the first is
/// GENUINELY idle (no paint-affecting state flows through any
/// production channel: no event dispatch, no `Signal::set`, no
/// pseudo-state transition, no resize/DPI/find-bar/popup/menu/overlay/
/// devtools fingerprint change). Under the steady-idle skip (commit
/// 94ba92be) such frames legitimately paint NOTHING and emit
/// `paint::idle_skip` instead — so this is a LOCKSTEP to the new
/// contract, NOT a production gap.
///
/// New contract (pacing = FRAMES, not forced repaints):
///   - The all-dirty FIRST frame paints (fresh inserts are all-dirty
///     per `DirtyBits::new_dirty`; the fingerprint starts `None` so the
///     first frame can never skip) → `painted == 1`.
///   - Frames 2..30 are steady-idle → `idle_skip == 29`.
///   - Accounting identity `painted + idle_skip == TICKS` holds: every
///     tick produced exactly one per-frame record.
///
/// Teeth preserved (each catches the wall-clock-coupling regression
/// the binding was built for):
///   - **Accounting identity** — a wall-clock-gated extra paint/skip
///     would push the per-frame record total above `TICKS`; a vanished
///     frame would push it below.
///   - **Painted-frame floor** — the all-dirty first frame MUST paint
///     (`painted >= 1`); a regression that idle-skipped a genuinely
///     dirty frame trips it.
///   - **Cross-run equality** — `painted` AND `idle_skip` are identical
///     at simulated 30 Hz and 120 Hz; a wall-clock delta leaking into
///     `Runtime::tick` would diverge the skip pattern between the runs.
#[test]
fn seam_wall_clock_j2a_paint_count_scales_with_frames_not_wall_clock() {
    on_main(|| {
        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Install the idle-skip accounting subscriber INSIDE the
        // on_main worker (the global subscriber slot is thread-affine;
        // the canonical idle-skip-counting shape from
        // tests/phase1_8_outcome_trace.rs). Drained between runs so each
        // run's idle-skip count is partitioned cleanly.
        let mut installed = TestSubscriber::install();

        // ── Run A: simulated 30 Hz cadence (30 ticks, no sleeps). ──
        let (mut runtime_30, paint_count_30, _sig_30, _scope_30) = build_runtime_with_probe();
        for _ in 0..TICKS {
            runtime_30.tick(&[], viewport, &mut painter);
        }
        let painted_30hz = paint_count_30.get();
        let idle_skip_30hz = installed
            .subscriber()
            .count_events_named("paint::idle_skip") as u32;

        // Drain Run A's records so Run B's idle-skip count starts from
        // zero (the subscriber accumulates across both runs otherwise).
        installed.subscriber_mut().drain();

        // ── Run B: simulated 120 Hz cadence (30 ticks, no sleeps). ──
        let (mut runtime_120, paint_count_120, _sig_120, _scope_120) = build_runtime_with_probe();
        for _ in 0..TICKS {
            runtime_120.tick(&[], viewport, &mut painter);
        }
        let painted_120hz = paint_count_120.get();
        let idle_skip_120hz = installed
            .subscriber()
            .count_events_named("paint::idle_skip") as u32;

        // ── Accounting identity: every tick is exactly one per-frame
        //    record (paint OR idle_skip). Catches a wall-clock-gated
        //    extra/missing per-frame record. ──
        assert_eq!(
            painted_30hz + idle_skip_30hz,
            TICKS,
            "J2.a (30Hz run): expected {TICKS} per-frame records for {TICKS} ticks \
             (painted {painted_30hz} + idle_skip {idle_skip_30hz}). Per-frame RECORD \
             count MUST scale 1:1 with tick count — a wall-clock-coupled path would \
             emit an extra (or drop a) per-frame record."
        );
        assert_eq!(
            painted_120hz + idle_skip_120hz,
            TICKS,
            "J2.a (120Hz run): expected {TICKS} per-frame records for {TICKS} ticks \
             (painted {painted_120hz} + idle_skip {idle_skip_120hz}). Per-frame RECORD \
             count MUST scale 1:1 with tick count, NOT with wall-clock elapsed."
        );

        // ── Painted-frame floor: the all-dirty first frame MUST paint
        //    in BOTH runs. Catches an idle-skip swallowing a genuinely
        //    dirty frame (the regression the original "every tick paints"
        //    oracle guarded). ──
        assert!(
            painted_30hz >= 1,
            "J2.a (30Hz run): painted-frame floor — the all-dirty FIRST frame must \
             paint (fresh inserts are all-dirty; fingerprint starts None so frame 1 \
             can never skip), got painted={painted_30hz}. A zero here means the skip \
             swallowed a frame that carried real dirt."
        );
        assert!(
            painted_120hz >= 1,
            "J2.a (120Hz run): painted-frame floor — the all-dirty FIRST frame must \
             paint, got painted={painted_120hz}."
        );

        // ── Cross-run equality: painted AND idle_skip identical across
        //    cadences. The original wall-clock-invariance teeth — a
        //    wall-clock delta leaking into Runtime::tick would diverge the
        //    skip pattern between simulated 30 Hz and 120 Hz. ──
        assert_eq!(
            painted_30hz, painted_120hz,
            "J2.a cross-run: painted count MUST be identical at simulated 30 Hz \
             ({painted_30hz}) and simulated 120 Hz ({painted_120hz}). Any divergence \
             reveals a wall-clock-coupled paint path in `Runtime::tick`."
        );
        assert_eq!(
            idle_skip_30hz, idle_skip_120hz,
            "J2.a cross-run: idle_skip count MUST be identical at simulated 30 Hz \
             ({idle_skip_30hz}) and simulated 120 Hz ({idle_skip_120hz}). Any \
             divergence reveals a wall-clock-coupled skip path in `Runtime::paint`."
        );

        drop(installed);
    });
}

/// **J2.b — Signal-mutation count scales with EVENT count, NOT
/// wall-clock.**
///
/// Drive 10 MouseDown events through `dispatch_event` + tick to flush.
/// Repeat the entire sequence with the same count of ticks but
/// nominally-different "cadence." Both runs produce the same
/// `signal_value` (10).
///
/// A future regression that adds a per-frame "auto-fire animation
/// tick" based on wall-clock delta would fail here at the 120 Hz
/// run — the longer-running-but-same-N-event run would have fired
/// EXTRA signal updates.
///
/// **Steady-idle skip: UNAFFECTED.** This oracle reads `signal_value`,
/// which is mutated by event dispatch (`Widget::handle` →
/// `Signal::update`) at tick step 1/3 — entirely upstream of, and
/// independent from, the step-8 paint pass where the idle skip lives.
/// The stored value is observable via `.get()` regardless of whether
/// the frame painted or idle-skipped, so this binding keeps its
/// original teeth verbatim (no lockstep needed — it is GREEN under both
/// the old and new contract).
#[test]
fn seam_wall_clock_j2b_signal_mutations_scale_with_events_not_wall_clock() {
    on_main(|| {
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

        // ── Run A — 10 clicks across 10 ticks, simulated 30 Hz. ──
        let (mut runtime_a, _paint_a, sig_a, _scope_a) = build_runtime_with_probe();
        // Initial tick to seed layout/bounds.
        runtime_a.tick(&[], viewport, &mut painter);
        for _ in 0..10 {
            runtime_a.tick(std::slice::from_ref(&click), viewport, &mut painter);
        }
        let value_a = sig_a.get();

        // ── Run B — 10 clicks across 10 ticks, simulated 120 Hz. ──
        let (mut runtime_b, _paint_b, sig_b, _scope_b) = build_runtime_with_probe();
        runtime_b.tick(&[], viewport, &mut painter);
        for _ in 0..10 {
            runtime_b.tick(std::slice::from_ref(&click), viewport, &mut painter);
        }
        let value_b = sig_b.get();

        assert_eq!(
            value_a, 10,
            "J2.b (30Hz run): expected signal_value=10 for 10 MouseDown events, \
             got {value_a}. Signal mutation count MUST scale 1:1 with event \
             dispatch count."
        );
        assert_eq!(
            value_b, 10,
            "J2.b (120Hz run): expected signal_value=10 for 10 MouseDown events, \
             got {value_b}. Signal mutation count MUST scale 1:1 with event \
             count, NOT with wall-clock elapsed."
        );
        assert_eq!(
            value_a, value_b,
            "J2.b cross-run: signal_value MUST be identical at simulated 30 Hz \
             ({value_a}) and simulated 120 Hz ({value_b}). Any divergence \
             reveals a wall-clock-coupled signal-mutation path."
        );
    });
}

/// **J2.c — Mixed 30Hz/120Hz interleaved within the SAME window: state
/// stays event-proportional, not wall-clock-proportional.**
///
/// Belt-and-braces: drive an interleaved cadence within a single
/// runtime instance (10 ticks at simulated 30Hz, then 10 ticks at
/// simulated 120Hz, then 10 more at 30Hz). Total phase ticks = 30;
/// total MouseDown events = 6 (interleaved across the run).
///
/// Two contracts, both wall-clock-INVARIANT:
///   - **Per-frame record count** over the 30 phase ticks =
///     `phase_painted + phase_idle_skip == 30` (the pacing contract,
///     restated for FRAMES not forced repaints under the steady-idle
///     skip — commit 94ba92be).
///   - **Signal-mutation count** = exactly 6 (one per MouseDown),
///     UNCHANGED from the original binding (event-driven, paint-
///     independent — see J2.b).
///
/// Steady-idle skip lockstep — why phase paints are NOT 30:
///   - The MouseDown handler writes `signal_value`, but NO widget reads
///     `signal_value` during paint, so the write marks nothing paint-
///     dirty. The probe is also NOT focusable, so the click does not
///     auto-focus. The ONE paint-affecting channel a MouseDown DOES
///     drive is the `:active` pseudo-state (`runtime.rs` T2 arm:
///     `set_pseudo_state_bit(id, pseudo::ACTIVE, true)` →
///     `mark_paint_dirty`). The FIRST MouseDown transitions
///     not-active→active and dirties the probe → that frame paints.
///   - Every subsequent MouseDown sees `:active` ALREADY set (the test
///     never sends a MouseUp to clear it), so `set_pseudo_state_bit`
///     returns `changed=false` → NO new dirt → that frame steady-idle-
///     skips. The idle ticks skip too. So exactly ONE phase frame
///     paints and the other 29 idle-skip — GENUINELY idle (no paint-
///     affecting state transitioned), a legitimate lockstep, NOT a
///     production gap.
///
/// Teeth preserved:
///   - **Accounting identity** `phase_painted + phase_idle_skip == 30`
///     — a wall-clock-coupled extra paint/skip would break it.
///   - **Painted-frame floor** `phase_painted >= 1` — the first
///     `:active`-transition frame MUST paint; a skip swallowing that
///     genuinely-dirty frame trips it.
///   - **Signal proportionality** `final_sig == 6` — verbatim original
///     teeth; a wall-clock-coupled signal path would mis-count.
#[test]
fn seam_wall_clock_j2c_interleaved_cadence_preserves_event_proportionality() {
    on_main(|| {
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

        let mut installed = TestSubscriber::install();
        let (mut runtime, paint_count, sig, _scope) = build_runtime_with_probe();
        runtime.tick(&[], viewport, &mut painter);
        let baseline_paints = paint_count.get();
        // Drain the seed tick's per-frame record so the idle-skip count
        // below partitions to the 30 PHASE ticks only (the seed frame is
        // all-dirty and emits `frame::complete`, not `paint::idle_skip`,
        // but draining keeps the accounting unambiguous).
        installed.subscriber_mut().drain();

        // Phase 1: 10 ticks at simulated 30Hz, 2 events at the start.
        for i in 0..10 {
            let events: Vec<UiEvent> = if i == 0 || i == 5 {
                vec![click.clone()]
            } else {
                vec![]
            };
            runtime.tick(&events, viewport, &mut painter);
        }

        // Phase 2: 10 ticks at simulated 120Hz, 2 events.
        for i in 0..10 {
            let events: Vec<UiEvent> = if i == 2 || i == 7 {
                vec![click.clone()]
            } else {
                vec![]
            };
            runtime.tick(&events, viewport, &mut painter);
        }

        // Phase 3: 10 more ticks at simulated 30Hz, 2 events.
        for i in 0..10 {
            let events: Vec<UiEvent> = if i == 1 || i == 8 {
                vec![click.clone()]
            } else {
                vec![]
            };
            runtime.tick(&events, viewport, &mut painter);
        }

        let final_paints = paint_count.get();
        let final_sig = sig.get();
        let phase_paints = final_paints - baseline_paints;
        let phase_idle_skips = installed
            .subscriber()
            .count_events_named("paint::idle_skip") as u32;

        // ── Accounting identity: every phase tick is exactly one
        //    per-frame record. Wall-clock cadence MUST NOT modulate the
        //    per-frame record count. ──
        assert_eq!(
            phase_paints + phase_idle_skips,
            30,
            "J2.c: 30 interleaved ticks must produce exactly 30 per-frame records \
             across phases (painted {phase_paints} + idle_skip {phase_idle_skips}). \
             Wall-clock cadence MUST NOT modulate the per-frame record count."
        );

        // ── Painted-frame floor: the first `:active`-transition MouseDown
        //    frame carries genuine dirt and MUST paint. Catches a skip
        //    swallowing a genuinely-dirty frame. ──
        assert!(
            phase_paints >= 1,
            "J2.c: painted-frame floor — the first MouseDown transitions the probe's \
             `:active` pseudo-state and MUST paint, got phase_paints={phase_paints}. \
             A zero means the steady-idle skip swallowed a frame that carried real \
             pseudo-state dirt."
        );

        // ── Signal proportionality (VERBATIM original teeth): 6 events →
        //    6 mutations, regardless of (simulated) cadence. ──
        assert_eq!(
            final_sig, 6,
            "J2.c: 6 MouseDown events across 30 interleaved ticks must produce \
             signal_value=6; got {final_sig}. Wall-clock cadence MUST NOT \
             modulate signal-mutation count."
        );

        drop(installed);
    });
}
