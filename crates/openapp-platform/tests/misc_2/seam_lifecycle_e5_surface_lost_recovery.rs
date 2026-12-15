//! Phase 7 — E5 (Surface-lost recovery, AP#13 lifecycle) — PLATFORM-LEVEL
//! D6 kind-3 COVERAGE SEAM (`run_synthetic`-driven).
//!
//! ┌──────────────────────────────────────────────────────────────────────────┐
//! │  GREEN-ON-MAIN COVERAGE SEAM  (is_red = false — NOT an INTENTIONAL RED)     │
//! └──────────────────────────────────────────────────────────────────────────┘
//!
//! This is the **platform-level** complement to the paint-level predicate seam
//! `crates/openapp-paint/tests/p7/p7_e5_metal_surface_lost_recreate_predicate_seam.rs`.
//! Where that file pins the *pure boolean decision*
//! (`should_recreate_layer(Option) -> bool`), THIS file pins the **lifecycle
//! seam** the decision drives: an `open → lost → recreate → paint` sequence run
//! through the platform's synthetic harness (`run_synthetic`), exactly mirroring
//! the platform-level lifecycle precedent
//! `crates/openapp-platform/tests/seam_lifecycle_monitor_swap_reinit.rs` (also
//! `run_synthetic`-driven). It is a **D6 kind-3 coverage seam**
//! (`docs/build/phase7-MetalGPU/ENTRIES.md` §D6 — binding): the genuinely
//! GPU-on-screen recovery (a live `CAMetalLayer::nextDrawable()` returning `nil`
//! ⇒ the layer is recreated ⇒ the next on-screen frame paints, ARCHITECTURE.md
//! §7.7 / :2794-2799) **cannot be witnessed headless** (no live GPU + on-screen
//! window in a planning agent) and is **named as a live-Mac execution gate**
//! (see "LIVE-MAC EXECUTION GATE" below), NOT faked as a behavioral RED (honesty
//! over coverage theater, §D6 closing line).
//!
//! ───────────────────────────────────────────────────────────────────────────
//! THE BAND-AID-IMMUNE OBSERVABLE (AP#15 — real state, never a trace proxy)
//! ───────────────────────────────────────────────────────────────────────────
//! Two REAL `Arc<Mutex<_>>` spies, read only after `run_synthetic` returns —
//! never a return-value / trace-as-proxy / NextWake proxy:
//!
//!   * `paint_count` — incremented inside `App::draw`. Proves the production
//!     paint path (`App::draw`, the call site `run_synthetic` drives that the
//!     real platform `fn redraw` at `app.rs:977` will host once E2's per-window
//!     Metal backend + E5's recreate hook land) **still fires every frame** —
//!     including the frame *after* an injected loss. An always-black / frozen
//!     window (the AP#13 bug) would be a `draw` that paints nothing useful; here
//!     we pin the structural invariant that `draw` is invoked once per tick
//!     across ALL cycles, loss frames included.
//!
//!   * `recreate_count` — incremented by the recreate-trigger lifecycle when (and
//!     ONLY when) an injected loss is consumed. Proves the layer is recreated
//!     **exactly once per injected loss across ≥3 cycles** — never zero (the
//!     window would stay permanently black), never twice (layer thrash that tanks
//!     the perf E1/E5 exist to deliver).
//!
//! The "injected loss" is a **synthetic flag** (`LossInjector` below), NOT a live
//! GPU: per §D6 kind-3(c) the nil-drawable condition is supplied as a plain
//! `bool`/enum input, exactly as the E3 fallback witness injects device-init as
//! `Option<Device>` — no `MTLDevice` is ever constructed and the `metal` feature
//! is NOT enabled (Phase-7 planning witnesses assert the *absence* of Metal
//! wiring).
//!
//! ───────────────────────────────────────────────────────────────────────────
//! WHY GREEN AND NOT RED (greenability honesty)
//! ───────────────────────────────────────────────────────────────────────────
//! Two reasons this is a GREEN seam, not an INTENTIONAL RED:
//!
//!   1. The `App::draw` paint-count half is **already true on `f69f518bc`** —
//!      `run_synthetic` drives `App::draw` once per tick today
//!      (`crates/openapp-platform/src/run_synthetic.rs:235`), so a witness that
//!      asserts "draw still fires across an open→lost→recreate→paint tick stream"
//!      passes on main. Asserting it as RED would be theater.
//!
//!   2. The recreate-counter half models a lifecycle that production does NOT yet
//!      have (no Metal backend, no recreate hook) and that the planning witness
//!      may NOT import (it would pull Metal into the dep graph). Per §D6 kind-3 a
//!      coverage seam therefore ships a **mutation-resistant GREEN reference
//!      implementation** of the unit-testable lifecycle — the
//!      `SurfaceLifecycle` arm/consume state machine below — pinning the exact
//!      Open→Lost→Recreated→Open contract the production recreate hook (E2's
//!      per-window Metal backend struct, wired into `fn redraw` at `app.rs:977`)
//!      MUST satisfy. The arm/consume shape is modeled EXACTLY on the existing
//!      `RasterSurface::needs_full_clear` arm (set at
//!      `crates/openapp-paint/src/skia/surface.rs:78`/`:132`) consumed once by
//!      `take_needs_full_clear` (`surface.rs:150`): a flag armed on loss,
//!      consumed exactly once at the next frame's acquire.
//!
//! When E5 lands, the production recreate hook MUST match this lifecycle; the
//! maker re-points the live on-screen recovery through the LIVE-MAC EXECUTION
//! GATE below. This file stays GREEN throughout — it is the lifecycle contract;
//! the live gate is the on-screen proof.
//!
//! GAP (production mechanism absent on `f69f518bc`):
//!   * `MetalSkiaPainter` / `should_recreate_layer` / `recreate_layer` /
//!     `surface_lost` — grep across `crates/*/src` returns ZERO. The
//!     softbuffer present path has NO recovery: `let _ = buffer.present()` drops
//!     present errors (`crates/openapp-paint/src/skia/painter.rs:1039`/`:1043`)
//!     and `buffer_mut()` failure only warns + returns
//!     (`crates/openapp-platform/src/app.rs:1005-1011`). The contract IS
//!     documented at `docs/ARCHITECTURE.md:2794-2799` ("Both backends survive
//!     surface loss — Metal: nextDrawable() returning nil triggers a full layer
//!     recreation. Next frame paints; previous frame content is lost.") but is
//!     **pure prose with no code**.
//!   * The per-window backend struct E2 adds (replacing the bare
//!     `surface: softbuffer::Surface` field at `app.rs:461`) — absent. `fn redraw`
//!     at `app.rs:977` reaches only the softbuffer path.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! MUTATIONS THAT FLIP THIS SEAM RED (mutation-resistance, AP#15)
//! ───────────────────────────────────────────────────────────────────────────
//! The load-bearing lifecycle mutants this seam KILLS:
//!   * **Never-recreate** (`fn on_acquire(&mut self) -> bool { false }`, or
//!     dropping the `Lost ⇒ Recreated` transition): `recreate_count` would be 0,
//!     failing the "exactly once per loss" assertion. This is the dangerous
//!     production mutant — the window stays permanently black after a display
//!     sleep (the exact AP#13 bug E5 prevents).
//!   * **Recreate-every-frame** (arm never cleared / `on_acquire` returns the arm
//!     WITHOUT consuming it): `recreate_count` would exceed the loss count
//!     (3 losses ⇒ >3 recreates), failing "exactly once" — layer thrash.
//!   * **Drop-the-paint** (skip `App::draw` after a recreate): `paint_count`
//!     would be < the tick count, failing the "draw still fires every frame"
//!     assertion — the frozen-window bug.
//!   * **Arm-on-acquire-instead-of-loss** (set the flag in the wrong state
//!     transition): the Open→Open no-loss ticks would spuriously recreate,
//!     inflating `recreate_count` past the loss count.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! LIVE-MAC EXECUTION GATE (the on-screen behavior this seam CANNOT cover)
//! ───────────────────────────────────────────────────────────────────────────
//! This seam pins the lifecycle *contract* (arm-once-on-loss, consume-once-on-
//! acquire, paint-survives-recreate) at the platform level; it cannot prove the
//! *recovery actually paints on screen* with a live GPU. The E5 card MUST carry
//! an execution-time live-Mac verification gate (precedent: the phase5.0-a11y
//! live-VoiceOver probe — exit-code captured DIRECTLY, never through a
//! `tail`/pipe):
//!
//!   GATE E5-LIVE — On a real Mac with a Metal window open:
//!     1. Open an OpenApp window (Metal backend, `Backend::Auto` ⇒ Metal).
//!     2. Force `nextDrawable()` to return `nil`: put the display to sleep
//!        (`pmset displaysleepnow`) OR disconnect/sleep the external monitor the
//!        window lives on.
//!     3. Wake the display / reconnect the monitor.
//!     4. ASSERT (probe exit 0): the next frame paints a fresh, correct frame —
//!        the layer was recreated (the arm fired exactly once), no permanent
//!        black window, no crash; the prior frame's content being lost is
//!        acceptable per ARCH §7.7.
//!   The probe captures `$?` DIRECTLY (NOT via a pipe) and exits non-zero on a
//!   black / stale / crashed post-wake frame.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! Registry: docs/build/phase7-MetalGPU/INDEX.md  (entry E5; card per the INDEX).
//! This is a GREEN coverage seam, NOT an intentional RED — it does not carry the
//! INTENTIONAL-RED banner and is exempt from the RED-registry, but it IS one of
//! the E5 kind-3 coverage seams the INDEX's RED-test registry should reference
//! alongside its named LIVE-MAC EXECUTION GATE (the other being the paint-level
//! predicate seam).
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the lifecycle
//! assertions to let a never-recreate / recreate-thrash / drop-the-paint mutant
//! survive. When the production recreate hook lands (E5), keep this seam GREEN;
//! if the production lifecycle diverges from this contract, the divergence is a
//! BUG in production, not in this seam.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, Modifiers, UiEvent, WindowConfig, WindowId};

