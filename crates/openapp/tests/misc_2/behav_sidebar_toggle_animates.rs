//! **Connected-path pixel witness — a Sidebar `visible` toggle ANIMATES
//! (eases through intermediate widths) instead of snapping, under the
//! engaged partial-repaint runtime.**
//!
//! # The bug this pins (peek-paint audit follow-on, 2026-07-07)
//!
//! The Sidebar's animation-driving logic — subscribe to `visible`/`width`,
//! arm the `Animated<f32>`, `animate_to(target)` on a toggle — lived ONLY
//! in `Renderable::layout`. But the connected production runtime NEVER
//! calls a hooked widget's `Renderable::layout` (only the no-hook
//! childless-leaf measure fallback reaches it, and the Sidebar has both a
//! `taffy_style_contribution` and a child). So `animate_to` was DEAD CODE:
//! the anim value sat at its lazy-init seed forever and a `visible` toggle
//! SNAPPED in a single solve (the `layout_style` min-width floor re-solved
//! straight to the new target — instrumentation showed `Sidebar::layout`
//! firing zero times across startup + toggles through a real
//! `WidgetApp`/`HeadlessHarness`).
//!
//! The fix ports DisclosureGroup's Phase 5.8 "Fix A" re-home
//! (disclosure_group.rs `structural_placement`): `structural_placement` —
//! which runs per solve under the connected reconcile's `LayoutAffecting`
//! tracking guard — arms the animation on a target change (diffed against
//! `prior_anim_target` so per-tick re-solves don't reset the easing), and
//! both it and the `layout_style` floor read the rendered width from
//! `anim.value().get()`, so every `advance_animations` value tick marks
//! the Sidebar layout-dirty and the frame eases tick-by-tick.
//!
//! # The witness
//!
//! The resize handle (a 4px `defaults::rule` strip at the sidebar's
//! trailing edge, full height) tracks the rendered width, so its
//! rightmost-x IS the animation observable:
//!
//! - collapse arm: `visible.set(false)` → ~300ms into the tween
//!   the handle must still be PRESENT at an INTERMEDIATE x (2..=194).
//!   At the pre-fix baseline the sidebar vanishes on the first tick
//!   (snap) — the handle is gone — so this asserts RED.
//! - completion arm: ticking past the 1.67s duration must fully collapse
//!   the sidebar (no handle pixels remain).
//! - expand arm: `visible.set(true)` → mid-tween the handle is present at
//!   an intermediate x again (baseline snaps straight to ~198 — RED),
//!   then settles back at the original edge.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp::{row, sidebar, spacer, Signal, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};

use openapp_test_worker::on_main;

/// Sidebar target width. The handle strip occupies
/// `[SIDEBAR_WIDTH - 4, SIDEBAR_WIDTH)` when fully open.
const SIDEBAR_WIDTH: f32 = 200.0;

/// Probe row — mid-height, far from any future chrome.
const PROBE_Y: f32 = 300.0;

/// ≈1.67 s — the theme's `ExpandCollapse` step for this witness (card
/// `w3-25`; was `animation_speed(0.01)` → `1/0.01/60`), wide enough that a ~250ms mid-tween
/// pause lands robustly inside the easing window on a loaded machine.
const SLOW_DURATION: Duration = Duration::from_millis(1667);

