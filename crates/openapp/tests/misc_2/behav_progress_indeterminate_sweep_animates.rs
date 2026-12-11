//! **Connected-path pixel PROGRESSION witnesses — the indeterminate
//! `ProgressBar` sweep and the `ProgressSpinner` rotation ANIMATE
//! CONTINUOUSLY (re-arm every lap) under the engaged partial-repaint
//! runtime, mounted through the `openapp` PUBLIC builder surface.**
//!
//! # The hardening bar these close
//!
//! The existing progress coverage
//! (`openapp-widgets/tests/progress_behavior.rs`) proves the sweep advances
//! via a manually `scope_run`-wrapped `paint_once` + a direct
//! `Runtime::advance_animations`, reading the `sweep_offset_for_test()` /
//! `rotation_for_test()` HOOKS. It does NOT ride the connected `App::draw`
//! / engaged-partial-repaint frame — the seam the Sidebar-rot post-mortem
//! demands (the Sidebar animation rotted for months while hook-driven tests
//! stayed green because no test drove the animation END-TO-END through the
//! public builder → `WidgetApp` → `HeadlessHarness` → engaged partial
//! repaint → real ticks → pixels).
//!
//! The indeterminate sweep is the framework's ONLY CONTINUOUS (looping)
//! widget animation, so its hazard class is unique: the loop must keep
//! re-arming FOREVER and keep producing repaints under engaged partial
//! repaint. `ProgressBar::ensure_sweep` (`progress.rs`) snaps the phase
//! back to `0.0` and re-kicks `animate_to(1.0)` once a lap completes
//! (`!is_animating()`); the paint body reads `anim.value().get()` (the
//! subscribing read that arms the per-tick repaint). A regression in EITHER
//! the re-arm branch OR the `.get()` subscription freezes the sweep
//! mid-track — a hook test that pokes the offset directly would never see
//! it. These witnesses drive the WHOLE path and pin the animation as a
//! PROGRESSION that survives LONGER than one lap (a wrap-around), so a
//! frozen-after-lap-1 regression fails RED.
//!
//! # The observables (reference-captured from the live fixture)
//!
//! * **BAR** — a bare-root indeterminate `ProgressBar` FILLS the window
//!   (800px). Light-mode default ⇒ the sliding sweep SEGMENT paints the
//!   cascaded foreground FILL (opaque black [0,0,0,255]) and the unfilled
//!   track paints that same fill at a WHISPER of its alpha
//!   (`SPINNER_TRACK_ALPHA_FRAC = 0.18`, the 2026-07-18 track treatment —
//!   a rail legible on any surface), which composites over the white
//!   window to a light-gray tint (~[209,209,209,255]). So the LEFTMOST
//!   black pixel in the bar's mid row IS the sweep segment's leading edge
//!   — it slides `0 → 800` as the phase runs `0 → 1`, then WRAPS back to
//!   the left when the lap re-arms.
//! * **SPINNER** — a bare-root `ProgressSpinner` (200px) centers in the
//!   window; 8 blades sit on a ring at `diameter*0.5*0.8 = 80px` radius. The
//!   blade nearest the rotating phase head is painted at full alpha (darkest
//!   over the light background); the others fade behind it. So the DARKEST
//!   of the 8 ring-sample blades IS the rotating head — its slot index
//!   advances `0 → 7` as the phase runs `0 → 1`, then WRAPS from 7 back to 0
//!   when the lap re-arms.
//!
//! Neither observable hardcodes a palette constant: the colors are
//! reference-captured from the fixture (the black-segment/light-tint split
//! is guarded as distinct), and the assertions are on the MOTION of the
//! segment / lit blade, not on any specific color value.
//!
//! # Why a progression + wrap witness (not a single timed probe)
//!
//! `ProgressBar` / `ProgressSpinner` expose NO duration/speed builder —
//! `ANIMATION_PERIOD` is a fixed 1200ms const (`progress.rs`) — so a single
//! timed mid-lap probe would be flake-prone. Instead each witness drives a
//! fine per-frame `advance(delta)` cadence (each `advance` runs
//! `advance_animations(delta)` then a real ENGAGED `tick`; the synthetic
//! clock makes it deterministic — no wall-clock flake) across a window
//! spanning MORE THAN ONE lap, and asserts (a) the observable visited ≥3
//! DISTINCT positions (progression — it eased, it did not freeze) and (b) at
//! least one WRAP (the position DECREASED after increasing — the lap
//! re-armed and looped, the continuous-animation contract this card exists
//! to pin).
//!
//! # Non-vacuity
//!
//! `openapp_widget::animation::set_reduce_motion_for_test(true)` snaps the
//! `Animated<f32>` phase (no easing): the sweep offset / rotation phase
//! jumps to its target in a single step and stops re-arming through the
//! smooth `advance` cadence, so the ≥3-distinct-positions progression
//! assertion collapses (the observable no longer visits intermediate
//! positions across the fine cadence) — the load-bearing assertion goes RED.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{ProgressBar, ProgressSpinner, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

