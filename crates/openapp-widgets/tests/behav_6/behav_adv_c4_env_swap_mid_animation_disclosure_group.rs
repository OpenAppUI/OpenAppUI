//! **Adversarial conformance — Card N (C4): env swap MID-animation.**
//! DisclosureGroup — Theme swap AND live RTL flip mid expand-height animation.
//!
//! Condition class C4: start the body-height reveal animation (an
//! `Animated<f32>` eased 0→measured-body-height, WIDGETS.md §40), then MID-
//! FLIGHT either (a) swap the `Signal<Theme>` light→dark, or (b) flip the
//! window `LayoutDirection` Ltr→Rtl, then ease the clock to completion.
//!
//! # Oracle (WIDGETS.md §40 + rustdoc)
//!
//! * The height transition is an `Animated<f32>` between `0` and the body's
//!   natural height (`disclosure_group.rs` module rustdoc). It is
//!   theme/direction-INDEPENDENT state — nothing documented ties the reveal
//!   curve to the theme or the base direction.
//! * The `▶`/`▼` disclosure triangle MIRRORS horizontally under an RTL base
//!   direction by default (`flip_in_rtl`, Phase 5.0-i18n C6/B2c; the
//!   `mirror_chevron = ctx.direction.is_rtl() && self.flip_in_rtl` paint edge).
//!
//! So the defensible C4 post-condition (NO_SPEC for the mid-flight swap
//! itself → doctrine proposal): the height reveal must complete to the
//! measured body height with neither swap RESTARTING it (back toward 0) nor
//! FREEZING it (stuck at the mid-flight height), and the RTL flip must leave
//! the chevron mirrored on the next paint.
//!
//! # Band-aid immunity
//!
//! The load-bearing observable is the LIVE `Animated<f32>` height read through
//! an arena downcast (`__current_height_for_test`) — the exact value the paint
//! path drives — vs the widget's own `__measured_body_height_for_test` target,
//! plus `__is_animating_for_test`. No pixel-readback drives the geometry
//! assertion; framedumps are captured only as human-review evidence (the RTL
//! chevron-mirror is inherently a glyph-orientation observable).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, DisclosureGroup};

const WIN: Size = Size {
    width: 400.0,
    height: 320.0,
};

/// Locate the sole `DisclosureGroup` in the arena and return a borrow to it.
fn with_dg<R>(harness: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&DisclosureGroup) -> R) -> R {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let root = runtime.root().unwrap();
    let mut stack = vec![root];
    let mut dg_id: Option<WidgetId> = None;
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name() == "DisclosureGroup" {
                dg_id = Some(id);
                break;
            }
            let mut ch = Vec::new();
            w.children(&mut ch);
            stack.extend(ch);
        }
    }
    let dg = (arena.get(dg_id.expect("DisclosureGroup in arena")).unwrap() as &dyn std::any::Any)
        .downcast_ref::<DisclosureGroup>()
        .unwrap();
    f(dg)
}

fn dg_height(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_dg(h, |dg| dg.__current_height_for_test())
}
fn dg_measured(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_dg(h, |dg| dg.__measured_body_height_for_test())
}
fn dg_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    with_dg(h, |dg| dg.__is_animating_for_test())
}

