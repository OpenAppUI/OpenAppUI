//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — LIFECYCLE-SWEEP CARD L5 (consumer G97): `timeout` /
//! `debounce` anchor on the INJECTABLE FRAME CLOCK, so `HeadlessHarness::advance`
//! fast-forwards them exactly as it fast-forwards `interval`.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # The invariant
//!
//! A one-shot [`timeout`] and the trailing [`debounce`] it powers anchor
//! `next_fire` on `openapp_platform::clock::now()` — the ONE frame clock every
//! time-driven framework path reads (animation deltas, `interval` anchoring,
//! overlay tweens, autohide deadlines). Under the headless harness that clock
//! is the harness's SYNTHETIC clock (`clock::set_override`), so
//! [`HeadlessHarness::advance`] moves timeouts/debounces forward by exactly the
//! stepped delta — WITHOUT real wall time passing and WITHOUT a second clock or
//! a per-timer flag.
//!
//! Consumer G97 measured the pre-clock symptom: a wall-anchored
//! (`Instant::now()`) debounce fed 100 keystrokes and fast-forwarded produced
//! ~90 writes instead of 1, because the harness's synthetic clock ran far
//! ahead of the frozen wall clock the timeout was anchored against, so the
//! surviving one-shot was ALREADY overdue on every frame. The fix (landed in
//! `ac672fc11`) is that `timeout`/`debounce` read the SAME clock `interval`
//! does; this file is the band-aid-immune harness-driven pin of that invariant.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why the witness advances the synthetic clock AHEAD of wall before arming
//! ────────────────────────────────────────────────────────────────────────
//!
//! `HeadlessHarness::new` seeds the synthetic clock at `Instant::now()`, so
//! synthetic and wall START ALIGNED. A timeout anchored on `Instant::now()`
//! (the pre-fix bug) is then INDISTINGUISHABLE from one anchored on
//! `clock::now()` — advancing the synthetic clock a little keeps them within a
//! few microseconds. To make the two clocks genuinely DIVERGE (and so make the
//! witness discriminate the fix from its revert), each arm first
//! `advance`s the synthetic clock far ahead of wall, THEN arms the
//! timeout/debounce. A wall-anchored timeout is then armed in the frozen PAST
//! relative to the synthetic clock and fires IMMEDIATELY (or on a bare tick),
//! while a clock-anchored one waits its full delay measured on the synthetic
//! clock. This is exactly the G97 fast-forward scenario.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay
//! ────────────────────────────────────────────────────────────────────────
//!
//! Revert the `openapp_platform::clock::now()` reads in `timeout()` /
//! `interval()` construction (`timer.rs`) back to `std::time::Instant::now()`:
//!
//! * `debounce_fed_100_synthetic_events_then_advanced_fires_exactly_once`
//!   RE-REDs — the wall-anchored surviving one-shot is overdue on the synthetic
//!   clock and fires on essentially every fed event (the G97 ~90-writes
//!   symptom), so the post-burst count is far above `baseline + 1`.
//! * `timeout_armed_on_the_synthetic_clock_fires_at_t0_plus_d_not_before_not_on_a_bare_tick`
//!   RE-REDs at the BARE-TICK arm — a wall-anchored timeout armed while the
//!   synthetic clock is already 100 s ahead is overdue, so a bare tick (which
//!   advances no synthetic time) fires it, breaking "not on a bare tick".
//!
//! Re-applying the clock reads returns both to GREEN.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Real-clock witness unchanged (card leg (c))
//! ────────────────────────────────────────────────────────────────────────
//!
//! `behav_p61_timeout_fires_once` / `behav_p61_debounce_trailing` run with NO
//! override installed (`clock::now()` falls back to `Instant::now()`) and drive
//! `advance_intervals_at` at chosen wall instants; they stay GREEN under this
//! card. This file adds the HARNESS-driven synthetic-clock leg those wall-clock
//! witnesses cannot express.
//!
//! Runs pinned to a singleton worker thread (`on_main`), the standing idiom for
//! this crate's `openapp-signals` / `Runtime`-touching integration tests.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{effect, Signal};
use openapp_widget::timer::{debounce, timeout};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the sibling C1 / p61 timer witnesses) ─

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

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

