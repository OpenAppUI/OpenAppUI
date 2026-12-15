//! **Connected-path pixel PROGRESSION witness — a `SegmentedControl`
//! selection change SLIDES the indicator pill (eases through intermediate
//! x positions) instead of snapping, under the engaged partial-repaint
//! runtime, mounted through the `openapp` PUBLIC builder surface.**
//!
//! # The hardening bar this closes
//!
//! The existing SegmentedControl animation coverage proves the slide via:
//!
//!  * `openapp-widgets/tests/widget_segmented_control_animated_indicator.rs`
//!    — a manually `scope_run`-wrapped `paint_once` + a direct
//!    `Runtime::advance_animations`, reading the `Animated<Rect>` handle. It
//!    does NOT ride the connected `App::draw` / engaged-partial-repaint
//!    frame — the seam the sidebar-rot post-mortem demands.
//!  * `openapp-widgets/tests/behav_segmented_control_indicator_slides_through_app_draw.rs`
//!    — a `HeadlessHarness` + `WidgetApp` witness, but it (a) builds against
//!    the `openapp_widgets` / `openapp_widget` crates directly, NOT the
//!    `openapp` umbrella an app actually uses, (b) never asserts
//!    `partial_repaint_engaged()`, (c) uses `settle()` and pins only the
//!    FINAL rest position + a single final pixel — it never proves the pill
//!    visits an INTERMEDIATE x mid-tween, and (d) never flips the selection
//!    BACK to prove the reverse slide.
//!
//! This witness drives the END-TO-END path the sidebar rot exposed:
//! `openapp::segmented_control` → `openapp::WidgetApp` → `HeadlessHarness`
//! → ENGAGED partial repaint → real per-frame animation ticks → PIXELS,
//! and pins the animation as a PROGRESSION (mid-tween intermediate
//! positions in BOTH directions), not just an endpoint.
//!
//! # The observable
//!
//! Light-mode default ⇒ the selection indicator pill fills with
//! `defaults::raised_surface` (opaque white [255,255,255,255], card
//! `w3-03`). It is the only pure-white ink in the control row: the container
//! fill is grey `NEUTRAL_FILL_LIGHT` ([233,233,235]) and the
//! per-segment labels are dark glyphs. So the LEFTMOST pure-white pixel in
//! the control's mid-height row IS the pill's animated leading edge —
//! exactly the sidebar template's `rightmost_handle_x` idiom, mirrored.
//!
//! As a bare `WidgetApp` root the control FILLS the window (800px wide, 3
//! segments ≈ 266px each), so segment 0's pill leading edge rests at the
//! ~2px inset and segment 2's rests near 2·266+2 ≈ 535. The rest positions
//! are captured from the live fixture (`rest0` / `rest2`), never hardcoded.
//!
//! # Why a progression witness (not a single timed probe)
//!
//! `SegmentedControl` exposes NO duration/speed builder — `INDICATOR_DURATION`
//! is a fixed 150ms const — so a single timed mid-tween probe would be
//! flake-prone. Instead the witness drives a fine per-frame `advance(6ms)`
//! cadence (each `advance` runs `advance_animations(delta)` then a real
//! ENGAGED `tick`; the synthetic clock makes it deterministic, no
//! wall-clock flake) and RECORDS the pill leading-x at every frame, then
//! asserts the pill was observed at ≥1 STRICTLY-INTERMEDIATE x (in the open
//! interval between the two rest edges) — the band-aid-immune "it eased, it
//! did not snap" proof — plus the settle at the target, plus the reverse
//! slide through an intermediate + settle-back.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{segmented_control, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

/// Probe the pill at the control's mid-height row (the control is 28px tall
/// at the window top-left; 14 is its vertical centre).
const PROBE_Y: f32 = 14.0;
/// Scan the full window width (exclusive of the 800px right edge, which is
/// out of bounds for `pixel_at`).
const SCAN_X_MAX: u32 = 799;

/// `true` for the opaque-white indicator pill fill
/// (`defaults::raised_surface` on light = [255,255,255,255]). The grey
/// container fill ([233,233,235]) and dark label glyphs never satisfy it.
fn is_pill_white(px: [u8; 4]) -> bool {
    px[0] > 250 && px[1] > 250 && px[2] > 250 && px[3] > 250
}

/// Leftmost x whose mid-row pixel is pill-white — the pill's animated
/// leading edge. `None` when no pill pixel exists in the row.
fn pill_leading_x<A: openapp_platform::App>(harness: &mut HeadlessHarness<A>) -> Option<u32> {
    (0..=SCAN_X_MAX).find(|&x| is_pill_white(harness.pixel_at_logical(x as f32, PROBE_Y)))
}