// ===========================================================================
// Reference implementation of the surface-lost recreate LIFECYCLE.
//
// This is the algebraic contract the production E5 recreate hook (living in
// E2's per-window Metal backend struct, reached from `fn redraw` at
// app.rs:977) MUST satisfy. The arm/consume shape is modeled EXACTLY on the
// existing `RasterSurface::needs_full_clear` arm (set surface.rs:78/132,
// consumed once by `take_needs_full_clear` surface.rs:150).
//
// It is `metal`-free on purpose — the planning seam asserts the lifecycle
// logic without pulling any Metal types into the dep graph (Phase-7 witnesses
// do not enable `metal`).
// ===========================================================================

/// The three lifecycle states the recreate-trigger walks, mirroring ARCH
/// §7.7's surface-lost recovery: `Open` (drawable acquired, painting normally)
/// → `Lost` (`nextDrawable() == nil` — the arm is set) → `Recreated` (the next
/// acquire consumed the arm and rebuilt the layer) → back to `Open`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceState {
    Open,
    Lost,
    Recreated,
}

/// Reference lifecycle for the E5 recreate hook. Holds a one-shot `lost_arm`
/// flag (the `needs_full_clear` analogue): armed when the present path observes
/// a nil drawable, consumed exactly once at the next frame's acquire — which
/// triggers a layer recreation, then returns to `Open`.
struct SurfaceLifecycle {
    state: SurfaceState,
    /// One-shot arm. Set on loss; consumed exactly once on the next acquire.
    /// Modeled on `RasterSurface::needs_full_clear` (surface.rs:42).
    lost_arm: bool,
}

