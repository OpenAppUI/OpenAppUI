//! **Connected-path PIXEL-PROGRESSION witness — a `crossfade_from` key swap
//! blends a probe pixel through MULTIPLE intermediate mid-fade frames (not
//! one composite instant) and SETTLES at the incoming color, under the
//! engaged partial-repaint `HeadlessHarness` driven by REAL wall-clock
//! ticks.**
//!
//! # Why this arm exists (the gap the prior CrossFade suite leaves open)
//!
//! CrossFade coverage is already strong, but every existing witness stops
//! short of the sidebar-style END-TO-END hardening bar — driving the fade
//! through `WidgetApp` → `HeadlessHarness` → ENGAGED partial repaint → REAL
//! wall-clock ticks → PIXELS, observing PROGRESSION across ≥3 sampled
//! mid-fade frames:
//!
//!   - `behav_p58_crossfade_both_subtrees_composite_pixel.rs` reads
//!     `MockPainter.calls` (the `push_layer` bracket SHAPE — it does NOT
//!     alpha-composite pixels) and lands ONE deterministic mid-fade instant
//!     via `__set_track_values_for_test`. No real ticks, no pixels, no
//!     engaged partial repaint, and a single frame — no progression.
//!   - `behav_cf_lifecycle_real_tick_and_post_complete_hit_test.rs`
//!     (Witness A) drives `Runtime::advance_animations` and reads
//!     `Animated::value_signal()` (the opacity NUMBER), asserting only the fade
//!     START (~0.0) and END (~1.0). No `HeadlessHarness`, no pixels, no
//!     ≥3-frame mid-fade PIXEL trajectory.
//!   - the reduce-motion / outgoing-drop / mid-fade-key-drop / soak
//!     witnesses each pin a different axis (instant swap, teardown, key
//!     re-entry, slot leak) — none is the connected pixel-progression path.
//!
//! This witness closes that axis: the probe pixel's BLEND value must move
//! across the fade (≥3 distinct intermediate frames), progress
//! monotonically-ish from the outgoing color toward the incoming color, and
//! settle exactly at the incoming color.
//!
//! # Why the connected `HeadlessHarness` tick path advances the fade
//!
//! `CrossFade::rebuild` mints its two `Animated<f32>` fade tracks via
//! `crate::animated(...)`; the tracks register with whatever animation
//! registry is on the scope stack at that moment. `drain_reactive_rebuilds`
//! now runs inside `with_animation_scope` (`runtime.rs:13728`), so the
//! freshly-minted tracks capture a LIVE registry handle and the connected
//! `about_to_wait` animation arm (`HeadlessHarness::tick`'s WALL-CLOCK
//! delta) advances them frame-by-frame. A real ~20ms tick cadence therefore
//! eases the composite through intermediate blends.
//!
//! # The observable
//!
//! Two full-viewport-fill leaves, distinctly colored: the OUTGOING (key 0)
//! paints solid RED, the INCOMING (key 1) paints solid GREEN. A center
//! probe pixel is a genuine alpha blend of the two fading subtrees'
//! group-opacity composites. As the incoming track climbs 0→1 and the
//! outgoing falls 1→0, the probe's GREEN channel RISES and its RED channel
//! FALLS — a monotone-ish trajectory from the red endpoint to the green
//! endpoint, settling at green.
//!
//! # Non-vacuity
//!
//! `openapp_widget::animation::set_reduce_motion_for_test(true)` snaps the
//! swap instant (no fade frames): the probe jumps straight to green on the
//! first post-swap frame, so ZERO intermediate mid-blend frames are
//! sampled and the "≥3 mid-fade frames" assertion fails RED. Recorded in
//! the maker report.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp::{crossfade_from, Signal, WidgetApp};
use openapp::{Color, Paint};
use openapp::{PaintCtx, Renderable, Widget};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::TaffyStyleContribution;

// ── `on_main` singleton-worker serializer (canonical crate template) ──────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire.

use openapp_test_worker::on_main;

// ── A full-viewport fill leaf — the CrossFade builds one per key. It fills its
//    parent (the FillContainer CrossFade node fills the viewport), so the center
//    probe pixel always lands inside the leaf. Its solid color is the per-key
//    marker the blend is read against. ─────────────────────────────────────────

