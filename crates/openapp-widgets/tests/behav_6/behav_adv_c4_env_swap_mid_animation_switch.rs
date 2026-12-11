//! **Adversarial conformance — Card N (C4): env swap MID-animation.**
//! Switch — Theme swap AND live RTL flip mid thumb-slide (spring).
//!
//! Condition class C4: launch the thumb-slide spring (a REAL pointer click,
//! `Switch::activate` → `spring(..).animate_to(1.0)` — WIDGETS.md §7,
//! `switch.rs`), then MID-FLIGHT either (a) swap the `Signal<Theme>`
//! light→dark, or (b) flip the window `LayoutDirection` Ltr→Rtl, then advance
//! the spring clock to rest.
//!
//! # Oracle
//!
//! §7 documents a macOS-style toggle; the thumb-slide spring is an
//! implementation detail (`switch.rs` rustdoc) with NO documented
//! theme/direction coupling and NO documented RTL mirroring at all (the paint
//! body reads neither `ctx.direction`). So the two arms assert the most
//! defensible coherent invariant (NO_SPEC → doctrine proposal):
//!
//!  * The bound `value` must settle at `true`, the spring must SETTLE (not
//!    freeze mid-travel), and the ON track must paint the NEW theme's accent —
//!    the thumb reaches the ON side. A mid-flight env swap must neither orphan
//!    the spring (freeze) nor collapse it.
//!  * The Switch is direction-INDEPENDENT: an RTL flip mid-slide does not
//!    mirror the thumb (off=left / on=right regardless), matching native macOS
//!    switch behavior; the slide completes identically. (DOCTRINE PROPOSAL: §7
//!    should state the thumb travel is direction-independent.)
//!
//! # Band-aid immunity
//!
//! The spring is driven through the REAL event-dispatch path
//! (`HeadlessHarness::click` → `Runtime::dispatch_event`, which installs the
//! `with_animation_scope` the spring registers against — driving it via
//! `activate_for_test` OUTSIDE that scope would ORPHAN the spring and
//! manufacture a false freeze). Observables: the retained `value` `Signal`
//! (`peek`), the LIVE spring `is_animating` read through an arena downcast
//! (`slide_animating_for_test`), and real Skia framebuffer pixels — the window
//! backdrop corner (theme-clear color, `Runtime::clear_color`) proving the
//! theme swap reached paint, and the ON-track accent band proving the thumb
//! reached ON under the new theme. Framedumps captured as human evidence.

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
use openapp_widgets::Switch;

// Small window so the switch track (top-left, ~28px wide) fills a large,
// probe-able fraction, and a far corner reads the pure window backdrop clear.
const WIN: Size = Size {
    width: 90.0,
    height: 44.0,
};

fn switch_slide_animating(harness: &HeadlessHarness<WidgetApp>) -> bool {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let root = runtime.root().unwrap();
    let mut stack = vec![root];
    let mut sw_id: Option<WidgetId> = None;
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name() == "Switch" {
                sw_id = Some(id);
                break;
            }
            let mut ch = Vec::new();
            w.children(&mut ch);
            stack.extend(ch);
        }
    }
    let sw = (arena.get(sw_id.expect("Switch in arena")).unwrap() as &dyn std::any::Any)
        .downcast_ref::<Switch>()
        .unwrap();
    sw.slide_animating_for_test()
}

/// Scan a vertical column of logical pixels; return whether any of them carries
/// the given theme's ACCENT role (`Theme::primary`) within a tolerance wide
/// enough for anti-aliasing but far too narrow to admit the window backdrop,
/// the OFF-track surface, or a mid-slide grey mix.
///
/// The ON track paints the cascaded accent, NOT the cascaded foreground — a
/// switch lit with the foreground is a pure black pill on a light theme and a
/// pure white one on a dark theme, which is why the lit state moved onto the
/// accent role. So "did the thumb reach ON" is a question about the ACCENT
/// hue, not about brightness.
fn column_has_accent(
    harness: &mut HeadlessHarness<WidgetApp>,
    x: f32,
    y0: f32,
    y1: f32,
    accent: openapp_paint::Color,
) -> bool {
    let near = |p: u8, q: u8| (p as i32 - q as i32).abs() <= 40;
    let mut y = y0;
    while y <= y1 {
        let p = harness.pixel_at_logical(x, y);
        if near(p[0], accent.r()) && near(p[1], accent.g()) && near(p[2], accent.b()) {
            return true;
        }
        y += 1.0;
    }
    false
}

/// Scan a vertical column of logical pixels; return whether any is "near white"
/// (all channels above `thresh`). Used for the light-theme ON thumb, which
/// paints the accent's paired ink (`on_accent` = white).
fn column_has_bright(
    harness: &mut HeadlessHarness<WidgetApp>,
    x: f32,
    y0: f32,
    y1: f32,
    thresh: u8,
) -> bool {
    let mut y = y0;
    while y <= y1 {
        let p = harness.pixel_at_logical(x, y);
        if p[0] >= thresh && p[1] >= thresh && p[2] >= thresh {
            return true;
        }
        y += 1.0;
    }
    false
}

