//! **Adversarial conformance — Card N (C4): env swap MID-animation.**
//! SegmentedControl — Theme swap AND live RTL flip mid indicator-slide.
//!
//! Condition class C4 (environment change while an animation is in flight):
//! start the `Animated<Rect>` indicator slide (a real bound-selection flip),
//! then MID-FLIGHT either (a) swap the `Signal<Theme>` light→dark, or (b) flip
//! the window `LayoutDirection` Ltr→Rtl, then tick the animation clock to
//! completion. The documented post-condition the card names:
//!
//!   "the animation completes to the correct final geometry/color, does not
//!    restart or freeze, indicator lands correctly mirrored."
//!
//! # Oracle
//!
//! WIDGETS.md §35 documents the `Animated<Rect>` indicator that slides ~150ms
//! between segments (the `Feedback` motion role — card `w3-25`; was
//! `INDICATOR_DURATION`). There is NO documented behavior for
//! a theme/direction swap MID-slide — so the two arms assert the most
//! defensible coherent invariant (NO_SPEC → doctrine proposal):
//!
//!  * Theme-swap arm: the Animated<Rect> is theme-INDEPENDENT state; a theme
//!    swap must NOT restart it from the slide start nor freeze it — it must
//!    settle at the target-segment rect the same as with no swap, and the pill
//!    RE-COLORS to the new theme's indicator constant on the next paint.
//!  * RTL-flip arm: SegmentedControl computes its per-segment rects
//!    LEFT-to-RIGHT from `bounds.origin.x + seg_width * i`
//!    (`segmented_control/mod.rs`) with NO read of `ctx.direction` — the
//!    control has NO RTL layout mirroring at all. So the indicator lands on the
//!    LTR-ordered target segment, unaffected by the flip: coherent + no
//!    restart/freeze, but NOT geometrically mirrored. The card's "indicator
//!    lands correctly mirrored" is therefore an UNMET adversary expectation —
//!    documented in this witness as a proposal (see the RTL test's verdict
//!    note), NOT asserted as a failing pin, because §35 never promises RTL
//!    mirroring for this widget.
//!
//! # Band-aid immunity
//!
//! The load-bearing observable is the EXACT `Animated<Rect>` the paint path
//! drives, read through an `Rc` handle cloned BEFORE the control moved into the
//! arena (`indicator_handle_for_test`) — the same idiom as
//! `behav_segmented_control_indicator_slides_through_app_draw.rs`. If a theme
//! swap were to rebuild the widget subtree (dropping + re-snapping the
//! indicator), this retained handle would be stale and never reach the target,
//! so the assertion catches a restart. Framedumps (pixel truth of the pill
//! color + position) are captured as human-review evidence, never as the sole
//! oracle.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{LayoutDirection, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Visual>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{animation::Animated, WidgetApp};
use openapp_widgets::{segmented_control, SegmentedControl};

const WINDOW: Size = Size {
    width: 480.0,
    height: 120.0,
};

fn indicator_rect(handle: &Rc<RefCell<Option<Animated<Rect>>>>) -> Option<Rect> {
    handle.borrow().as_ref().map(|a| a.value_signal().peek())
}

fn is_animating(handle: &Rc<RefCell<Option<Animated<Rect>>>>) -> bool {
    handle
        .borrow()
        .as_ref()
        .map(|a| a.is_animating())
        .unwrap_or(false)
}