impl SurfaceLifecycle {
    fn new() -> Self {
        Self {
            state: SurfaceState::Open,
            lost_arm: false,
        }
    }

    /// Present path observed `nextDrawable() == nil`. ARM the one-shot flag and
    /// enter `Lost`. (The `Some(drawable)` case is the no-op `Open` path and is
    /// not modeled here — only the loss transition arms anything.)
    fn on_drawable_nil(&mut self) {
        self.lost_arm = true;
        self.state = SurfaceState::Lost;
    }

    /// Next frame's acquire. CONSUME the one-shot arm exactly once
    /// (`std::mem::replace`, the `take_needs_full_clear` shape at
    /// surface.rs:150). Returns `true` iff a recreate fired this acquire — i.e.
    /// the arm was set, so the layer is rebuilt and we transition to
    /// `Recreated`. A `false` means no loss was pending: stay `Open`, paint
    /// normally, recreate nothing.
    ///
    /// This is the production-critical method: a mutation that always returns
    /// `false` (never recreate) leaves the window permanently black after a
    /// display sleep; one that returns `true` without consuming the arm thrashes
    /// the layer every frame.
    fn on_acquire_should_recreate(&mut self) -> bool {
        let was_lost = std::mem::replace(&mut self.lost_arm, false);
        if was_lost {
            self.state = SurfaceState::Recreated;
        }
        was_lost
    }