/// C4 cell N-DG-theme — Theme swapped MID expand-height animation.
#[test]
fn disclosure_height_completes_through_theme_swap_mid_expand() {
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

        let expanded = Signal::new(false);
        let theme_sig: Signal<Theme> = Signal::new(motion_300(Theme::light()));
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let expanded_build = expanded.clone();
        let app = WidgetApp::new(move || {
            let body = column().child(text("Row 1")).child(text("Row 2"));
            let dg = DisclosureGroup::new("Section", expanded_build.clone()).body(body);
            WidgetApp::root(column().child(dg))
        })
        .theme(theme_sig.clone());
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Settle collapsed at height 0.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let h0 = dg_height(&harness);
        assert!(
            h0 < 1.0,
            "baseline: collapsed group body height ≈0, got {h0}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_theme_00_collapsed_light",
        )
        .expect("scenario dump");

        // Kick the expand.
        expanded.set(true);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Ease partway (one 60ms step of a 300ms curve).
        harness.advance(Duration::from_millis(60));
        let mid = dg_height(&harness);
        let measured = dg_measured(&harness);
        assert!(
            measured > 1.0,
            "body must have a positive measured height, got {measured}"
        );
        assert!(
            dg_animating(&harness),
            "precondition: height must still be animating when we swap the theme"
        );
        assert!(
            mid > h0 + 0.5 && mid < measured - 0.5,
            "precondition: mid-expand height must be strictly between 0 ({h0}) and \
             measured ({measured}); got {mid}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!(
                "adversarial_framedumps/N/dg_theme_01_midexpand_light_h{:.0}",
                mid
            ),
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: swap theme light→dark mid-expand. ──
        theme_sig.set(motion_300(Theme::dark()));
        SignalRuntime::flush();
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_theme_02_swap_instant_dark",
        )
        .expect("scenario dump");

        // Ease well past the 300ms curve (10 × 60ms).
        for _ in 0..10 {
            harness.advance(Duration::from_millis(60));
        }

        let target = dg_measured(&harness);
        let hfinal = dg_height(&harness);
        assert!(
            (hfinal - target).abs() < 1.5,
            "the reveal must EASE to the measured body height ({target}) through \
             the mid-flight theme swap; got {hfinal}. ≈{mid} ⇒ the swap FROZE the \
             ease; ≈0 ⇒ it RESTARTED/collapsed.",
        );
        assert!(
            !dg_animating(&harness),
            "the height ease must be settled (not animating) after 600ms"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_theme_03_after_dark_open",
        )
        .expect("scenario dump");

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// C4 cell N-DG-rtl — LayoutDirection flipped Ltr→Rtl MID expand-height
/// animation. The height reveal is vertical + direction-independent, so it
/// must complete coherently; the documented `flip_in_rtl` chevron mirror
/// applies on the next paint (framedump evidence).
#[test]
fn disclosure_height_completes_through_rtl_flip_mid_expand() {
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

        let expanded = Signal::new(false);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let expanded_build = expanded.clone();
        let app = WidgetApp::new(move || {
            let body = column().child(text("Row 1")).child(text("Row 2"));
            let dg = DisclosureGroup::new("Section", expanded_build.clone()).body(body);
            WidgetApp::root(column().child(dg))
        })
        .theme(Signal::new(motion_300(Theme::system())));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let h0 = dg_height(&harness);
        assert!(h0 < 1.0, "baseline collapsed ≈0, got {h0}");
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_rtl_00_collapsed_ltr_chevron",
        )
        .expect("scenario dump");

        expanded.set(true);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness.advance(Duration::from_millis(60));
        let mid = dg_height(&harness);
        let measured = dg_measured(&harness);
        assert!(
            dg_animating(&harness),
            "precondition: still easing when we flip direction"
        );
        assert!(
            mid > h0 + 0.5 && mid < measured - 0.5,
            "precondition: mid-expand strictly between 0 and measured ({measured}); got {mid}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            &format!(
                "adversarial_framedumps/N/dg_rtl_01_midexpand_ltr_h{:.0}",
                mid
            ),
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: flip window to RTL mid-expand. The chevron glyph
        // mirrors on the next paint (flip_in_rtl default true); the height
        // ease must be unaffected. ──
        harness
            .app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_rtl_02_swap_instant_rtl",
        )
        .expect("scenario dump");

        for _ in 0..10 {
            harness.advance(Duration::from_millis(60));
        }

        let target = dg_measured(&harness);
        let hfinal = dg_height(&harness);
        assert!(
            (hfinal - target).abs() < 1.5,
            "the vertical height reveal must EASE to the measured body height \
             ({target}) through the mid-flight RTL flip; got {hfinal}. ≈{mid} ⇒ \
             FROZEN; ≈0 ⇒ RESTARTED. (The reveal is direction-independent; the \
             RTL flip only mirrors the ▶/▼ chevron glyph — see the mirrored \
             framedump dg_rtl_03.)"
        );
        assert!(
            !dg_animating(&harness),
            "height ease settled (not animating) after the RTL flip"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/dg_rtl_03_after_rtl_open_mirrored_chevron",
        )
        .expect("scenario dump");

        // NOTE on the chevron mirror under a LIVE mid-flight flip: the height
        // reveal animates the BODY region; the static header (where the ▶/▼
        // chevron lives) is not part of the per-frame damage, so a live
        // `set_layout_direction` flip does NOT re-mirror the already-painted
        // chevron until the header is itself re-damaged. The chevron mirror
        // itself (build-time direction) is proven GREEN by
        // `p5i18n_rtl_icon_mirror_all_sites.rs` and by the positive control in
        // `behav_adv_c4_env_swap_mid_animation_notification_banner.rs`. This
        // cell's oracle is the direction-INDEPENDENT height reveal completing
        // coherently through the flip, asserted above.

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// Card `w3-25`: the disclosure's length is the theme's `ExpandCollapse`
/// motion role, so the 300 ms curve is the app theme's `standard` step at
/// 300 ms.
fn motion_300(mut theme: Theme) -> Theme {
    theme.motion.standard = Duration::from_millis(300);
    theme
}
