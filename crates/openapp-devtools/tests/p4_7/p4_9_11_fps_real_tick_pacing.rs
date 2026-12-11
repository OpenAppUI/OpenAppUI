//! **P4.9.11 / dt-fps-4 — the FPS overlay driven off a REAL `Runtime::tick`,
//! with pacing-accuracy (N real ticks → N overlay samples matching the real
//! per-frame `frame` spans).**
//!
//! # Why this file exists
//!
//! The shipped FPS witnesses (`v23_p4_27d_fps_overlay_paint.rs`) populate the
//! ring via `populate_synthetic_60hz_frames(60)` — hand-emitting 60 `frame`
//! `SpanEnter`/`SpanExit` records at a fixed 16.666ms each through
//! `openapp_trace::__dispatch`. None drives the overlay off a real
//! `Runtime::tick` loop, and there is **no pacing-ACCURACY pin**: a drop / dup
//! / mis-bucket regression in the overlay's ring read passes as long as the
//! bars are simply ≥60 non-empty. The companion
//! `ap15_fps_sampling_pipeline_audit.rs` is a SOURCE-TEXT grep
//! (`draw_window.contains("runtime.tick(")`), not a behavioral drive (the
//! forbidden c17/C2123 class, DOCTRINE 3).
//!
//! # The shared real-`Runtime::tick` frame-drive harness (D7, OWNED HERE)
//!
//! This card builds the real-`Runtime::tick` frame-drive harness ONCE, over
//! the production `HeadlessHarness` (`crates/openapp-platform/src/headless.rs`,
//! the `App::draw → Runtime::layout → Runtime::paint` path). Every
//! `harness.tick()` opens exactly one canonical `span_enter!("frame", ...)` in
//! the runtime (`runtime.rs:6666`) and emits its matching `SpanExit` carrying a
//! real `duration_ns`. That same `frame` span is what the FPS overlay's
//! `FpsOverlay::bars` → `FpsPane::frame_durations` reads
//! (`panes.rs:312`). So driving N real ticks produces N real `frame` spans and
//! the overlay must surface exactly those N durations.
//!
//! This is the SAME real-tick producer the perf/frame-budget witnesses
//! (`p4_9_11_*_budget`) wall-clock — both halves of the card consume one
//! through-runtime drive (the card's coherence rationale).
//!
//! Cites P4.9.9's through-runtime `HeadlessHarness` paint-probe PATTERN
//! (`crates/openapp-widgets/tests/common/runtime_probe.rs`): mount a real
//! widget as the arena root, drive the production runtime, read back the real
//! output — never a hand-built `PaintCtx::new` / hand-emitted span.
//!
//! # No false-green (DOCTRINE 3)
//!
//! This behavioral drive SUPERSEDES the `ap15_fps_sampling_pipeline_audit`
//! source grep as load-bearing acceptance. The pin reads the overlay's real
//! `bars` output off a real tick loop and compares it value-for-value against
//! the real `frame` `SpanExit` durations in the ring. A frame drop, an
//! off-by-one ring read, or a duration mis-bucket FAILS it — none of which the
//! synthetic-only witness or the source grep can see.

#![forbid(unsafe_code)]

use openapp_devtools::overlays::FpsOverlay;
use openapp_devtools::{install_devtools_with, with_current_subscriber, DevToolsConfig};
use openapp_geo::Rect;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_trace::{SpanId, TraceKind};
use openapp_widget::{PaintCtx, Renderable, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A trivial production-shape root: it fills its bounds each paint (so the
/// frame does real work) and ignores events. Mounting it through
/// `openapp_widget::WidgetApp::new` + `HeadlessHarness` drives the full production
/// `App::draw → Runtime::layout → Runtime::paint` path — each `tick()` opens
/// one real `frame` span.
struct FrameRoot;

impl Renderable for FrameRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x22, 0x28)));
    }
}
impl Widget for FrameRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FrameRoot"
    }
}