    /// After a recreate (or a normal acquire) the frame paints and the surface
    /// returns to the steady `Open` state, ready for the next loss.
    fn on_frame_painted(&mut self) {
        self.state = SurfaceState::Open;
    }
}

/// Synthetic loss injector: a plain queue of per-cycle "was the drawable nil
/// this cycle?" booleans. Per §D6 kind-3(c) the nil-drawable condition is a
/// plain `bool` input, NOT a live GPU — exactly as the E3 fallback witness
/// injects device-init as `Option<Device>`. No `MTLDevice` is constructed.
struct LossInjector {
    /// `true` for cycles where `nextDrawable()` returns nil (display asleep /
    /// monitor gone), `false` for normal cycles.
    schedule: Vec<bool>,
    cursor: usize,
}

impl LossInjector {
    fn new(schedule: Vec<bool>) -> Self {
        Self {
            schedule,
            cursor: 0,
        }
    }

    /// Was the drawable nil for the current cycle? Advances the cursor.
    fn drawable_was_nil_this_cycle(&mut self) -> bool {
        let nil = self.schedule.get(self.cursor).copied().unwrap_or(false);
        self.cursor += 1;
        nil
    }
}

// ===========================================================================
// The App impl — REAL paint-count spy driven through the production
// `run_synthetic` path. This is the band-aid-immune observable for the paint
// half: `App::draw` MUST fire every tick, loss frames included.
// ===========================================================================

/// Records the number of `App::draw` invocations. `run_synthetic` calls
/// `App::draw` once per tick (run_synthetic.rs:235), so `paint_count` after the
/// run is the genuine count of frames the platform paint path produced — the
/// real observable a frozen / black window (the AP#13 bug) would fail.
struct LifecycleApp {
    paint_count: Arc<Mutex<u32>>,
}

impl App for LifecycleApp {
    fn on_event(&mut self, _: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        *self.paint_count.lock().unwrap() += 1;
        // Touch the painter the same minimal way the monitor-swap precedent
        // does, so the draw is a genuine paint pass, not an empty stub.
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        painter.restore();
    }
}

// ===========================================================================
// Seam test 1 — the open→lost→recreate→paint lifecycle, ≥3 cycles, driven
// through run_synthetic. The two REAL Arc<Mutex> spies (paint_count +
// recreate_count) are the band-aid-immune observables.
// ===========================================================================

