//! **P1.10.2 B5 — Minimize/restore + Cmd-Tab focus-loss: the
//! `FocusLost`/`FocusGained` SEQUENCE reaches `App::on_event`.**
//!
//! ## RANK 10 SCOPE NOTE — what this test actually pins
//!
//! The strong oracle here is the focus-event SEQUENCE
//! (`history == [Lost, Gained, Lost, Gained, Lost, Gained]`) plus the
//! cross-cycle liveness flag (`saw_between`) — both genuinely witness the
//! platform→App focus-routing contract and a dropped/reordered focus event
//! would fail them. The audit (Rank 10) flags only the `paint_count == 9`
//! assertion: framed against the "paint loop pauses while occluded" spec it
//! reads as a re-paint oracle, but the synthetic harness paints every tick
//! regardless of focus, so it is really just a frame-budget tautology. It
//! is retained as a harness-budget sanity check (see its inline note) and
//! relabelled accordingly. The true paint-pause-while-occluded oracle lives
//! at the ship-gate level (real winit loop) and would need a `run_synthetic`
//! production change to gate paint on focus state here — DEFERRED to the
//! orchestrator (TEST-ONLY pass).
//!
//! ## What this test asserts
//!
//! The platform-level focus-cycle lifecycle:
//!
//! 1. `UiEvent::FocusLost` is delivered to the App when the window
//!    loses keyboard focus (Cmd-Tab away).
//! 2. `UiEvent::FocusGained` is delivered when focus returns.
//! 3. Repeated focus-loss / focus-gain cycles are idempotent and
//!    distinct (every cycle increments the App's per-event counter).
//! 4. v0.1 contract pinning: `winit::event::WindowEvent::Occluded` is
//!    translated to `TranslateOut::empty()` (per `event_translate.rs`
//!    line 389) — there is NO `UiEvent::Occluded` variant in v0.1.
//!    This test pins the contract structurally so a future regression
//!    renaming/removing `FocusGained`/`FocusLost` would surface here.
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! Focus cycles are inherently temporal: focus-loss fires at frame N,
//! focus-gain at frame M (M > N), and the App's UI state must remain
//! consistent across the gap (no caret-lost-during-occlusion etc.). A
//! single-event test ("App receives one FocusLost") cannot witness the
//! cycle shape. Three back-to-back FocusLost → FocusGained pairs (six
//! events across ≥3 frame boundaries) is the minimum to pin the
//! lifecycle invariant.
//!
//! Cross-state-instance discipline: the App's `focus_history` Vec
//! records every focus-state transition the App observes. Driving 3
//! lost/gained pairs and asserting `focus_history == [Lost, Gained,
//! Lost, Gained, Lost, Gained]` IS the cross-instance discipline —
//! it pins the SEQUENCE, not just a count. A regression where one
//! cycle's FocusLost is dropped (e.g., dedupe logic that thinks
//! "already lost focus") would produce `[Lost, Gained, Gained, Lost,
//! Gained]` and fail the sequence assertion.
//!
//! ## Cross-frame state structure exercised
//!
//! `App::on_event(window, FocusLost)` → next-frame
//! `App::on_event(window, FocusGained)` invariant. The runtime is
//! responsible for:
//!
//! - Pausing animation tickers on `FocusLost` (ARCH §12.2 wake policy).
//! - NOT firing `RedrawRequested` while occluded (per the Phase 1.10
//!   INDEX B5 spec — "assert paint loop pauses while occluded").
//!   v0.1's synthetic harness does NOT implement this pause behavior
//!   (every tick fires App::draw); the production behavior lives in
//!   `OpenAppHandler` which is not exercised here. The test pins the
//!   App-level event-routing contract; production paint-pause behavior
//!   is exercised by ship-gates that drive a real winit loop.
//! - Preserving state across the focus-loss / focus-gain cycle (no
//!   Drop fires on FocusLost; the Runtime stays alive). The B5 test
//!   pins the App-level invariant (counters preserved across the
//!   cycle).
//!
//! ## v0.1 documented limitation: Occluded
//!
//! `WindowEvent::Occluded(true|false)` is translated to
//! `TranslateOut::empty()` per `crates/openapp-platform/src/
//! event_translate.rs` line 389. The Phase 1.10 INDEX B5 spec lists
//! Occluded as a primary observable but the v0.1 surface does not
//! expose it. The B5 test pins the proxy observable that IS exposed
//! (`FocusLost` / `FocusGained` — winit emits both pairs around a
//! Cmd-Tab transition on macOS). A future card adding
//! `UiEvent::Occluded` would extend this test with a direct
//! occlusion-state observable.
//!
//! ## Cross-reference: paint-pause-while-occluded
//!
//! The Phase 1.10 INDEX B5 spec includes "assert paint loop pauses
//! (no `RedrawRequested` while occluded)". v0.1's `run_synthetic`
//! does not gate paint on focus state — every tick fires `App::draw`
//! regardless of focus. This is the documented test-harness
//! limitation; the production wake-policy (NextWake::Idle on
//! FocusLost) lives in `OpenAppHandler::about_to_wait` and is exercised
//! by ship-gates that drive a real winit event loop. The B5 platform-
//! level test pins the App-level event routing; the paint-pause
//! invariant is exercised at the ship-gate level.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};