/// Scan the probe row for the RIGHTMOST x whose pixel matches the handle
/// color reference. `None` when no handle pixel exists (sidebar fully
/// collapsed / paint skipped).
fn rightmost_handle_x<A: openapp_platform::App>(
    harness: &mut HeadlessHarness<A>,
    handle_ref: [u8; 4],
) -> Option<u32> {
    let mut found = None;
    for x in 0..=(SIDEBAR_WIDTH as u32 + 40) {
        if harness.pixel_at_logical(x as f32, PROBE_Y) == handle_ref {
            found = Some(x);
        }
    }
    found
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=visible-toggle drives the connected-path Animated<f32> (structural_placement arm + anim.value().get() per-tick LayoutAffecting re-solve) so the sidebar frame/handle eases through intermediate widths and settles, instead of snapping, under engaged partial repaint
#[test]
fn visible_toggle_animates_the_sidebar_instead_of_snapping() {
    on_main(|| {
        let visible: Signal<bool> = Signal::new(true);
        let width: Signal<f32> = Signal::new(SIDEBAR_WIDTH);

        let body = || {
            WidgetApp::root(
                row()
                    .child(
                        sidebar(spacer())
                            .visible(visible.clone())
                            .resizable_width(width.clone())
                            .resizable(true),
                    )
                    .child(spacer()),
            )
        };
        let app = WidgetApp::new_once(body).theme(Signal::new(slow_motion_theme()));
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

        // Fixture guards: the handle strip is painted at the open
        // sidebar's trailing edge and is distinguishable from both the
        // main-area background and the sidebar fill.
        let handle_ref = harness.pixel_at_logical(SIDEBAR_WIDTH - 2.0, PROBE_Y);
        let background = harness.pixel_at_logical(400.0, PROBE_Y);
        let fill = harness.pixel_at_logical(50.0, PROBE_Y);
        assert_ne!(
            handle_ref, background,
            "fixture guard: the resize-handle color must differ from the main-area background"
        );
        assert_ne!(
            handle_ref, fill,
            "fixture guard: the resize-handle color must differ from the sidebar fill"
        );
        let initial_edge = rightmost_handle_x(&mut harness, handle_ref)
            .expect("fixture guard: the open sidebar must paint its handle strip");
        assert!(
            (190..=205).contains(&initial_edge),
            "fixture guard: open-sidebar handle edge ~{SIDEBAR_WIDTH}, got {initial_edge}"
        );

        // ── Collapse arm: mid-tween the handle must be PRESENT at an
        //    INTERMEDIATE x. Baseline (snap): the sidebar vanishes on the
        //    first post-toggle tick — no handle anywhere — RED here.
        visible.set(false);
        // First tick runs the toggle solve — `structural_placement` ARMS
        // the tween there (the set alone only enqueues). Then drive frame
        // cadence on the harness clock (20 ms steps) for ~300ms into the
        // ~1.67s easing window.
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
        let mid_collapse = rightmost_handle_x(&mut harness, handle_ref);
        match mid_collapse {
            Some(edge) => assert!(
                (2..=194).contains(&edge),
                "collapse must EASE: ~300ms into a ~1.67s tween the handle edge must sit \
                 strictly between collapsed (0) and open ({initial_edge}); got {edge}"
            ),
            None => panic!(
                "collapse must ANIMATE, not snap: ~300ms into a ~1.67s tween the handle \
                 must still be on screen at an intermediate x. It is GONE — the visible \
                 flip collapsed the sidebar in a single solve (the dead-`animate_to` \
                 connected-path snap this witness pins)."
            ),
        }

        // ── Completion arm: ticking past the duration fully collapses.
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if rightmost_handle_x(&mut harness, handle_ref).is_none() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the collapse tween must COMPLETE (handle erased) within the deadline — \
                 the animation stalled (per-tick value writes are not re-solving?)"
            );
            harness.advance(Duration::from_millis(25));
        }

        // ── Expand arm: mid-tween intermediate again (baseline snaps
        //    straight to the full edge — RED), then settles restored.
        visible.set(true);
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
        let mid_expand = rightmost_handle_x(&mut harness, handle_ref);
        match mid_expand {
            Some(edge) => assert!(
                (2..=194).contains(&edge),
                "expand must EASE: ~300ms into a ~1.67s tween the handle edge must sit \
                 strictly between collapsed (0) and open ({initial_edge}); got {edge} \
                 (== open ⇒ the toggle snapped)"
            ),
            None => panic!(
                "expand must start painting mid-tween: ~300ms into a ~1.67s tween the \
                 handle must be on screen at an intermediate x, but no handle pixel exists"
            ),
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let edge = rightmost_handle_x(&mut harness, handle_ref);
            if edge == Some(initial_edge) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the expand tween must SETTLE back at the original handle edge \
                 {initial_edge}; last observed {edge:?}"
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