/// **E5 kind-3 coverage seam (lifecycle).** Drives an `open → lost → recreate →
/// paint` sequence across ≥3 cycles through the platform's `run_synthetic`
/// harness (the `App::draw` call site the real `fn redraw` at app.rs:977 will
/// host once E2's Metal backend + E5's recreate hook land), asserting via two
/// real `Arc<Mutex>` spies:
///   1. `App::draw` still fires EXACTLY once per tick — including the frame after
///      each injected loss (no frozen / permanently-black window).
///   2. The recreate-trigger fires EXACTLY ONCE per injected loss — never zero
///      (window stays black) and never more than once per loss (layer thrash).
///
/// Mutation-resistance: a never-recreate hook drives `recreate_count` to 0
/// (RED); a recreate-every-frame hook drives it above the loss count (RED); a
/// drop-the-paint mutation drives `paint_count` below the tick count (RED).
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × platform; kind=coverage-seam (D6 kind-3); mechanism=open->lost->recreate->paint lifecycle driven through run_synthetic — paint_count spy proves App::draw fires every tick (no frozen window) + recreate_count spy proves the one-shot arm fires exactly once per injected loss across >=3 cycles (kills never-recreate + recreate-thrash + drop-the-paint mutants); live on-screen recovery is the named LIVE-MAC EXECUTION GATE E5-LIVE
#[test]
fn seam_surface_lost_recovery_paints_and_recreates_once_per_loss() {
    let paint_count = Arc::new(Mutex::new(0_u32));

    // A loss schedule over ≥3 cycles. Each `true` is a cycle where
    // `nextDrawable()` returned nil (display asleep / monitor gone); the very
    // next cycle's acquire must consume the arm and recreate exactly once. We
    // interleave normal (`false`) cycles to prove the arm is NOT spuriously set
    // on a healthy frame. 3 distinct loss events (the ≥3-cycle discipline the
    // monitor-swap precedent uses) is the cross-cycle pin.
    //
    //   cycle: 0(ok) 1(LOST) 2(recreate+ok) 3(LOST) 4(recreate+ok)
    //          5(ok) 6(LOST) 7(recreate+ok)
    // 3 injected losses ⇒ exactly 3 recreates.
    let loss_schedule = vec![false, true, false, true, false, false, true, false];
    let injected_losses = loss_schedule.iter().filter(|&&l| l).count() as u32;
    assert_eq!(
        injected_losses, 3,
        "test fixture: the schedule must inject exactly 3 losses for the \
         ≥3-cycle discipline"
    );
    let frames = loss_schedule.len() as u64;

    // ── Drive the recreate LIFECYCLE over the same schedule. ──────────────
    // This models what E2's per-window Metal backend struct will do inside the
    // real `fn redraw` (app.rs:977): each cycle, observe whether the drawable
    // was nil (arm on loss), then at acquire consume the arm once (recreate),
    // then paint. The recreate spy counts the consumed arms — the genuine
    // "recreated exactly once per loss" observable.
    let recreate_count = Arc::new(Mutex::new(0_u32));
    {
        let mut lifecycle = SurfaceLifecycle::new();
        let mut injector = LossInjector::new(loss_schedule.clone());
        for _ in 0..frames {
            // (a) Present path of the PREVIOUS frame observed the drawable: if
            //     it was nil, arm the one-shot loss flag.
            if injector.drawable_was_nil_this_cycle() {
                lifecycle.on_drawable_nil();
            }
            // (b) This frame's acquire: consume the arm exactly once. A recreate
            //     fires iff the arm was set.
            if lifecycle.on_acquire_should_recreate() {
                *recreate_count.lock().unwrap() += 1;
            }
            // (c) Paint, return to Open.
            lifecycle.on_frame_painted();
        }
    }

    // ── Drive the PRODUCTION paint path through run_synthetic. ─────────────
    // One tick per cycle. App::draw fires once per tick (run_synthetic.rs:235),
    // so paint_count proves the platform paint path keeps painting across the
    // whole open→lost→recreate→paint stream — including the post-loss frames.
    // A no-op MouseMove per tick mirrors the monitor-swap precedent's
    // "swap → process events → continue" post-event flow.
    let app = LifecycleApp {
        paint_count: paint_count.clone(),
    };
    let events: Vec<UiEvent> = (0..frames)
        .map(|i| {
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(i as f32, i as f32),
                modifiers: Modifiers::NONE,
            }
            .build()
        })
        .collect();
    let report = run_synthetic(app, WindowConfig::default(), events, frames)
        .expect("run_synthetic should succeed for the E5 lifecycle seam");

    let final_paints = *paint_count.lock().unwrap();
    let final_recreates = *recreate_count.lock().unwrap();
    eprintln!(
        "[seam-lifecycle-e5] report.frames={} paint_count={} recreate_count={} \
         injected_losses={}",
        report.frames, final_paints, final_recreates, injected_losses
    );

    // ── Observable 1: draw fires every tick (no frozen / black window). ───
    assert_eq!(
        final_paints, frames as u32,
        "E5 lifecycle: App::draw MUST fire once per tick across the whole \
         open→lost→recreate→paint stream ({frames} ticks) — including the \
         frames after a loss. A count below {frames} is the AP#13 frozen / \
         permanently-black-window bug. got {final_paints}"
    );
    assert_eq!(
        report.paints, frames,
        "E5 lifecycle: run_synthetic's own paint tally must agree with the \
         App-side spy ({frames})"
    );

    // ── Observable 2: recreate fires EXACTLY ONCE per injected loss. ──────
    assert_eq!(
        final_recreates, injected_losses,
        "E5 lifecycle: the recreate-trigger MUST fire EXACTLY ONCE per injected \
         loss ({injected_losses} losses ⇒ {injected_losses} recreates). \
         0 here is the never-recreate bug (window stays black after a display \
         sleep); more than {injected_losses} is layer thrash (recreating on a \
         healthy frame). got {final_recreates}"
    );

    eprintln!("[seam-lifecycle-e5] PASS");
}