/// Symbolic focus-state transition for the test's recording vec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusEvent {
    Lost,
    Gained,
}

/// Per-test App impl recording the focus-state transition history
/// in arrival order.
struct FocusApp {
    history: Arc<Mutex<Vec<FocusEvent>>>,
    /// Counter of paint passes — used as the "App keeps painting
    /// across focus cycles" sanity witness (v0.1 limitation: the
    /// synthetic harness paints regardless of focus, but the App
    /// counter still increments deterministically).
    paint_count: Arc<Mutex<u32>>,
    /// Sticky boolean: was a non-focus event received between
    /// FocusLost and FocusGained? Used to pin "App-level state stays
    /// alive across the cycle" — a regression where the runtime
    /// dropped state on FocusLost would manifest here as the App
    /// disappearing.
    saw_event_between_focus_states: Arc<Mutex<bool>>,
    /// The most recent focus-state phase (None initially, Some(Lost)
    /// or Some(Gained) once the cycle starts). Drives the
    /// `saw_event_between_focus_states` flag.
    current_focus_phase: Arc<Mutex<Option<FocusEvent>>>,
}

impl App for FocusApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        match event {
            UiEvent::FocusLost => {
                self.history.lock().unwrap().push(FocusEvent::Lost);
                *self.current_focus_phase.lock().unwrap() = Some(FocusEvent::Lost);
            }
            UiEvent::FocusGained => {
                self.history.lock().unwrap().push(FocusEvent::Gained);
                *self.current_focus_phase.lock().unwrap() = Some(FocusEvent::Gained);
            }
            _ => {
                // Non-focus event. If we're currently in the
                // FocusLost phase, flip the "saw event between"
                // flag — the runtime kept us alive and dispatched
                // events through a focus-lost period.
                if matches!(
                    *self.current_focus_phase.lock().unwrap(),
                    Some(FocusEvent::Lost)
                ) {
                    *self.saw_event_between_focus_states.lock().unwrap() = true;
                }
            }
        }
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        *self.paint_count.lock().unwrap() += 1;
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

// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=minimize/restore focus-loss lifecycle — FocusLost / FocusGained UiEvent pairs dispatch to App::on_event in arrival ORDER (the genuinely-strong SEQUENCE oracle: history == 3×[Lost,Gained]) + cross-cycle liveness (saw_between). paint_count is a harness-budget sanity check ONLY — the synthetic harness paints every tick regardless of focus, so the paint-pause-while-occluded oracle is NOT pinned here (Rank 10); it lives at ship-gate level and needs a run_synthetic production change (deferred to the orchestrator)
#[test]
fn seam_lifecycle_focus_loss_and_gain_cycles_dispatch_to_app_in_order() {
    let history = Arc::new(Mutex::new(Vec::new()));
    let paint_count = Arc::new(Mutex::new(0_u32));
    let saw_between = Arc::new(Mutex::new(false));
    let current_phase = Arc::new(Mutex::new(None));
    let app = FocusApp {
        history: history.clone(),
        paint_count: paint_count.clone(),
        saw_event_between_focus_states: saw_between.clone(),
        current_focus_phase: current_phase.clone(),
    };

    // Three back-to-back focus-loss / focus-gain cycles, with a
    // mouse-move between each FocusLost / FocusGained pair. The
    // mouse-move is the "App stays alive across focus cycles"
    // witness — it fires DURING the FocusLost phase, before the
    // matching FocusGained. The recording vec captures the focus
    // events; the saw_between flag captures the cross-cycle
    // liveness invariant.
    let events = vec![
        UiEvent::FocusLost,
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(1.0, 1.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::FocusGained,
        UiEvent::FocusLost,
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(2.0, 2.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::FocusGained,
        UiEvent::FocusLost,
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(3.0, 3.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        UiEvent::FocusGained,
    ];

    // Drive 9 frames so each event distributes one per tick.
    let report = run_synthetic(app, WindowConfig::default(), events, 9)
        .expect("run_synthetic should succeed for B5");

    let final_history = history.lock().unwrap().clone();
    let final_paint = *paint_count.lock().unwrap();
    let final_saw_between = *saw_between.lock().unwrap();
    eprintln!(
        "[seam-lifecycle-focus] report.frames={} history={:?} paint_count={} saw_between={}",
        report.frames, final_history, final_paint, final_saw_between
    );

    // ── Sequence assertion: 3 [Lost, Gained] pairs in order. ────────
    let expected = vec![
        FocusEvent::Lost,
        FocusEvent::Gained,
        FocusEvent::Lost,
        FocusEvent::Gained,
        FocusEvent::Lost,
        FocusEvent::Gained,
    ];
    assert_eq!(
        final_history, expected,
        "B5 focus-cycle: history must be 3 [Lost, Gained] pairs in order; got {:?}",
        final_history
    );

    // HARNESS-BUDGET SANITY (RANK 10 — NOT a paint-pause oracle): the
    // synthetic harness paints every tick regardless of focus state, so
    // this only confirms the 9-tick budget produced 9 paints. It would hold
    // even if the harness DID (wrongly) pause paint on FocusLost — i.e. it
    // cannot witness the real "paint loop pauses while occluded" invariant.
    // That invariant is exercised at the ship-gate level (real winit loop);
    // pinning it HERE would need a run_synthetic production change to gate
    // paint on focus state (out of scope for this TEST-ONLY pass — deferred
    // to the orchestrator). The genuine focus evidence is the SEQUENCE
    // assertion above + the saw_between liveness flag below.
    assert_eq!(
        final_paint, 9,
        "B5: 9 ticks must produce 9 paints; got {final_paint}"
    );

    // App-level liveness: the App received non-focus events DURING
    // the FocusLost phase. This pins "the runtime keeps the App
    // alive across focus loss" — a regression that dropped the
    // runtime on FocusLost would never deliver the mouse-move
    // events between Lost and Gained, and the saw_between flag
    // would stay false.
    assert!(
        final_saw_between,
        "B5 liveness: App must observe non-focus events between FocusLost and \
         FocusGained (state preserved across the cycle)"
    );

    // ≥3-cycle discipline: 3 distinct FocusLost events = 3 cycles.
    let lost_count = final_history
        .iter()
        .filter(|e| matches!(e, FocusEvent::Lost))
        .count();
    let gained_count = final_history
        .iter()
        .filter(|e| matches!(e, FocusEvent::Gained))
        .count();
    assert_eq!(
        lost_count, 3,
        "B5 ≥3-cycle: 3 distinct FocusLost events expected; got {lost_count}"
    );
    assert_eq!(
        gained_count, 3,
        "B5 ≥3-cycle: 3 distinct FocusGained events expected; got {gained_count}"
    );

    eprintln!("[seam-lifecycle-focus] PASS");
}