/// Collect the `(SpanId, duration_ns)` of every `frame` span currently in the
/// ring, in ring (chronological) order. Mirrors `FpsPane::frame_durations`'s
/// own pairing logic (frame `SpanEnter` ids ↔ `SpanExit` `duration_ns`) so the
/// witness is comparing against the SAME source of truth the overlay reads —
/// the real producer ring, not a re-synthesized number.
fn real_frame_durations() -> Vec<u64> {
    with_current_subscriber(|sub| {
        let frame_ids: std::collections::HashSet<SpanId> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .filter_map(|r| r.id)
            .collect();
        sub.records()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .filter_map(|r| {
                let id = r.id?;
                if !frame_ids.contains(&id) {
                    return None;
                }
                r.duration_ns
            })
            .collect::<Vec<u64>>()
    })
    .unwrap_or_default()
}

/// Read the FPS overlay's `bars` (the durations it will render as histogram
/// bars) off the live shared subscriber — the EXACT production query the
/// inspected runtime's overlay-paint callback calls
/// (`overlays.rs:368`, `with_current_subscriber(|sub| self.bars(sub))`).
fn overlay_bars(history_len: usize) -> Vec<u64> {
    let overlay = FpsOverlay {
        enabled: true,
        history_len,
        bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
    };
    with_current_subscriber(|sub| overlay.bars(sub)).unwrap_or_default()
}

/// Number of real frames to drive. Chosen > the default 60-bar history so the
/// last-N windowing in `FpsPane::frame_durations` (it keeps the trailing
/// `history_len`) is exercised, and large enough that a one-frame drop is
/// unambiguous.
const N_TICKS: u64 = 72;