/// C4 cell N-SW-theme — Theme swapped MID thumb-slide.
#[test]
fn switch_thumb_completes_through_theme_swap_mid_slide() {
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

        let value = Signal::new(false);
        let theme_sig: Signal<Theme> = Signal::new(Theme::light());
        let sw = Switch::new(value.clone());
        let app = WidgetApp::new_once(move || WidgetApp::root(sw)).theme(theme_sig.clone());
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
        assert!(!value.peek(), "baseline OFF");
        // Backdrop corner reads the light theme clear (NEUTRAL_BACKDROP_LIGHT ≈ 245).
        let corner_before = harness.pixel_at_logical(WIN.width - 3.0, WIN.height - 3.0);
        assert!(
            corner_before[0] > 200 && corner_before[1] > 200 && corner_before[2] > 200,
            "setup: light-theme window backdrop corner must be bright; got {corner_before:?}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_theme_00_off_light",
        )
        .expect("scenario dump");

        // Toggle ON through the real pointer path — mints the spring in the
        // dispatch animation scope.
        let root_id = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .root()
            .unwrap();
        harness.click(root_id);
        assert!(value.peek(), "click must flip the bound value ON");
        assert!(
            switch_slide_animating(&harness),
            "precondition: the thumb spring must be animating right after the toggle"
        );
        // Nudge mid-flight.
        harness.advance(Duration::from_millis(16));
        assert!(
            switch_slide_animating(&harness),
            "precondition: spring still animating when we swap the theme"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_theme_01_midslide_light",
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: swap theme light→dark mid-slide. ──
        theme_sig.set(Theme::dark());
        SignalRuntime::flush();
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_theme_02_swap_instant_dark",
        )
        .expect("scenario dump");

        // Settle the spring; must reach Idle before the cap (else it FROZE).
        let steps = harness.settle(Duration::from_millis(16), 96);
        assert!(
            steps < 96,
            "the thumb spring must SETTLE before the 96-step cap despite the \
             mid-flight theme swap; ran the full {steps} steps ⇒ the swap \
             FROZE/orphaned the spring"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── Post-conditions ──
        assert!(value.peek(), "bound value stays ON after the swap+settle");
        assert!(
            !switch_slide_animating(&harness),
            "the spring must be settled (not animating) after the cap-free settle"
        );

        // Theme reached paint: backdrop corner flipped to the dark clear
        // (NEUTRAL_BACKDROP_DARK ≈ 0x1E ≈ 30).
        let corner_after = harness.pixel_at_logical(WIN.width - 3.0, WIN.height - 3.0);
        assert!(
            corner_after[0] < 70 && corner_after[1] < 70 && corner_after[2] < 70,
            "the light→dark theme swap MUST reach the window clear: backdrop \
             corner should be dark (≈30) after the swap; got {corner_after:?}. A \
             still-bright corner ⇒ the theme swap never reached the paint pipeline."
        );

        // Thumb reached ON under the new theme: the ON track paints the DARK
        // theme's accent role (`Theme::dark().primary`, system blue). The thumb
        // sits at the RIGHT when ON, so the LEFT third of the track band is
        // pure accent — scan a left column for it against the dark backdrop.
        let dark_accent = Theme::dark().primary;
        let has_white_track =
            column_has_accent(&mut harness, 9.0, 8.0, WIN.height - 8.0, dark_accent);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_theme_03_after_dark_on",
        )
        .expect("scenario dump");
        assert!(
            has_white_track,
            "after the swap+settle the ON track must paint the dark-theme accent \
             ({dark_accent:?}) — proving the thumb reached ON under the NEW \
             theme; no accent pixel found in the left track column. A frozen mid-slide \
             (track a gray mix) or a collapsed slide (OFF surface) would miss this."
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// C4 cell N-SW-rtl — LayoutDirection flipped Ltr→Rtl MID thumb-slide.
///
/// VERDICT: NO_SPEC (characterization). The Switch reads no direction; the
/// thumb travel is direction-independent (off=left/on=right), matching native
/// macOS. The slide completes to ON coherently through the flip.
#[test]
fn switch_thumb_completes_through_rtl_flip_mid_slide() {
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

        let value = Signal::new(false);
        let sw = Switch::new(value.clone());
        let app = WidgetApp::new_once(move || WidgetApp::root(sw));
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
        assert!(!value.peek(), "baseline OFF");
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/N/sw_rtl_00_off_ltr")
            .expect("scenario dump");

        let root_id = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .root()
            .unwrap();
        harness.click(root_id);
        assert!(value.peek(), "click flips value ON");
        assert!(
            switch_slide_animating(&harness),
            "spring animating post-toggle"
        );
        harness.advance(Duration::from_millis(16));
        assert!(
            switch_slide_animating(&harness),
            "precondition: spring still animating when we flip direction"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_rtl_01_midslide_ltr",
        )
        .expect("scenario dump");

        // ── C4 ADVERSITY: flip window to RTL mid-slide. ──
        harness
            .app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_rtl_02_swap_instant_rtl",
        )
        .expect("scenario dump");

        let steps = harness.settle(Duration::from_millis(16), 96);
        assert!(
            steps < 96,
            "the spring must SETTLE before the cap despite the mid-flight RTL \
             flip; ran the full {steps} steps ⇒ the flip froze/orphaned it"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(value.peek(), "value stays ON after the RTL flip");
        assert!(
            !switch_slide_animating(&harness),
            "spring settled (not animating) after the RTL flip"
        );

        // Direction-independent: the thumb reached the RIGHT (ON) side — the
        // track's LEFT third is the accent (default-theme foreground, dark), and
        // the RIGHT third holds the light thumb circle. Assert a bright thumb
        // pixel exists on the RIGHT third (thumb at ON), confirming the slide
        // completed to the LTR on-position — NOT mirrored to the left.
        let right_thumb_bright = column_has_bright(&mut harness, 24.0, 8.0, WIN.height - 8.0, 200);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/N/sw_rtl_03_after_rtl_on",
        )
        .expect("scenario dump");
        assert!(
            right_thumb_bright,
            "NO_SPEC characterization: the Switch is direction-independent — after \
             an RTL flip mid-slide the thumb still lands on the RIGHT (ON) side, so \
             a bright thumb pixel must appear in the right track third; none found. \
             (A mirrored control would move the thumb LEFT — which this widget, by \
             design, does not do.)"
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}