// ── Singleton-worker thread pin (the signals runtime is main-thread-affine;
//    mirrors behav_sidebar_toggle_animates.rs). ────────────────────────────

use openapp_test_worker::on_main;

/// The fixed sweep/rotation lap duration (`progress.rs` `ANIMATION_PERIOD =
/// Duration::from_millis(1200)`). Not importable (private const), mirrored
/// here so the cadence is expressed relative to a lap.
const ANIMATION_PERIOD_MS: u64 = 1200;

/// Per-frame animation step. Fine enough that a 1200ms lap yields ~27 sample
/// frames (dense progression), coarse enough that the whole run stays cheap.
const STEP_MS: u64 = 45;

/// Number of `advance` frames to drive — spans MORE THAN TWO laps
/// (`60 * 45 = 2700ms > 2 * 1200ms`), so the re-arm loop MUST fire at least
/// twice for the wrap assertion to hold.
const FRAMES: usize = 60;

/// One logical row of the 800x600 scale-1 framebuffer, read back ONCE
/// (`pixel_at_logical` re-reads the whole surface per call).
fn row_pixels<A: openapp_platform::app::App>(
    harness: &mut HeadlessHarness<A>,
    y: f32,
) -> Vec<[u8; 4]> {
    let rgba = harness.framebuffer_rgba();
    let row = (y.round() as usize) * 800 * 4;
    (0..800usize)
        .map(|x| {
            let o = row + x * 4;
            [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
        })
        .collect()
}

/// The stock fill: the light theme's `primary` role (owner-look — the bar is
/// accent-coloured, like the Slider's fill).
fn accent() -> [u8; 3] {
    let p = openapp::Theme::light().primary;
    [p.r(), p.g(), p.b()]
}

fn near(px: [u8; 4], want: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (i32::from(px[i]) - i32::from(want[i])).abs() <= tol) && px[3] > 250
}

/// `true` for the opaque sweep-segment fill (the `primary` role). The light
/// track tint and the white window background never satisfy it. (Named for
/// the pre-owner-look black ink.)
fn is_segment_black(px: [u8; 4]) -> bool {
    near(px, accent(), 12)
}

/// `true` for the unfilled track's light tint: the fill at
/// `SPINNER_TRACK_ALPHA_FRAC = 0.18` alpha composited over the white window.
fn is_track_tint(px: [u8; 4]) -> bool {
    let tint = accent().map(|c| (f32::from(c) * 0.18 + 255.0 * 0.82).round() as u8);
    near(px, tint, 12)
}