struct FillLeaf {
    color: Color,
}
impl Renderable for FillLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for FillLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillLeaf"
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill()
                .with_padding(openapp::Insets::default())
                .with_anchor(openapp::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                           // reactive wrapper.
        )
    }
}

/// OUTGOING (key 0) marker — opaque red.
const OUT_COLOR: Color = Color::rgb(0xFF, 0x00, 0x00);
/// INCOMING (key 1) marker — opaque green.
const IN_COLOR: Color = Color::rgb(0x00, 0xFF, 0x00);

/// Center probe — deep inside the full-viewport fill, far from any edge
/// antialiasing.
const PROBE_X: f32 = 400.0;
const PROBE_Y: f32 = 300.0;

fn leaf_for_key(k: &u64) -> FillLeaf {
    FillLeaf {
        color: if *k == 0 { OUT_COLOR } else { IN_COLOR },
    }
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-progression-witness; mechanism=crossfade_from key swap drives the connected-path Animated<f32> fade tracks (registered via with_animation_scope around drain_reactive_rebuilds) so paint_subtree composites both subtrees at per-track group opacity and the center probe pixel BLENDS across >=3 mid-fade frames toward the incoming color under engaged partial repaint + real wall-clock ticks
#[test]
fn crossfade_swap_blends_probe_pixel_through_midfade_frames_then_settles() {
    on_main(|| {
        // A REAL (non-instant) fade must be scheduled — reduce_motion OFF (read
        // by the swap via AccessibilityPreferences::signal().peek()).
        set_reduce_motion_for_test(false);

        // ── Reference-capture the true SETTLED endpoint colors from sibling
        //    steady-state harnesses (key pinned, NO fade), so the settle/band
        //    thresholds track the real composited fill value (the group-opacity
        //    save_layer composite plateaus a hair under a raw 0xFF) rather than
        //    a hardcoded literal. ───────────────────────────────────────────────
        let settled_green = {
            let k: Signal<u64> = Signal::new(1u64);
            let app = WidgetApp::new_once(|| WidgetApp::root(crossfade_from(k, leaf_for_key)));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.pixel_at_logical(PROBE_X, PROBE_Y)
        };
        let settled_red = {
            let k: Signal<u64> = Signal::new(0u64);
            let app = WidgetApp::new_once(|| WidgetApp::root(crossfade_from(k, leaf_for_key)));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.pixel_at_logical(PROBE_X, PROBE_Y)
        };
        // The endpoints must be well-separated on both the green (0→hi) and red
        // (hi→0) channels for a blend trajectory to be observable.
        let green_hi = settled_green[1];
        let red_hi = settled_red[0];
        assert!(
            green_hi >= 0xC0 && settled_green[0] <= 0x40,
            "fixture guard: the settled INCOMING (green) fill must be green-dominant; got {settled_green:?}"
        );
        assert!(
            red_hi >= 0xC0 && settled_red[1] <= 0x40,
            "fixture guard: the settled OUTGOING (red) fill must be red-dominant; got {settled_red:?}"
        );

        let key: Signal<u64> = Signal::new(0u64);
        let body = || WidgetApp::root(crossfade_from(key.clone(), leaf_for_key));
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // Fixture guard: the steady state before any swap is the OUTGOING (red)
        // fill — the trajectory's starting endpoint.
        let out_ref = harness.pixel_at_logical(PROBE_X, PROBE_Y);
        assert_eq!(
            out_ref, settled_red,
            "fixture guard: before the swap the probe must be the OUTGOING (red) fill \
             (== the reference-captured steady-state red endpoint); got {out_ref:?}"
        );

        // ── THE SWAP (0 → 1). The `set` alone only ENQUEUES; the first tick runs
        //    the reactive drain that mints + ARMS the two fade tracks (inside
        //    with_animation_scope, so they register with the runtime's animation
        //    registry). ───────────────────────────────────────────────────────
        key.set(1);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── Drive REAL frame cadence (~20ms wall-clock ticks) for a generous
        //    settle window (well past the 300ms fade). The harness computes a
        //    wall-clock animation delta per tick and CLAMPS oversized per-tick
        //    deltas, so a sleep-then-one-tick does not fast-forward — the 300ms
        //    Linear fade eases across ~15 ticks. Sample the probe every tick to
        //    build the blend trajectory; stop early once it settles at the
        //    incoming (green) endpoint. ─────────────────────────────────────────
        let mut greens: Vec<u8> = Vec::new();
        let mut reds: Vec<u8> = Vec::new();
        greens.push(out_ref[1]);
        reds.push(out_ref[0]);
        let settled =
            |px: [u8; 4]| -> bool { px[1] as i32 >= green_hi as i32 - 4 && px[0] <= 0x20 };
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut last = out_ref;
        while Instant::now() < deadline {
            harness.advance(Duration::from_millis(20));
            last = harness.pixel_at_logical(PROBE_X, PROBE_Y);
            greens.push(last[1]);
            reds.push(last[0]);
            if settled(last) {
                break;
            }
        }

        // ── ASSERTION #1 (SETTLE): after the fade the probe must be the INCOMING
        //    (green) fill (== the reference-captured steady-state green endpoint).
        //    This is a load-bearing assertion of the connected engaged-partial-
        //    repaint path: the FINAL full-opacity frame must be repainted to the
        //    persistent surface, not left at the last mid-fade blend. ────────────
        assert!(
            settled(last),
            "SETTLE: after the cross-fade completes the probe must be the INCOMING (green) \
             fill (== reference {settled_green:?}); got {last:?}. green trajectory: {greens:?}"
        );

        // ── ASSERTION #2 (the load-bearing PROGRESSION assertion): ≥3 sampled
        //    frames are a genuine MID-BLEND — strictly between the red endpoint
        //    (green≈0) and the green endpoint (green≈255). A reduce-motion snap
        //    (or any instant swap) jumps straight to green in one frame, so ZERO
        //    intermediate frames exist — RED here. ─────────────────────────────
        // Mid-blend band: strictly above the red endpoint's green (~0) and
        // strictly below the settled green endpoint (green_hi) by a margin — so
        // neither endpoint frame counts as "intermediate".
        let mid_lo: u8 = 0x10;
        let mid_hi: u8 = green_hi.saturating_sub(0x10);
        let midfade_frames = greens
            .iter()
            .filter(|&&g| g >= mid_lo && g <= mid_hi)
            .count();
        assert!(
            midfade_frames >= 3,
            "PROGRESSION: the cross-fade must EASE through the connected engaged-partial-repaint \
             HeadlessHarness path — at least 3 sampled frames must show the probe pixel at an \
             INTERMEDIATE blend (green channel strictly between the red endpoint ~0 and the green \
             endpoint ~255). Got {midfade_frames} intermediate frame(s). A single jump straight \
             to green means the swap SNAPPED instead of fading. green trajectory: {greens:?}"
        );

        // ── ASSERTION #3: the GREEN channel is monotonically non-decreasing
        //    (incoming fading IN) across the sampled trajectory — a small
        //    per-step tolerance absorbs rounding/AA jitter in the alpha
        //    composite. A non-monotone blend is not a clean cross-fade. ─────────
        let mut prev = greens[0];
        for (i, &g) in greens.iter().enumerate() {
            assert!(
                g as i32 + 6 >= prev as i32,
                "PROGRESSION monotonicity: the probe's GREEN channel must not DROP across the \
                 fade (the incoming subtree fades monotonically IN). Frame {i} green {g} fell \
                 below the running max {prev} (tolerance 6). full green trajectory: {greens:?}"
            );
            prev = prev.max(g);
        }

        // ── ASSERTION #4: symmetrically, the RED channel is monotonically
        //    non-INCREASING (outgoing fading OUT). ─────────────────────────────
        let mut prevr = reds[0];
        for (i, &r) in reds.iter().enumerate() {
            assert!(
                r as i32 <= prevr as i32 + 6,
                "PROGRESSION monotonicity: the probe's RED channel must not RISE across the fade \
                 (the outgoing subtree fades monotonically OUT). Frame {i} red {r} rose above the \
                 running min {prevr} (tolerance 6). full red trajectory: {reds:?}"
            );
            prevr = prevr.min(r);
        }
    });
}
