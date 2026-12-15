//! **Connected-path pixel witness — a DisclosureGroup `expanded` toggle
//! ANIMATES its body HEIGHT (eases through intermediate extents) instead
//! of snapping, under the engaged partial-repaint runtime, driven by REAL
//! wall-clock ticks.**
//!
//! # The gap this closes (animation-hardening campaign, 2026-07-07)
//!
//! The DisclosureGroup body-height tween is driven from
//! `structural_placement` (the Phase 5.8 "Fix A" re-home,
//! `disclosure_group.rs` ~1124-1225): on a toggle it diffs
//! `prior_expanded`, calls `drive_animation_to(target)`, and every solve
//! reads the rendered height via `anim.value().get()` under the connected
//! reconcile's `LayoutAffecting` tracking guard, so each
//! `advance_animations` value tick re-solves the body rect and the frame
//! eases tick-by-tick.
//!
//! The existing 5.8 witnesses prove the body APPEARS
//! (`disclosure_group_painted_frame.rs` — painted-frame coverage at
//! 0/50/100%) and the snap path is pinned
//! (`disclosure_group_reduce_motion.rs`). But NONE drives the mid-tween
//! HEIGHT PROGRESSION end-to-end: the painted-frame 50% state uses
//! `__set_animation_progress_for_test(0.5)` (a synthetic snap, not a real
//! tween), the 100% state runs under reduce-motion (snap, not ease), and
//! the reduce-motion witnesses read the signal-level height, never pixels
//! through the connected partial-repaint runtime with real ticks. This
//! witness fills that gap, mirroring `behav_sidebar_toggle_animates.rs`:
//! mount a DisclosureGroup with a tall, solid-colored body through the
//! PUBLIC surface, toggle `expanded`, and observe the painted body-fill
//! BOTTOM EDGE ease through an intermediate extent, settle at full,
//! animate back on collapse, and settle collapsed.
//!
//! # The observable
//!
//! The body is a `container().background(Solid(BODY_COLOR))` wrapping a
//! fixed-size child (so the container has a definite natural height — the
//! connected natural-measure pass commits it as the animation TARGET). The
//! runtime's `paint_subtree` walk paints the container fill into the
//! `structural_placement` body rect, CLIPPED to the animated `rendered_h`
//! band (`clip_children`), so the painted fill occupies
//! `y ∈ [HEADER_HEIGHT, HEADER_HEIGHT + rendered_h)`. Scanning a column at
//! the body's horizontal center for the LOWEST y whose pixel matches
//! `BODY_COLOR` yields that band's bottom edge — which IS the animation
//! observable. Collapsed → no body-fill pixel (band height 0). Fully
//! expanded → bottom edge at `HEADER_HEIGHT + full_extent`. Mid-tween →
//! strictly between.
//!
//! # Harness lessons (baked in, from the sidebar template)
//!
//! - `on_main` singleton main-thread worker (the signals runtime is
//!   main-thread-pinned).
//! - `partial_repaint_engaged()` fixture guard.
//! - A `Signal::set` only ENQUEUES; the first tick after it runs the solve
//!   that ARMS the tween. Sequence: `set` → `tick_n(1)` → then advance.
//! - The harness CLAMPS oversized per-tick animation deltas, so a
//!   sleep-then-one-tick does NOT fast-forward a tween. Real cadence is
//!   driven: `loop { sleep ~20ms; tick_n(1) }`, over a SLOWED (4s)
//!   animation so the mid-tween window is wide and flake-proof.
//! - Completion/settle arms use an `Instant` deadline loop, never a fixed
//!   tick count.

#![forbid(unsafe_code)]

use openapp::Styled;
use std::time::{Duration, Instant};