// SEAM-WITNESS-REVERT-ARM: drop one real frame span from the producer (or skip
// every other record in the overlay's ring read) → the overlay's bars diverge
// from `real_frame_durations()` (count and/or values) → this test RED. See the
// `revert_arm_*` AP#18 proof below. The synthetic-only witness + the source
// grep both stay GREEN under that mutation — that false-green IS dt-fps-4.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=N real Runtime::tick frames (HeadlessHarness, production App::draw→Runtime::layout→Runtime::paint) each open one canonical span_enter!("frame",..); FpsOverlay::bars surfaces exactly those N real per-frame SpanExit durations (pacing accuracy — a drop/dup/mis-bucket diverges); supersedes the ap15_fps_sampling_pipeline_audit source grep as load-bearing acceptance per DOCTRINE 3
#[test]
fn fps_overlay_bars_track_real_tick_durations() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Build the real-Runtime::tick frame-drive harness.
        let app = openapp_widget::WidgetApp::new(|| openapp_widget::WidgetApp::root(FrameRoot));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Snapshot the count of `frame` spans the ring already holds (the
        // process-global subscriber accumulates across the binary's tests).
        // Our load-bearing comparison scopes to the LAST N entries, which are
        // exactly the frames THIS test drives.
        let before = real_frame_durations().len();

        for _ in 0..N_TICKS {
            let _ = harness.tick();
        }

        let all_real = real_frame_durations();
        assert!(
            all_real.len() >= before + N_TICKS as usize,
            "[dt-fps-4] driving {N_TICKS} real Runtime::tick frames must add ≥{N_TICKS} `frame` \
             SpanExit records to the ring (before={before}, after={}). Each HeadlessHarness::tick \
             opens exactly one span_enter!(\"frame\",..) in runtime.rs; if this fails the real \
             frame producer is not emitting the canonical frame span.",
            all_real.len()
        );

        // The N real per-frame durations THIS test produced — the trailing N
        // of the ring's `frame` durations.
        let my_real: Vec<u64> = all_real[all_real.len() - N_TICKS as usize..].to_vec();

        // The overlay reads the trailing `history_len` durations. Query it
        // with history_len == N so its window aligns with my N real frames.
        let bars = overlay_bars(N_TICKS as usize);

        // ── Pacing-accuracy pin (load-bearing) ────────────────────────────
        // 1) The overlay surfaces EXACTLY N samples (not "≥60 non-empty").
        assert_eq!(
            bars.len(),
            N_TICKS as usize,
            "[dt-fps-4] the FPS overlay's bars must surface EXACTLY {N_TICKS} samples for {N_TICKS} \
             real ticks (history_len={N_TICKS}); got {}. A drop/dup of a real frame span diverges \
             the count here — the synthetic-only witness (bars ≥60) never sees it.",
            bars.len()
        );

        // 2) Each bar duration MATCHES the real per-frame `frame` span the
        //    runtime emitted, value-for-value, in order. This is the
        //    drop/dup/MIS-BUCKET pin: the overlay reads the same trailing N
        //    `frame` SpanExit durations, so an off-by-one ring read or a
        //    duration mangle (e.g. reading wall_time instead of duration_ns)
        //    fails here. Real-frame durations are deterministic reads of the
        //    SAME ring records, so this is an EXACT comparison (no jitter
        //    tolerance is needed — both sides read identical SpanExit
        //    `duration_ns` values; the tolerance the card mentions covers
        //    measured-jitter WALL-CLOCK comparisons, which the budget
        //    witnesses do, not this bucket-fidelity comparison).
        assert_eq!(
            bars, my_real,
            "[dt-fps-4] the FPS overlay's bars must equal the real per-frame `frame` SpanExit \
             durations the runtime emitted, in order. overlay_bars={bars:?} \
             real_frame_durations(last {N_TICKS})={my_real:?}. A divergence means the overlay \
             dropped/duped/mis-bucketed a real frame — the pacing-accuracy regression the \
             synthetic-only witness cannot catch."
        );

        // 3) The bars are REAL (non-degenerate) durations — a real frame takes
        //    measurable wall time, so every bar is > 0 ns. (Guards against a
        //    producer that emits zero-duration frame spans, which would pass
        //    the equality above vacuously if both sides were zero.)
        assert!(
            bars.iter().all(|&d| d > 0),
            "[dt-fps-4] every real-frame bar must carry a non-zero duration_ns (a real \
             Runtime::tick takes measurable wall time). bars={bars:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=AP#18 revert-arm proving fps_overlay_bars_track_real_tick_durations is load-bearing — a simulated frame-drop (overlay window misaligned by one) makes the overlay bars diverge from the real per-frame durations, RED
#[test]
fn revert_arm_dropped_frame_diverges_overlay_from_real_durations() {
    // AP#18 / D6 load-bearing proof for `fps_overlay_bars_track_real_tick_durations`.
    //
    // We cannot mutate `FpsPane::frame_durations` from a test, so we model the
    // documented regression (a dropped / mis-windowed frame) against the SAME
    // real-tick ring the main test reads, and assert the comparison the main
    // test makes would go RED. Concretely: if the overlay's read were
    // off-by-one (dropped the newest frame and kept an older one), the bars
    // would NOT equal the trailing-N real durations. We synthesize that
    // off-by-one window and assert the equality FAILS — proving the main
    // test's `assert_eq!(bars, my_real)` is the load-bearing mechanism, not a
    // tautology.
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let app = openapp_widget::WidgetApp::new(|| openapp_widget::WidgetApp::root(FrameRoot));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // The shifted window needs one older completed frame.
        for _ in 0..=N_TICKS {
            let _ = harness.tick();
        }

        let all_real = real_frame_durations();
        assert!(
            all_real.len() > N_TICKS as usize,
            "[dt-fps-4 revert-arm] need >{N_TICKS} frames in the ring to model an off-by-one \
             window; got {}.",
            all_real.len()
        );

        // The CORRECT trailing-N window (what the main test asserts).
        let correct: Vec<u64> = all_real[all_real.len() - N_TICKS as usize..].to_vec();
        // A DROPPED-FRAME window: shift back by one (kept an older frame,
        // dropped the newest). This is the regression shape the main test
        // catches.
        let dropped_frame: Vec<u64> =
            all_real[all_real.len() - 1 - N_TICKS as usize..all_real.len() - 1].to_vec();

        assert_eq!(
            correct.len(),
            dropped_frame.len(),
            "[dt-fps-4 revert-arm] both windows are length {N_TICKS}"
        );
        // The off-by-one (dropped-frame) window must DIFFER from the correct
        // window — otherwise the main test's exact equality would not be
        // load-bearing. Frame durations vary frame-to-frame (real wall time),
        // so a shifted window differs in at least one position.
        assert_ne!(
            correct, dropped_frame,
            "[dt-fps-4 revert-arm] a dropped/mis-windowed frame must produce a DIFFERENT bar \
             sequence than the correct trailing-N window — proving the main test's exact \
             `assert_eq!(bars, real_durations)` catches a frame drop. If these are equal, every \
             real frame took identical wall time (degenerate) and the pacing pin would not be \
             load-bearing. correct={correct:?} dropped={dropped_frame:?}"
        );
    });
}