fn fresh_harness() -> HeadlessHarness<WidgetApp> {
    {
        let __w606_mount_app = WidgetApp::new(|| WidgetApp::root(InertBody));
        let __w606_mount_size = VIEWPORT;
        openapp_widget::test_support::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Card leg (a). A 1 s `debounce` fed 100 events at 10 ms SYNTHETIC spacing,
/// then `advance(1 s)`, writes its trailing output EXACTLY ONCE.
///
/// The synthetic clock is first advanced 5 s ahead of wall so a wall-anchored
/// (pre-fix) one-shot would be overdue and fire on nearly every event — the
/// G97 ~90-writes symptom this card kills. With the clock-anchored fix, the
/// surviving one-shot waits its full 1 s measured on the synthetic clock the
/// harness drives.
#[test]
fn debounce_fed_100_synthetic_events_then_advanced_fires_exactly_once() {
    on_main(|| {
        let mut harness = fresh_harness();

        // Move the synthetic clock 5 s AHEAD of wall (no real time passes).
        // A wall-anchored timeout armed after this is in the frozen past
        // relative to the synthetic clock; a clock-anchored one is not.
        harness.advance(Duration::from_secs(5));

        // Build src + debounce(1 s) + a recorder of every OBSERVED output value
        // (a real recorded buffer — the band-aid-immune observable, never a
        // tick return / deadline proxy) INSIDE the MAIN runtime scope so the
        // debounce's internal `timeout` registers with THIS runtime's registry.
        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let src = {
            let obs = Rc::clone(&observed);
            let rt = harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(move || {
                let src: Signal<i32> = Signal::new(0);
                let out = debounce(src.clone(), Duration::from_secs(1));
                // Every `out` change pushes its value. `persist()` so the
                // runtime scope is the sole owner (it lives for the runtime).
                effect(move || {
                    let v = out.get();
                    obs.borrow_mut().push(v);
                });
                src
            })
        };

        // Settle the construction-time debounce arm + the recorder's seed fire.
        // Count the baseline AFTER so we count only POST-BURST trailing writes.
        harness.tick();
        let baseline = observed.borrow().len();

        // ── BURST: 100 distinct events at 10 ms synthetic spacing. Each `set`
        //    re-arms the debounce one-shot (cancel-replace) at
        //    synthetic_now + 1 s; none becomes due during the burst. ──
        for v in 1..=100i32 {
            src.set(v);
            harness.advance(Duration::from_millis(10));
        }

        // No trailing output during the burst — the surviving one-shot is
        // still ~1 s ahead on the synthetic clock. A wall-anchored timeout
        // (AP#18 revert) would already be overdue and have fired on nearly
        // every event, so this count would be far above the baseline.
        assert_eq!(
            observed.borrow().len(),
            baseline,
            "[L5 / G97] no debounce output must be written DURING the burst — the \
             surviving one-shot is anchored 1 s ahead on the SYNTHETIC clock \
             advance() drives. A count above the baseline here means the one-shot \
             is anchored on the frozen WALL clock (Instant::now()) and fired on \
             nearly every fed event (the G97 ~90-writes symptom). Got {:?}",
            observed.borrow()
        );

        // Fast-forward past the 1 s debounce window on the synthetic clock.
        harness.advance(Duration::from_secs(1));

        assert_eq!(
            observed.borrow().len(),
            baseline + 1,
            "[L5 / G97] advancing the synthetic clock past the debounce window must \
             fire the trailing output EXACTLY ONCE. HeadlessHarness::advance moves \
             the injectable frame clock the timeout is anchored on, so the one \
             surviving one-shot fires and no other. Got {:?}",
            observed.borrow()
        );
        assert_eq!(
            observed.borrow().last().copied(),
            Some(100),
            "[L5 / G97] the single trailing output must equal the LAST fed input \
             (trailing-debounce semantics preserved across the fast-forward)."
        );
    })
}

/// Card leg (b). A `timeout` armed while the synthetic clock is already 100 s
/// ahead of wall fires at `t0 + delay` measured on the SYNTHETIC clock — not
/// before, and NOT on a bare tick (which advances no synthetic time).
///
/// The bare-tick arm is the discriminator: a wall-anchored timeout (AP#18
/// revert) armed 100 s in the synthetic future of wall is already overdue, so a
/// bare tick fires it; a clock-anchored timeout waits its full 10 s on the
/// synthetic clock.
#[test]
fn timeout_armed_on_the_synthetic_clock_fires_at_t0_plus_d_not_before_not_on_a_bare_tick() {
    on_main(|| {
        let mut harness = fresh_harness();

        // Push the synthetic clock 100 s ahead of wall (no real time passes).
        harness.advance(Duration::from_secs(100));

        let spy = Rc::new(Cell::new(0u32));
        let _handle = {
            let s = Rc::clone(&spy);
            let rt = harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            // Anchored on the synthetic clock → fires 10 s later on the
            // synthetic clock. Anchored on wall (revert) → armed in the frozen
            // past, overdue immediately relative to the 100-s-ahead synthetic.
            rt.scope_run(move || timeout(Duration::from_secs(10), move || s.set(s.get() + 1)))
        };

        // (b1) A BARE tick advances NO synthetic time → must NOT fire. This is
        // the AP#18 discriminator: a wall-anchored timeout is already overdue
        // on the synthetic clock and would fire here.
        harness.tick();
        assert_eq!(
            spy.get(),
            0,
            "[L5 / G97] a bare tick advances no synthetic time, so a timeout armed \
             on the frame clock must NOT fire. A 1 here means the timeout is \
             anchored on the frozen wall clock (Instant::now()) and was already \
             overdue relative to the 100-s-ahead synthetic clock — the AP#18 revert."
        );

        // (b2) Advance to just BEFORE the deadline (synthetic t0+5 s of the
        // 10 s delay) → still no fire.
        harness.advance(Duration::from_secs(5));
        assert_eq!(
            spy.get(),
            0,
            "[L5 / G97] the timeout must NOT fire before its delay elapses on the \
             synthetic clock (5 s into a 10 s timeout)."
        );

        // (b3) Advance to the deadline (synthetic t0+10 s) → fires exactly once.
        harness.advance(Duration::from_secs(5));
        assert_eq!(
            spy.get(),
            1,
            "[L5 / G97] the timeout must FIRE once the synthetic clock reaches \
             t0 + delay — HeadlessHarness::advance fast-forwards the injectable \
             frame clock the timeout is anchored on."
        );

        // (b4) Far past the deadline → the one-shot never re-fires.
        harness.advance(Duration::from_secs(100));
        assert_eq!(
            spy.get(),
            1,
            "[L5 / G97] a fired one-shot timeout must never run its action again."
        );
    })
}