/// C4 cell N-SC-theme — Theme signal swapped MID indicator-slide.
#[test]
fn segmented_indicator_completes_through_theme_swap_mid_slide() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // Bound selection, starts on segment 0. Theme starts light.
        let selected: Signal<u8> = Signal::new(0);
        let theme_sig: Signal<Theme> = Signal::new(Theme::light());

        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        let indicator = ctrl.indicator_handle_for_test();

        let app = WidgetApp::new_once(move || WidgetApp::root(ctrl)).theme(theme_sig.clone());
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warm up: converge layout + first paint snaps indicator to seg 0.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let base = indicator_rect(&indicator).expect("indicator constructed on first paint");
        assert!(
            base.origin.x.abs() < 1.0,
            "baseline: indicator parked on segment 0 (origin.x≈0), got {}",
            base.origin.x
        );
        let cell_w = base.size.width;
        let target_x = base.origin.x + 2.0 * cell_w;
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sc_theme_00_before_light_seg0",
        )
        .expect("scenario dump");

        // Kick the slide toward segment 2.
        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Advance a little so the slide is genuinely mid-flight (not settled).
        harness.advance(Duration::from_millis(16));
        harness.advance(Duration::from_millis(16));
        let mid = indicator_rect(&indicator).expect("indicator present mid-slide");
        assert!(
            is_animating(&indicator),
            "precondition: indicator must still be sliding when we swap the theme; \
             it already settled — shrink the pre-swap advance"
        );
        assert!(
            mid.origin.x > base.origin.x + 1.0 && mid.origin.x < target_x - 1.0,
            "precondition: mid-slide rect must be strictly between seg0 ({}) and \
             seg2 target ({target_x}); got {}",
            base.origin.x,
            mid.origin.x
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!(
                "adversarial_framedumps/N/sc_theme_01_midslide_light_x{:.0}",
                mid.origin.x
            ),
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: swap the theme light→dark mid-slide. ──
        theme_sig.set(Theme::dark());
        SignalRuntime::flush();
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sc_theme_02_swap_instant_dark",
        )
        .expect("scenario dump");

        // Settle the finite slide. It must reach Idle BEFORE the cap — proving
        // the swap neither froze it (would run the full cap) nor restarted it.
        let steps = harness.settle(Duration::from_millis(16), 64);
        assert!(
            steps < 64,
            "the indicator slide must SETTLE (reach Idle) before the 64-step cap \
             even though the theme was swapped mid-flight; ran the full {steps} \
             steps ⇒ the swap FROZE/stalled the animation"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── Assertion 1 (geometry): slid to seg 2, unaffected by the swap. ──
        let final_rect = indicator_rect(&indicator).expect("indicator present");
        assert!(
            (final_rect.origin.x - target_x).abs() < 2.0,
            "indicator must SLIDE to segment 2 through the mid-flight theme swap. \
             target origin.x≈{target_x}, got {}. If ≈{} (the mid-swap position) \
             the swap FROZE the slide; if ≈0 it RESTARTED from seg0.",
            final_rect.origin.x,
            mid.origin.x
        );
        assert!(
            !is_animating(&indicator),
            "the slide must be settled (not animating) after the cap-free settle"
        );

        // ── Assertion 2 (color truth): the pill re-colored to the DARK theme. ──
        // The pill is `defaults::raised_surface`: opaque white on light, gray
        // 0x63 on dark (card `w3-03`). Probe the left
        // quarter of segment 2 (clear of the centered label glyph), where the
        // pill now sits.
        let y = base.origin.y + base.size.height * 0.5;
        let seg2_probe_x = base.origin.x + cell_w * 2.20;
        let px = harness.pixel_at_logical(seg2_probe_x, y);
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!(
                "adversarial_framedumps/N/sc_theme_03_after_dark_seg2_rgba{}_{}_{}",
                px[0], px[1], px[2]
            ),
        )
        .expect("scenario dump");
        let is_white = px[0] > 240 && px[1] > 240 && px[2] > 240;
        assert!(
            !is_white,
            "after the light→dark swap the segment-2 pill must NO LONGER be the \
             light-theme opaque-white indicator; got rgba={px:?}. A still-white \
             pill ⇒ the theme swap never reached the paint body (is_dark stale)."
        );
        // Positive pin: the pill is present (not background) — a dark gray fill.
        assert!(
            px[3] > 200 && (px[0] as i32 + px[1] as i32 + px[2] as i32) < 3 * 200,
            "the segment-2 pill must paint the dark raised surface \
             (≈{:?}); got rgba={px:?}",
            openapp_style::defaults::raised_surface(&openapp_style::Theme::dark())
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// C4 cell N-SC-rtl — LayoutDirection flipped Ltr→Rtl MID indicator-slide.
///
/// VERDICT: SPEC. An RTL flip is a pure LAYOUT change — it re-mirrors the
/// segment bands about the control's center (`apinw_nw5_segmented_control_rtl_mirror`
/// pins the mirroring) WITHOUT changing the bound selection. Per GAPS G68 the
/// indicator must RE-TARGET to the selected segment's live rect on any layout
/// change, so after the flip the pill follows the selected segment ("Three",
/// declaration index 2) to its RTL-mirrored home at VISUAL position 0 — the
/// control's LEFT edge (`origin.x ≈ base.origin.x`). It does this coherently:
/// a rigid re-target (a layout change is not a user-visible transition), so the
/// indicator settles rather than freezing or restarting.
///
/// Pre-G68 this test pinned the *bug* as NO_SPEC: the indicator stranded at the
/// stale LTR target (`origin.x ≈ 320`), where "One" now paints under RTL — the
/// pill marking the WRONG segment. The G68 layout-retarget fix corrects it to
/// follow its own segment across the flip.
#[test]
fn segmented_indicator_completes_through_rtl_flip_mid_slide() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(0);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        let indicator = ctrl.indicator_handle_for_test();

        let app = WidgetApp::new_once(move || WidgetApp::root(ctrl));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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
        let base = indicator_rect(&indicator).expect("indicator constructed");
        let cell_w = base.size.width;
        let target_x = base.origin.x + 2.0 * cell_w;
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sc_rtl_00_before_ltr_seg0",
        )
        .expect("scenario dump");

        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness.advance(Duration::from_millis(16));
        harness.advance(Duration::from_millis(16));
        let mid = indicator_rect(&indicator).expect("mid-slide rect");
        assert!(
            is_animating(&indicator),
            "precondition: still sliding when we flip direction"
        );
        assert!(
            mid.origin.x > base.origin.x + 1.0 && mid.origin.x < target_x - 1.0,
            "precondition: mid-slide strictly between seg0 and seg2; got {}",
            mid.origin.x
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!(
                "adversarial_framedumps/N/sc_rtl_01_midslide_ltr_x{:.0}",
                mid.origin.x
            ),
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: flip the window to RTL mid-slide. ──
        harness
            .app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sc_rtl_02_swap_instant_rtl",
        )
        .expect("scenario dump");

        let steps = harness.settle(Duration::from_millis(16), 64);
        assert!(
            steps < 64,
            "the slide must SETTLE before the cap despite the mid-flight RTL flip; \
             ran the full {steps} steps ⇒ the flip froze/stalled it"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // G68: the RTL flip re-mirrors the bands (a layout change), so the
        // indicator RE-TARGETS to the selected segment's mirrored rect. Segment
        // "Three" (index 2) mirrors to VISUAL position 0 — the control's left
        // edge — so the pill follows it there (origin.x ≈ base.origin.x), NOT
        // to the stale LTR target where "One" now paints.
        let mirrored_target_x = base.origin.x; // seg2 under RTL = visual pos 0.
        let final_rect = indicator_rect(&indicator).expect("indicator present");
        assert!(
            (final_rect.origin.x - mirrored_target_x).abs() < 2.0,
            "G68: after an RTL flip mid-slide the indicator must FOLLOW its \
             selected segment (\"Three\", index 2) to its mirrored band at \
             visual position 0 (origin.x≈{mirrored_target_x}); got {}. A value \
             ≈{} (the stale LTR target) would mean the flip left the pill on the \
             WRONG segment — the pre-G68 bug this test used to pin. The band \
             mirroring itself is pinned by apinw_nw5_segmented_control_rtl_mirror.",
            final_rect.origin.x,
            target_x
        );
        assert!(
            !is_animating(&indicator),
            "slide settled (not animating) after the RTL flip"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sc_rtl_03_after_rtl_settled",
        )
        .expect("scenario dump");

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}