/// Count the distinct values in a slice (order-independent).
fn distinct(vals: &[i64]) -> usize {
    let mut v: Vec<i64> = vals.to_vec();
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// `true` iff some value in `vals` is STRICTLY LESS than a value that
/// preceded it — i.e. the monotonically-increasing observable WRAPPED back
/// (the lap re-armed). A single non-looping easing (or a snap) never
/// decreases.
fn has_wrap(vals: &[i64]) -> bool {
    let mut running_max = i64::MIN;
    let mut saw_increase = false;
    for &v in vals {
        if v > running_max {
            if running_max != i64::MIN {
                saw_increase = true;
            }
            running_max = v;
        } else if v < running_max && saw_increase {
            // Dropped below a prior peak AFTER having climbed — a wrap.
            return true;
        }
    }
    false
}

// ─────────────────────────────────────────────────────────────────────────
// BAR — the indeterminate sweep segment slides + re-arms (wraps) across
//   more than one lap, under engaged partial repaint, through the openapp
//   public surface.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug-regression-pixel-progression-witness; mechanism=a bare-root indeterminate ProgressBar rides the connected-path Animated<f32> sweep (ensure_sweep lap re-arm + anim.value().get() per-tick subscription) so the black segment slides through intermediate x positions AND wraps back each lap (>1 lap), under engaged partial repaint, mounted through the openapp public surface
#[test]
fn indeterminate_bar_sweep_slides_and_re_arms_each_lap() {
    on_main(|| {
        // Reduce-motion OFF: the phase eases smoothly (a real sweep), the
        // state a user actually sees. With it ON the phase snaps.
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // Bare-root indeterminate bar — fills the 800px window; a tall
        // 24px track so the mid row is comfortably inside the strip.
        let body = || {
            WidgetApp::root(
                ProgressBar::new(Signal::new(openapp::Progress::Indeterminate)).bar_height(24.0),
            )
        };
        let app = WidgetApp::new(body);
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

        // Locate the bar strip (the non-background band) + its mid row.
        let bg = harness.pixel_at_logical(700.0, 550.0);
        let mut min_y = u32::MAX;
        let mut max_y = 0u32;
        for y in 0..600u32 {
            let px = harness.pixel_at_logical(400.0, y as f32);
            if px != bg {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        assert!(
            min_y != u32::MAX && max_y > min_y,
            "fixture guard: the indeterminate bar must paint a non-background \
             strip somewhere down the window's centre column"
        );
        let mid_y = ((min_y + max_y) / 2) as f32;

        // Fixture guards: at some frame the bar row shows BOTH the light
        // track tint AND a black sweep segment, and the two are distinct.
        // Scan a couple of early frames to catch the segment on-track.
        let mut saw_black = false;
        let mut saw_tint = false;
        for _ in 0..6 {
            let row = row_pixels(&mut harness, mid_y);
            for x in 0..799u32 {
                let px = row[x as usize];
                if is_segment_black(px) {
                    saw_black = true;
                }
                if is_track_tint(px) {
                    saw_tint = true;
                }
            }
            if saw_black && saw_tint {
                break;
            }
            harness.advance(Duration::from_millis(STEP_MS));
        }
        assert!(
            saw_tint,
            "fixture guard: the unfilled track must paint the light fill-tint \
             rail (fill at SPINNER_TRACK_ALPHA_FRAC alpha over the white \
             window), distinguishable from the black sweep segment"
        );
        assert!(
            saw_black,
            "fixture guard: the indeterminate sweep must paint a black segment \
             on the light track rail, distinguishable from it"
        );

        // Drive the fine cadence across >2 laps, recording the sweep
        // segment's leading (leftmost) x each frame it is on-screen.
        let mut positions: Vec<i64> = Vec::new();
        for _ in 0..FRAMES {
            harness.advance(Duration::from_millis(STEP_MS));
            let mut seg_left: Option<u32> = None;
            let row = row_pixels(&mut harness, mid_y);
            for x in 0..799u32 {
                if is_segment_black(row[x as usize]) {
                    seg_left = Some(x);
                    break;
                }
            }
            if let Some(x) = seg_left {
                positions.push(x as i64);
            }
        }

        // PROGRESSION: the segment visited ≥3 distinct leading positions —
        // it EASED across the track, it did not freeze at one x. (A frozen
        // sweep — the `.get()` subscription regressed, or the phase never
        // ticks — would report ONE repeated position.)
        let n_distinct = distinct(&positions);
        assert!(
            n_distinct >= 3,
            "PROGRESSION: the indeterminate sweep segment must slide through \
             ≥3 distinct leading-x positions across a {}ms window (>{} laps of \
             {ANIMATION_PERIOD_MS}ms); it visited only {n_distinct} distinct \
             positions: {positions:?}. A single repeated position ⇒ the sweep \
             froze (the anim.value().get() subscription or the phase tick \
             regressed).",
            FRAMES as u64 * STEP_MS,
            (FRAMES as u64 * STEP_MS) / ANIMATION_PERIOD_MS,
        );

        // WRAP: the leading x DECREASED after climbing — the lap completed,
        // `ensure_sweep` re-armed (snap_to(0.0) + animate_to(1.0)), and the
        // segment restarted at the left. This is the CONTINUOUS-LOOP contract
        // (the only looping widget animation): a non-looping tween would
        // climb monotonically to the end and stop.
        assert!(
            has_wrap(&positions),
            "RE-ARM (WRAP): across >{} laps the sweep segment's leading x must \
             DECREASE at least once (climb to the right edge, then RESTART at \
             the left) — proof `ensure_sweep` re-arms the lap and the sweep \
             loops CONTINUOUSLY. It only ever increased: {positions:?}. The \
             lap re-arm branch (!is_animating ⇒ snap_to+animate_to) regressed \
             — the sweep runs one lap and freezes.",
            (FRAMES as u64 * STEP_MS) / ANIMATION_PERIOD_MS,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SPINNER — the rotation head advances around the ring + re-arms (wraps)
//   across more than one lap, same connected engaged-partial-repaint path.
// ─────────────────────────────────────────────────────────────────────────

const SPINNER_BLADES: usize = 8;

// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug-regression-pixel-progression-witness; mechanism=a bare-root ProgressSpinner rides the connected-path Animated<f32> rotation (ensure_rotation lap re-arm + anim.value().get() per-tick subscription) so the lit blade head advances around the ring AND wraps back each lap (>1 lap), under engaged partial repaint, mounted through the openapp public surface
#[test]
fn spinner_rotation_advances_and_re_arms_each_lap() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // Bare-root spinner — 200px, centered in the window; blades on an
        // 80px ring.
        let body = || WidgetApp::root(ProgressSpinner::new().size(200.0));
        let app = WidgetApp::new(body);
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

        // Locate the spinner's bounding box, hence its center + blade ring.
        let bg = harness.pixel_at_logical(50.0, 50.0);
        let mut min_x = u32::MAX;
        let mut max_x = 0u32;
        let mut min_y = u32::MAX;
        let mut max_y = 0u32;
        // ONE framebuffer read-back per frame, then scan the slice. Calling
        // `pixel_at_logical` per pixel re-read the whole 800x600 surface out of
        // Skia 480,000 times per frame — this test was 104–134 s in the bench.
        // Same pixels, same bounding box (scale factor 1: logical == physical).
        let (fb_w, _fb_h) = (800u32, 600u32);
        let rgba = harness.framebuffer_rgba();
        assert_eq!(
            rgba.len(),
            (fb_w as usize) * 600 * 4,
            "fixture guard: this scan assumes an 800x600 framebuffer at scale 1"
        );
        for y in 0..600u32 {
            let row = &rgba[(y as usize) * (fb_w as usize) * 4..];
            for x in 0..799u32 {
                let o = (x as usize) * 4;
                if [row[o], row[o + 1], row[o + 2], row[o + 3]] != bg {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(
            min_x != u32::MAX && max_x > min_x,
            "fixture guard: the spinner must paint blades (a non-background box) \
             somewhere in the window"
        );
        let cx = (min_x + max_x) as f32 / 2.0;
        let cy = (min_y + max_y) as f32 / 2.0;
        // ring_radius = diameter * 0.5 * 0.8 = 200 * 0.4 = 80.
        let ring_r = (max_x - min_x) as f32 / 2.0 * 0.8;

        // Fixture guard: exactly one blade slot is clearly darkest (the lit
        // head) — the others fade behind it. Sample the 8 blade slots and
        // confirm a real spread (the head is distinguishable).
        let sample_slots = |h: &mut HeadlessHarness<_>| -> [i64; SPINNER_BLADES] {
            let mut lums = [0i64; SPINNER_BLADES];
            for (i, lum) in lums.iter_mut().enumerate() {
                let frac = i as f32 / SPINNER_BLADES as f32;
                let ang = frac * std::f32::consts::TAU;
                let bx = cx + ring_r * ang.cos();
                let by = cy + ring_r * ang.sin();
                let p = h.pixel_at_logical(bx, by);
                *lum = p[0] as i64 + p[1] as i64 + p[2] as i64;
            }
            lums
        };
        let lums0 = sample_slots(&mut harness);
        let hi = *lums0.iter().max().unwrap();
        let lo = *lums0.iter().min().unwrap();
        assert!(
            hi - lo > 150,
            "fixture guard: the lit blade head must be clearly darker than the \
             faded trailing blades (a real ring spread); got slot luminances \
             {lums0:?} (spread {})",
            hi - lo
        );

        // The lit head = the DARKEST slot. Drive the fine cadence across >2
        // laps, recording the lit slot index each frame.
        let mut lit_slots: Vec<i64> = Vec::new();
        for _ in 0..FRAMES {
            harness.advance(Duration::from_millis(STEP_MS));
            let lums = sample_slots(&mut harness);
            let mut lit = 0usize;
            let mut best = i64::MAX;
            for (i, &l) in lums.iter().enumerate() {
                if l < best {
                    best = l;
                    lit = i;
                }
            }
            lit_slots.push(lit as i64);
        }

        // PROGRESSION: the lit head visited ≥3 distinct slots — the rotation
        // advanced around the ring, it did not freeze on one blade.
        let n_distinct = distinct(&lit_slots);
        assert!(
            n_distinct >= 3,
            "PROGRESSION: the spinner's lit blade head must advance through ≥3 \
             distinct ring slots across a {}ms window (>{} laps of \
             {ANIMATION_PERIOD_MS}ms); it visited only {n_distinct} distinct \
             slots: {lit_slots:?}. A single repeated slot ⇒ the rotation froze \
             (the anim.value().get() subscription or the phase tick regressed).",
            FRAMES as u64 * STEP_MS,
            (FRAMES as u64 * STEP_MS) / ANIMATION_PERIOD_MS,
        );

        // WRAP: the lit slot DECREASED after climbing — the head passed slot
        // 7 and restarted at slot 0, i.e. `ensure_rotation` re-armed the lap.
        // The continuous-loop contract, same as the bar.
        assert!(
            has_wrap(&lit_slots),
            "RE-ARM (WRAP): across >{} laps the spinner's lit slot must \
             DECREASE at least once (advance 0→7, then RESTART at 0) — proof \
             `ensure_rotation` re-arms the lap and the rotation loops \
             CONTINUOUSLY. It only ever increased: {lit_slots:?}. The lap \
             re-arm branch regressed — the spinner runs one revolution and \
             freezes.",
            (FRAMES as u64 * STEP_MS) / ANIMATION_PERIOD_MS,
        );
    });
}