use openapp::{
    column, container, Color, Dimension, DisclosureGroup, Paint, Signal, Sizable, WidgetApp,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

/// DisclosureGroup header band height (mirrors the private `HEADER_HEIGHT`
/// in `disclosure_group.rs`; not re-exported, pinned here as the layout
/// constant the body band sits below).
const HEADER_H: f32 = 32.0;

/// The body's fixed inner-child height — the natural-measure the connected
/// pass commits for the body container, i.e. the target the expand tween
/// eases toward. Tall enough that the eased band is many pixels deep (wide,
/// flake-proof mid-tween window) yet fits below the 32px header inside the
/// 600px window.
const BODY_H: f32 = 180.0;

/// The body's fixed inner-child width.
const BODY_W: f32 = 240.0;

/// A vivid, unmistakable body-fill color — chosen far from the light-theme
/// window-clear (`~0xF5F5F7`) and any header chrome so the fill-extent scan
/// is unambiguous.
const BODY_COLOR: Color = Color::rgb(0x10, 0x60, 0xE0);

/// Column x to scan for the body fill — the body's horizontal center.
const PROBE_X: f32 = BODY_W / 2.0;

/// Top of the scan band: just below the header (the body starts painting at
/// `y = HEADER_H`).
const SCAN_Y0: u32 = HEADER_H as u32 + 1;

/// Bottom of the scan band: comfortably past the full body extent.
const SCAN_Y1: u32 = (HEADER_H + BODY_H + 40.0) as u32;

/// 4 s — the theme's `ExpandCollapse` step for this witness (card `w3-25`;
/// was `animation_duration(4s)`) — wide enough that a ~300ms mid-tween pause
/// lands robustly inside the easing window on a loaded machine, and the
/// per-tick clamp cannot fast-forward it.
const SLOW_DURATION: Duration = Duration::from_millis(4000);

/// Scan the probe COLUMN for the LOWEST (max) y whose pixel matches the
/// body-fill reference — the painted body band's bottom edge. `None` when no
/// body-fill pixel exists (band height 0 / collapsed / paint skipped).
fn body_fill_bottom<A: openapp_platform::App>(
    harness: &mut HeadlessHarness<A>,
    fill_ref: [u8; 4],
) -> Option<u32> {
    let mut found = None;
    for y in SCAN_Y0..=SCAN_Y1 {
        if harness.pixel_at_logical(PROBE_X, y as f32) == fill_ref {
            found = Some(y);
        }
    }
    found
}

fn build_body() -> impl openapp_widget::Widget + 'static {
    // A solid-fill background container wrapping a FIXED-size child. The
    // fixed child gives the wrapping container a definite natural (cap-free
    // MaxContent) height — which the connected natural-measure pass commits
    // as `measured_body_height`, the tween's target. (An empty
    // fixed-height container measures 0 in that pass; a child with definite
    // size is what forces the reliable measurement.) The container paints
    // BODY_COLOR across its whole solved box, clipped to the animated band.
    container().background(Paint::Solid(BODY_COLOR)).body(
        container()
            .width(Dimension::Px(BODY_W))
            .height(Dimension::Px(BODY_H)),
    )
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=bug-regression-pixel-witness; mechanism=expanded-toggle drives the connected-path Animated<f32> (structural_placement arm + anim.value().get() per-tick LayoutAffecting re-solve) so the body-fill band eases through intermediate HEIGHTS and settles, instead of snapping, under engaged partial repaint + real wall-clock ticks
#[test]
fn expanded_toggle_animates_the_body_height_instead_of_snapping() {
    on_main(|| {
        // Real (non-reduced) motion for the animated arms below. The
        // reference-capture prelude flips this ON transiently to snap; it is
        // restored to OFF before any easing arm.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let expanded: Signal<bool> = Signal::new(false);
        let root = || {
            let dg = DisclosureGroup::new("Section", expanded.clone()).body(build_body());
            WidgetApp::root(column().child(dg))
        };
        let app = WidgetApp::new_once(root).theme(Signal::new(slow_motion_theme()));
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

        // ── Reference-capture prelude ────────────────────────────────────
        // The group starts COLLAPSED, so no body pixel is on screen yet and
        // we cannot sample the fill color. Snap-expand it once (reduce-motion
        // ON so the connected animation reaches full in a bounded tick loop
        // with no wall-clock advance), capture the fill-color reference + the
        // full-extent bottom edge, then snap-collapse back to the collapsed
        // baseline. This is a FIXTURE-only measurement; the real animated
        // arms run below with reduce-motion OFF.
        openapp_widget::animation::set_reduce_motion_for_test(true);
        expanded.set(true);
        {
            let __w606_frame_count: u64 = 8;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let fill_ref = harness.pixel_at_logical(PROBE_X, HEADER_H + 8.0);
        let background = harness.pixel_at_logical(PROBE_X, HEADER_H + BODY_H + 20.0);
        assert_ne!(
            fill_ref, background,
            "fixture guard: the body fill must differ from the window background \
             (sampled just below the full body extent)"
        );
        // The fill reference must be the vivid body color we set (proves the
        // body container's background actually painted, not some chrome).
        assert_eq!(
            fill_ref,
            [BODY_COLOR.r(), BODY_COLOR.g(), BODY_COLOR.b(), 0xFF],
            "fixture guard: the sampled body fill must be the BODY_COLOR we set \
             (Solid background paint reached the framebuffer); got {fill_ref:?}"
        );
        let full_bottom = body_fill_bottom(&mut harness, fill_ref)
            .expect("fixture guard: the fully-expanded body must paint its fill band");
        // Full extent ≈ HEADER_H + BODY_H (clip band == measured body height).
        assert!(
            (((HEADER_H + BODY_H) as u32).saturating_sub(6)..=((HEADER_H + BODY_H) as u32 + 6))
                .contains(&full_bottom),
            "fixture guard: fully-expanded body-fill bottom edge ~{} \
             (HEADER_H + BODY_H); got {full_bottom}",
            (HEADER_H + BODY_H) as u32
        );

        // Snap back to collapsed and confirm the baseline: no body-fill pixel.
        expanded.set(false);
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            body_fill_bottom(&mut harness, fill_ref).is_none(),
            "fixture guard: after a snap-collapse the body-fill band must be gone \
             (collapsed baseline)"
        );
        // Restore real motion for the eased arms.
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // A mid-tween band bottom must sit strictly between collapsed (0
        // body-fill) and the full extent. In BAND terms (bottom edge y):
        // strictly above `full_bottom` and strictly below it by a margin, and
        // strictly below the header top of the band.
        let collapsed_edge = HEADER_H as u32; // band height 0 → fill starts at header
        let intermediate = |edge: u32| edge > collapsed_edge + 4 && edge + 6 < full_bottom;

        // ── (a) Expand arm: mid-tween the body-fill band must be PRESENT at
        //        an INTERMEDIATE bottom edge. Baseline (snap): the body jumps
        //        to full on the first post-toggle tick — RED here.
        expanded.set(true);
        // First tick runs the toggle solve — `structural_placement` ARMS the
        // tween there (the set alone only enqueues). Then drive frame cadence
        // on the harness clock (20 ms steps) for ~300ms into the 4s easing
        // window.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        for _ in 0..15 {
            harness.advance(Duration::from_millis(20));
        }
        let mid_expand = body_fill_bottom(&mut harness, fill_ref);
        match mid_expand {
            Some(edge) => assert!(
                intermediate(edge),
                "expand must EASE: ~300ms into a 4s tween the body-fill band bottom \
                 edge must sit strictly between collapsed ({collapsed_edge}) and full \
                 ({full_bottom}); got {edge} (== full ⇒ the toggle snapped)"
            ),
            None => panic!(
                "expand must ANIMATE, not snap: ~300ms into a 4s tween the body fill \
                 must be on screen at an intermediate height. No body-fill pixel exists \
                 — either the toggle produced NO body (the dead-`animate_to` \
                 connected-path defect) or it snapped straight past the scan window."
            ),
        }

        // ── (b) Expand completion: ticking past the duration settles at the
        //        full body extent.
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let edge = body_fill_bottom(&mut harness, fill_ref);
            if edge == Some(full_bottom) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the expand tween must SETTLE at the full body extent {full_bottom}; \
                 last observed {edge:?} (the animation stalled — per-tick value writes \
                 are not re-solving the body rect?)"
            );
            harness.advance(Duration::from_millis(25));
        }

        // ── (c) Collapse arm: mid-tween the band must ease BACK to an
        //        intermediate bottom edge (baseline snaps straight to gone —
        //        RED), then settle fully collapsed.
        expanded.set(false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        for _ in 0..15 {
            harness.advance(Duration::from_millis(20));
        }
        let mid_collapse = body_fill_bottom(&mut harness, fill_ref);
        match mid_collapse {
            Some(edge) => assert!(
                intermediate(edge),
                "collapse must EASE: ~300ms into a 4s tween the body-fill band bottom \
                 edge must sit strictly between collapsed ({collapsed_edge}) and full \
                 ({full_bottom}); got {edge}"
            ),
            None => panic!(
                "collapse must ANIMATE, not snap: ~300ms into a 4s tween the body fill \
                 must still be on screen at an intermediate height. It is GONE — the \
                 expanded flip collapsed the body in a single solve (the snap this \
                 witness pins)."
            ),
        }

        // ── Collapse completion: the body-fill band is fully erased.
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if body_fill_bottom(&mut harness, fill_ref).is_none() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the collapse tween must COMPLETE (body-fill band erased) within the \
                 deadline — the animation stalled"
            );
            harness.advance(Duration::from_millis(25));
        }
    });
}

/// Card `w3-25`: the ease's length is the theme's `ExpandCollapse` motion
/// role, so the slow ease is the app theme's `standard` step stretched to
/// [`SLOW_DURATION`].
fn slow_motion_theme() -> openapp::Theme {
    let mut theme = openapp::Theme::system();
    theme.motion.standard = SLOW_DURATION;
    theme
}