/// Drive `frames` engaged animation frames at a fine `step` cadence,
/// recording the pill leading-x at each frame. The first entry is the
/// leading-x BEFORE the loop (the just-after-arm position).
fn record_slide<A: openapp_platform::App>(
    harness: &mut HeadlessHarness<A>,
    frames: usize,
    step: Duration,
) -> Vec<u32> {
    let mut positions: Vec<u32> = Vec::new();
    if let Some(x) = pill_leading_x(harness) {
        positions.push(x);
    }
    for _ in 0..frames {
        harness.advance(step);
        if let Some(x) = pill_leading_x(harness) {
            positions.push(x);
        }
    }
    positions
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=bug-regression-pixel-progression-witness; mechanism=an external selected.set drives the connected-path Animated<Rect> indicator (paint-armed animate_to + anim.value().get() per-tick PaintOnly re-solve) so the pill EASES through intermediate x positions and settles, then reverse-slides through an intermediate + settles-back, under engaged partial repaint, mounted through the openapp public surface
#[test]
fn segmented_indicator_slides_through_intermediates_and_settles() {
    on_main(|| {
        // Reduce-motion OFF: `animate_to` schedules a real slide (not a
        // snap). This is the state a user actually sees.
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(0);
        let body = || {
            WidgetApp::root(
                segmented_control(selected.clone())
                    .segment(0u8, "One")
                    .segment(1u8, "Two")
                    .segment(2u8, "Three"),
            )
        };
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

        // Fixture guards: the pill is distinguishable from the container
        // fill and the window background, and rests near segment 0's left
        // inset at startup.
        let container = harness.pixel_at_logical(400.0, PROBE_Y);
        assert!(
            !is_pill_white(container),
            "fixture guard: the un-selected segment area must be the grey container fill, \
             not pill-white; got {container:?} at x=400"
        );
        let rest0 = pill_leading_x(&mut harness)
            .expect("fixture guard: the pill must paint on segment 0 at startup");
        assert!(
            rest0 <= 12,
            "fixture guard: segment-0 pill leading edge should hug the left inset (≈2), got {rest0}"
        );

        // ── Forward slide arm: flip to segment 2 (the far right). The pill
        //    must EASE rightward — observed at ≥1 strictly-intermediate x —
        //    then SETTLE near segment 2's rest edge.
        selected.set(2u8);
        // First tick runs the selection solve — `paint` diffs `selected`
        // against `last_selected` and ARMS `animate_to` there (the set
        // alone only enqueues the PaintOnly dirty). Then drive fine frame
        // cadence: ~150ms tween ÷ 6ms/frame ≈ 25 easing frames; 60 frames
        // (≈360ms) lets the tail settle.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let forward = record_slide(&mut harness, 60, Duration::from_millis(6));

        let rest2 = *forward
            .last()
            .expect("pill must be present after the forward slide settles");
        // Segment 2 rest edge = two ≈266px cells in + inset ≈ 535 (window-
        // filling root: 800px / 3 segments). Assert it settled to the RIGHT
        // half and is clearly a different segment than rest0.
        assert!(
            rest2 > 480 && rest2 <= SCAN_X_MAX,
            "the forward slide must SETTLE at segment 2's rest edge (≈535, the right third \
             of the 800px control); got {rest2}. Full slide: {forward:?}"
        );

        // PROGRESSION: the pill must have been observed at ≥1 x STRICTLY
        // between the two rest edges — proof it EASED across, not snapped.
        // (A snap jumps rest0→rest2 in a single frame: no sample lands in
        // the open interval.)
        let lo = rest0 + 20;
        let hi = rest2.saturating_sub(20);
        let fwd_intermediates: Vec<u32> = forward
            .iter()
            .copied()
            .filter(|&x| x > lo && x < hi)
            .collect();
        assert!(
            !fwd_intermediates.is_empty(),
            "the indicator must SLIDE through intermediate x positions, not SNAP: no \
             recorded pill leading-x fell strictly between segment-0 rest ({rest0}) and \
             segment-2 rest ({rest2}) (open interval ({lo},{hi})). Observed positions \
             across the tween: {forward:?}. A snap would jump straight from {rest0} to \
             {rest2}."
        );

        // ── Reverse arm: flip BACK to segment 0. The pill must ease
        //    LEFTWARD through an intermediate x again, then settle back at
        //    the original rest0.
        selected.set(0u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let reverse = record_slide(&mut harness, 60, Duration::from_millis(6));

        let settled_back = *reverse
            .last()
            .expect("pill must be present after the reverse slide settles");
        assert!(
            settled_back <= 12,
            "the reverse slide must SETTLE back at segment 0's rest edge (≈{rest0}); got \
             {settled_back}. Full reverse slide: {reverse:?}"
        );

        let rev_intermediates: Vec<u32> = reverse
            .iter()
            .copied()
            .filter(|&x| x > lo && x < hi)
            .collect();
        assert!(
            !rev_intermediates.is_empty(),
            "the reverse indicator slide must EASE through intermediate x positions, not \
             SNAP back: no recorded pill leading-x fell strictly between {rest0} and \
             {rest2} (open interval ({lo},{hi})). Observed positions: {reverse:?}."
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