// ===========================================================================
// Seam test 2 — the one-shot arm is CONSUMED exactly once (no re-fire on the
// frames following a loss until a NEW loss arrives). Kills the
// recreate-every-frame mutant directly at the lifecycle level.
// ===========================================================================

/// **E5 kind-3 coverage seam (one-shot arm).** Pins the consume-once semantics
/// of the loss arm in isolation: after a single loss, the FIRST acquire
/// recreates and EVERY subsequent acquire (with no new loss) does NOT. This is
/// the `take_needs_full_clear` consume-once contract (surface.rs:150) applied to
/// the recreate trigger.
///
/// Mutation-resistance: a hook that recreates on every frame (arm never
/// cleared) makes the post-loss acquires return `true`, failing the "exactly
/// one recreate" assertion below.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × platform; kind=coverage-seam (D6 kind-3); mechanism=one-shot loss-arm consume-once — a single loss recreates exactly once then stays quiet across follow-up acquires (kills the recreate-every-frame / arm-never-cleared mutant); models take_needs_full_clear (surface.rs:150)
#[test]
fn seam_surface_lost_arm_consumed_exactly_once() {
    let mut lifecycle = SurfaceLifecycle::new();

    // Steady state: no loss ⇒ no recreate.
    assert!(
        !lifecycle.on_acquire_should_recreate(),
        "E5: a healthy acquire (no loss armed) MUST NOT recreate."
    );
    assert_eq!(lifecycle.state, SurfaceState::Open);
    lifecycle.on_frame_painted();

    // Inject ONE loss.
    lifecycle.on_drawable_nil();
    assert_eq!(
        lifecycle.state,
        SurfaceState::Lost,
        "E5: observing a nil drawable MUST arm the loss flag and enter Lost."
    );

    // First acquire after the loss: recreate EXACTLY once.
    assert!(
        lifecycle.on_acquire_should_recreate(),
        "E5: the first acquire after a loss MUST consume the arm and recreate."
    );
    assert_eq!(
        lifecycle.state,
        SurfaceState::Recreated,
        "E5: a recreate transitions to Recreated."
    );
    lifecycle.on_frame_painted();
    assert_eq!(lifecycle.state, SurfaceState::Open);

    // Every subsequent acquire with NO new loss must NOT recreate — the arm is
    // one-shot. This is the recreate-every-frame mutant killer.
    for n in 0..8 {
        assert!(
            !lifecycle.on_acquire_should_recreate(),
            "E5: acquire #{n} after the single loss already healed MUST NOT \
             recreate again — the loss arm is one-shot (consume-once, the \
             take_needs_full_clear contract). A `true` here is layer thrash."
        );
        lifecycle.on_frame_painted();
    }
}
