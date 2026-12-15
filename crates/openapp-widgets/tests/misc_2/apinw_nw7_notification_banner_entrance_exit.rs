//! **API next-wave — card nw7: NotificationBanner entrance / exit animation.**
//!
//! # RE-PINNED (mid-exit pixel probe) — fixture race, not a behavior change
//!
//! `banner_exit_slides_out_then_goes_inert` used to read ONE pixel at
//! `ACCENT_PROBE = (280, 20)` — the RESTING band's vertical centre — after a
//! single `harness.advance(40ms)`, and require the Warning accent there.
//!
//! Two facts make that a host-load race rather than a property of the banner:
//!
//! 1. The exit COLLAPSES the band's painted height rather than translating it
//!    off-screen. Measured on this fixture: at slide fraction 0.70 the accent
//!    occupies rows `0..=27`; at 0.10 it occupies rows `0..=12`. A probe fixed
//!    at row 20 therefore reads the backdrop below fraction ≈0.35 — while the
//!    band is still plainly painting.
//! 2. The sampled fraction is not deterministic. `HeadlessHarness::advance`
//!    injects its explicit delta AND then calls `tick`, whose `about_to_wait`
//!    feeds the animation a WALL-CLOCK delta (clamped at ~67 ms). The real
//!    time that elapses between the `visible` flip and the probe leaks
//!    straight into the slide, so under load the sampled fraction fell from
//!    ~0.70 to ~0.09 — still inside the test's own `0.001 < f < 0.999`
//!    mid-flight precondition, which PASSED while the pixel assertion failed.
//!
//! Reproduced deterministically by injecting delay at the two fixture points,
//! and it fails IDENTICALLY with this file's production dependencies reverted
//! to the pre-`fix(animation)` parent — the same message, the same
//! `[245,245,247,255]` backdrop pixel. Pre-existing; unrelated to the
//! animation queue-and-arm (a probe confirmed this test queues ZERO
//! animations, so that code path never executes here) and to `ToastQueue`
//! (which this widget does not use at all).
//!
//! **Nothing was weakened.** The single fixed-row pixel is replaced by the
//! band's live painted EXTENT in that column, which pins the same invariant at
//! EVERY fraction plus one the pixel could not express: the band must still be
//! painting (it did not vanish on the flip) AND its extent must have COLLAPSED
//! below the resting extent (the slide moves pixels, not just a fraction). The
//! original fixed-row assertion is RETAINED, applied wherever the band is
//! still tall enough to cover row 20, so the extent check cannot mask a band
//! that paints the wrong rows.
//!
//! The shipped `NotificationBanner` (`notification_banner.rs`, §47) is a
//! self-managed `visible: Signal<bool>` show/hide gate. Card nw7 gives it an
//! entrance/exit slide mirroring the `Toast` slide-in lifecycle (`toast.rs`
//! `ActiveToast`): showing/hiding plays a ~250ms EaseOut slide (the band drops
//! DOWN into its layout slot on show, slides back UP off the top edge on hide).
//!
//! This file (a NEW `apinw_` witness — the existing
//! `behav_adv_c4_env_swap_mid_animation_notification_banner.rs` degenerate C5
//! cell is left untouched per the card) pins the TARGET behavior through the
//! public HeadlessHarness + real Skia framebuffer pixels, with the
//! __test-support slide accessors (`slide_fraction_for_test` /
//! `slide_animating_for_test`, the `Switch::slide_animating_for_test` /
//! `ToastQueue::slide_in_value` sibling idiom) used only for preconditions and
//! terminal-state pins. Nothing here asserts an internal flag the fix invented.
//!
//! # Cells
//!
//!  * `banner_entrance_slides_in_and_settles` — a genuine hidden→shown flip
//!    KICKS the slide (animating), it stays mid-flight after a short advance,
//!    SETTLES before the cap (not frozen/restarted), and the accent band ends
//!    up painted at its resting slot (pixel truth). Off-slot at kick-time vs
//!    accent-present at rest is the band-aid-immune "the band actually slid
//!    into place" proof.
//!
//!  * `banner_exit_slides_out_then_goes_inert` — a shown→hidden flip KICKS the
//!    slide, the banner KEEPS PAINTING while it slides out (the band is still
//!    on screen mid-exit), the AT node is suppressed IMMEDIATELY on the logical
//!    hide, and once settled the band is gone (zero accent pixel) — the exit
//!    animation is visible, not an instant vanish.
//!
//!  * `banner_first_paint_snaps_no_entrance_flourish` — POSITIVE CONTROL for
//!    regression-safety: a banner constructed already-visible SNAPS to rest on
//!    the first paint (no entrance animation, `slide_animating == false`,
//!    fraction `== 1.0`, accent painted) so the resting render is
//!    byte-identical to the pre-animation widget — this is why the existing
//!    behav_p64 / cov_p64 / harden_p64 / C4 pixel witnesses stay green.
//!
//!  * `banner_rapid_retoggle_ending_shown_no_panic_leak` and
//!    `banner_rapid_retoggle_ending_hidden_no_panic_leak` — the REQUIRED
//!    rapid-retoggle arms: `visible` toggled rapidly MID-slide must (a) not
//!    panic, (b) not leak (`signal_count` stays FLAT — the single slide
//!    `Animated<f32>` is reused across every toggle, minted once), and (c) end
//!    in the CORRECT terminal state matching the final `visible` value (fully
//!    shown at rest, or fully hidden + inert), settling before the cap.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, notification_banner, spacer, NotificationBanner, Severity};

// Wide, short window: the banner occupies the top band; a spacer pushes the
// themed backdrop below so a top-left probe reads either the accent band or the
// clear backdrop depending on where the slide has carried the band.
const WIN: Size = Size {
    width: 360.0,
    height: 200.0,
};

/// the `warning` role (#FF9F0A) = Color::rgb(0xFF, 0x9F, 0x0A) = (255, 159, 10) — the
/// `Severity::Warning` accent the banner fills its band with.
fn is_warning_accent(p: [u8; 4]) -> bool {
    p[0] > 230 && (120..=200).contains(&p[1]) && p[2] < 70
}

/// A probe in the accent-only region — right of the message text (which ends
/// well before x=280 for this short message) and left of the trailing dismiss X
/// (whose square starts at x=324 for a 360px band) — at the vertical center of
/// the RESTING band. Reads the Warning accent when the band is parked in its
/// slot, and the backdrop when the slide has carried it off the top edge. Kept
/// clear of glyphs so the read is pure band fill at every slide offset the
/// tests probe.
const ACCENT_PROBE: (f32, f32) = (280.0, 20.0);

/// Number of rows in the `ACCENT_PROBE` COLUMN that currently paint the
/// Warning accent — i.e. the band's live visible height at that column.
///
/// **Why the exit test needs this and not a fixed-`y` pixel.** The exit does
/// not translate the band off the top edge; it COLLAPSES it (measured on this
/// fixture: at slide fraction 0.70 the accent occupies `y = 0..=27`, at 0.10
/// it occupies `y = 0..=12`). So a probe pinned at the RESTING band's centre
/// (`y = 20`) reads the accent only while the band is still taller than 20px
/// — roughly `fraction ≳ 0.35` — even though the band is unmistakably still
/// painting below that. The mid-exit sample's fraction is host-load-dependent
/// (`HeadlessHarness::advance` injects its explicit delta AND `tick` feeds
/// `about_to_wait` a wall-clock delta clamped at ~67 ms, so the elapsed real
/// time between the hide and the probe leaks straight into the slide): under
/// load the sampled fraction drops from ~0.70 to ~0.09, at which point the
/// band is 13px tall and a `y = 20` probe reads the backdrop. That is a
/// FIXTURE defect, not a banner defect — reproduced deterministically at both
/// this commit and its parent by injecting delay at the two fixture points.
///
/// Measuring the extent pins the same invariant at EVERY fraction, and pins
/// strictly more than the single pixel did: the band must still be painting
/// (it did not vanish on the `visible` flip) AND it must have visibly
/// collapsed (the slide is actually moving pixels, not just a fraction).
fn accent_extent(harness: &mut HeadlessHarness<WidgetApp>) -> u32 {
    (0..WIN.height as u32)
        .filter(|y| is_warning_accent(harness.pixel_at_logical(ACCENT_PROBE.0, *y as f32)))
        .count() as u32
}

/// Locate the live `NotificationBanner` in the MAIN window arena (the
/// `switch_slide_animating` arena-walk idiom) and return
/// `(slide_fraction, slide_animating, has_ax_node)` read straight off the
/// production widget.
fn banner_state(harness: &HeadlessHarness<WidgetApp>) -> (f32, bool, bool) {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let root = runtime.root().unwrap();
    let mut stack = vec![root];
    let mut banner_id: Option<WidgetId> = None;
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name() == "NotificationBanner" {
                banner_id = Some(id);
                break;
            }
            let mut ch = Vec::new();
            w.children(&mut ch);
            stack.extend(ch);
        }
    }
    let b = (arena
        .get(banner_id.expect("NotificationBanner in arena"))
        .unwrap() as &dyn std::any::Any)
        .downcast_ref::<NotificationBanner>()
        .unwrap();
    (
        b.slide_fraction_for_test(),
        b.slide_animating_for_test(),
        b.accessibility().is_some(),
    )
}

/// Build `column(banner, spacer)` bound to `visible`, on the light theme, in a
/// fresh harness warmed to first paint.
fn harness_with_banner(visible: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || {
        let banner = notification_banner("You have unsaved changes.")
            .level(Severity::Warning)
            .visible(visible)
            .dismissible(true);
        WidgetApp::root(column().child(banner).child(spacer()))
    })
    .theme(Signal::new(Theme::light()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 1 — ENTRANCE: hidden→shown slides in and settles.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn banner_entrance_slides_in_and_settles() {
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

        // Start HIDDEN so the first paint snaps to the off-slot resting frame
        // (no entrance on initial mount), giving us a clean before/after.
        let visible = Signal::new(false);
        let mut harness = harness_with_banner(visible.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac0, anim0, ax0) = banner_state(&harness);
        assert!(
            frac0 <= 0.001 && !anim0,
            "setup: a banner built hidden must snap to slide 0.0 and NOT animate \
             on first paint; got fraction={frac0}, animating={anim0}"
        );
        assert!(!ax0, "setup: a hidden banner suppresses its AX node");
        let px_hidden = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        assert!(
            !is_warning_accent(px_hidden),
            "setup: with the band off-slot (hidden) the accent probe must read \
             the backdrop, not the Warning accent; got {px_hidden:?}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/nw7/entrance_00_hidden",
        )
        .expect("scenario dump");

        // ── SHOW: flip visible false→true → the entrance slide KICKS. ──
        visible.set(true);
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let (_, anim_kick, _) = banner_state(&harness);
        assert!(
            anim_kick,
            "the hidden→shown flip MUST kick the entrance slide (Animated \
             running); it did not — the banner either snapped (reduce-motion \
             leaked) or never detected the transition"
        );

        // A short advance leaves it MID-flight (250ms slide, advance 60ms).
        harness.advance(Duration::from_millis(60));
        let (frac_mid, anim_mid, _) = banner_state(&harness);
        assert!(
            anim_mid && frac_mid > 0.001 && frac_mid < 0.999,
            "precondition: the slide must be strictly mid-flight after 60ms of a \
             250ms entrance; got fraction={frac_mid}, animating={anim_mid}"
        );
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/nw7/entrance_01_midslide",
        )
        .expect("scenario dump");

        // ── SETTLE: must reach rest BEFORE the cap (proves not frozen). ──
        let steps = harness.settle(Duration::from_millis(16), 64);
        assert!(
            steps < 64,
            "the entrance slide must SETTLE before the 64-step cap; it ran the \
             full {steps} steps ⇒ the slide FROZE / never reached its target"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac_rest, anim_rest, ax_rest) = banner_state(&harness);
        assert!(
            (frac_rest - 1.0).abs() < 0.01 && !anim_rest,
            "terminal: the entrance must settle at slide 1.0 (resting), not \
             animating; got fraction={frac_rest}, animating={anim_rest}"
        );
        assert!(ax_rest, "a shown banner publishes its AX node");
        let px_rest = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/nw7/entrance_02_settled",
        )
        .expect("scenario dump");
        assert!(
            is_warning_accent(px_rest),
            "terminal (pixel truth): after the entrance settles the band must be \
             parked in its slot painting the Warning accent at {ACCENT_PROBE:?}; \
             got {px_rest:?}. A frozen/off-slot band would miss this."
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 2 — EXIT: shown→hidden slides out (keeps painting) then goes inert.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn banner_exit_slides_out_then_goes_inert() {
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

        let visible = Signal::new(true);
        let mut harness = harness_with_banner(visible.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac0, anim0, ax0) = banner_state(&harness);
        assert!(
            (frac0 - 1.0).abs() < 0.001 && !anim0 && ax0,
            "setup: a banner built visible snaps to rest (1.0), not animating, \
             with an AX node; got fraction={frac0}, animating={anim0}, ax={ax0}"
        );
        let px_rest = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        assert!(
            is_warning_accent(px_rest),
            "setup: the resting band must paint the Warning accent; got {px_rest:?}"
        );
        // The RESTING visible height of the band at the probe column — the
        // baseline the mid-exit collapse is measured against.
        let extent_rest = accent_extent(&mut harness);
        assert!(
            extent_rest > 20,
            "setup: the resting band must be taller than the {}px probe row so the \
             mid-exit collapse below is measurable; got {extent_rest}px",
            ACCENT_PROBE.1
        );
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/nw7/exit_00_shown")
            .expect("scenario dump");

        // ── HIDE: flip visible true→false → the exit slide KICKS. ──
        visible.set(false);
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let (_, anim_kick, ax_after_hide) = banner_state(&harness);
        assert!(
            anim_kick,
            "the shown→hidden flip MUST kick the exit slide; it did not"
        );
        // The AT node is suppressed IMMEDIATELY on the logical hide (keyed to
        // the visible bit, not the still-running slide) — the banner is
        // dismissed for assistive tech even while it visually slides out.
        assert!(
            !ax_after_hide,
            "the AT node must be suppressed as soon as visible flips false, even \
             while the exit slide is still running"
        );

        // Mid-exit the banner MUST STILL BE PAINTING its band (the slide-out is
        // visible, not an instant vanish): the accent is still on screen.
        harness.advance(Duration::from_millis(40));
        let (frac_mid, anim_mid, _) = banner_state(&harness);
        assert!(
            anim_mid && frac_mid > 0.001 && frac_mid < 0.999,
            "precondition: the exit slide must be mid-flight after 40ms; got \
             fraction={frac_mid}, animating={anim_mid}"
        );
        let extent_mid = accent_extent(&mut harness);
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/nw7/exit_01_midslide")
            .expect("scenario dump");
        assert!(
            extent_mid > 0,
            "mid-exit (pixel truth): the banner must KEEP PAINTING its band while \
             it slides out — the Warning accent must still be on screen somewhere in \
             the {}px probe column at fraction {frac_mid}; got 0 accent rows. If the \
             banner vanished the instant visible flipped false, the whole column reads \
             the backdrop (RED).",
            ACCENT_PROBE.0
        );
        assert!(
            extent_mid < extent_rest,
            "mid-exit (pixel truth): the exit must actually COLLAPSE the band's \
             painted extent, not merely move the slide fraction — at fraction \
             {frac_mid} the accent still occupies {extent_mid} rows, the same as the \
             resting {extent_rest}. A slide whose fraction ticks while the pixels \
             stay parked reads identical here (RED)."
        );
        // Where the band is still tall enough to cover the resting-centre probe
        // row, the ORIGINAL fixed-`y` pixel assertion must also hold — kept so
        // the hardened extent check can never mask a band that paints the wrong
        // rows.
        if extent_mid > ACCENT_PROBE.1 as u32 {
            let px_mid = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
            assert!(
                is_warning_accent(px_mid),
                "mid-exit (pixel truth): with {extent_mid} accent rows the band still \
                 covers the resting-centre probe {ACCENT_PROBE:?}, so it must paint the \
                 Warning accent there; got {px_mid:?}"
            );
        }

        // ── SETTLE: the exit slide finishes and the banner goes fully inert. ──
        let steps = harness.settle(Duration::from_millis(16), 64);
        assert!(
            steps < 64,
            "the exit slide must SETTLE before the cap; ran the full {steps} \
             steps ⇒ frozen"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac_end, anim_end, ax_end) = banner_state(&harness);
        assert!(
            frac_end <= 0.01 && !anim_end && !ax_end,
            "terminal: the exit must settle at slide 0.0, not animating, AX \
             suppressed; got fraction={frac_end}, animating={anim_end}, ax={ax_end}"
        );
        let px_end = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/nw7/exit_02_gone")
            .expect("scenario dump");
        assert!(
            !is_warning_accent(px_end),
            "terminal (pixel truth): once the exit settles the band is gone — the \
             accent probe reads the backdrop; got {px_end:?}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 3 — POSITIVE CONTROL: initial-mount visible snaps (no flourish).
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn banner_first_paint_snaps_no_entrance_flourish() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        // Even with reduce-motion OFF (animations enabled) the FIRST paint of an
        // already-visible banner must NOT play an entrance — it snaps to rest.
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let visible = Signal::new(true);
        let mut harness = harness_with_banner(visible);
        // Exactly one frame — no advance() — so nothing could have "ticked" an
        // animation into completion; the resting frame must come from the snap.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac, anim, ax) = banner_state(&harness);
        assert!(
            (frac - 1.0).abs() < 0.001,
            "an already-visible banner must SNAP to slide 1.0 on first paint (no \
             entrance flourish on initial mount); got fraction={frac}"
        );
        assert!(
            !anim,
            "the initial-mount snap must NOT leave an animation running; \
             animating={anim} ⇒ an entrance was (wrongly) played on mount, which \
             would shift the resting pixels the existing behav_p64/C4 witnesses pin"
        );
        assert!(ax, "a shown banner publishes its AX node");
        let px = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/nw7/snap_00_rest")
            .expect("scenario dump");
        assert!(
            is_warning_accent(px),
            "the snapped resting band must paint the Warning accent at \
             {ACCENT_PROBE:?}; got {px:?}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 4a — RAPID RE-TOGGLE ending SHOWN: no panic, no leak, correct terminal.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn banner_rapid_retoggle_ending_shown_no_panic_leak() {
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

        let visible = Signal::new(false);
        let mut harness = harness_with_banner(visible.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // WARM-UP to steady state (mint any first-time lazy signals — prefs,
        // theme, the slide cell itself) so the leak baseline is the true steady
        // state, exactly like the toast soak.
        visible.set(true);
        SignalRuntime::flush();
        harness.settle(Duration::from_millis(16), 64);
        visible.set(false);
        SignalRuntime::flush();
        harness.settle(Duration::from_millis(16), 64);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let baseline = SignalRuntime::signal_count();

        // ── RAPID RE-TOGGLE: flip visible every ~8ms, deep inside the 250ms
        //    slide, so each flip REVERSES the slide mid-flight. A paint runs
        //    between flips (advance → tick) so every transition is observed.
        for _ in 0..10 {
            visible.set(true);
            SignalRuntime::flush();
            harness.advance(Duration::from_millis(8));
            visible.set(false);
            SignalRuntime::flush();
            harness.advance(Duration::from_millis(8));
        }
        // End SHOWN.
        visible.set(true);
        SignalRuntime::flush();

        let steps = harness.settle(Duration::from_millis(16), 96);
        assert!(
            steps < 96,
            "after the rapid re-toggle storm the slide must still SETTLE before \
             the cap; ran the full {steps} steps ⇒ a toggle left it wedged"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // (a) no panic — reaching here proves it.
        // (c) correct terminal state: fully shown at rest.
        let (frac, anim, ax) = banner_state(&harness);
        assert!(
            (frac - 1.0).abs() < 0.01 && !anim && ax,
            "terminal (ending SHOWN): must settle at slide 1.0, not animating, \
             with an AX node; got fraction={frac}, animating={anim}, ax={ax}"
        );
        let px = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/nw7/retoggle_shown_terminal",
        )
        .expect("scenario dump");
        assert!(
            is_warning_accent(px),
            "terminal (ending SHOWN, pixel truth): the band must be parked \
             painting the Warning accent at {ACCENT_PROBE:?}; got {px:?}"
        );

        // (b) no leak: the single slide Animated is minted ONCE and reused by
        // every animate_to, so signal_count is FLAT across the toggle storm.
        let after = SignalRuntime::signal_count();
        const SLACK: usize = 2;
        eprintln!(
            "REPORT nw7 rapid-retoggle(shown): 21 toggles. signal cells \
             {baseline} -> {after} (Δ={}, must be FLAT — one reused slide cell).",
            after.saturating_sub(baseline)
        );
        assert!(
            after <= baseline + SLACK,
            "LEAK GATE: rapid re-toggling must NOT mint a new slide Animated per \
             flip — signal_count must stay bounded to baseline (+{SLACK}); grew \
             {baseline} -> {after} (Δ={}). A Δ ≈ +toggles means ensure_slide is \
             re-minting instead of reusing the single widget-owned slide.",
            after.saturating_sub(baseline)
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
//  Cell 4b — RAPID RE-TOGGLE ending HIDDEN: no panic, no leak, inert terminal.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn banner_rapid_retoggle_ending_hidden_no_panic_leak() {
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

        let visible = Signal::new(false);
        let mut harness = harness_with_banner(visible.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Warm-up to steady state.
        visible.set(true);
        SignalRuntime::flush();
        harness.settle(Duration::from_millis(16), 64);
        visible.set(false);
        SignalRuntime::flush();
        harness.settle(Duration::from_millis(16), 64);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let baseline = SignalRuntime::signal_count();

        for _ in 0..10 {
            visible.set(false);
            SignalRuntime::flush();
            harness.advance(Duration::from_millis(8));
            visible.set(true);
            SignalRuntime::flush();
            harness.advance(Duration::from_millis(8));
        }
        // End HIDDEN.
        visible.set(false);
        SignalRuntime::flush();

        let steps = harness.settle(Duration::from_millis(16), 96);
        assert!(
            steps < 96,
            "after the rapid re-toggle storm the exit slide must SETTLE before \
             the cap; ran the full {steps} steps ⇒ wedged"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (frac, anim, ax) = banner_state(&harness);
        assert!(
            frac <= 0.01 && !anim && !ax,
            "terminal (ending HIDDEN): must settle at slide 0.0, not animating, \
             AX suppressed; got fraction={frac}, animating={anim}, ax={ax}"
        );
        let px = harness.pixel_at_logical(ACCENT_PROBE.0, ACCENT_PROBE.1);
        openapp_widgets_testkit::dump(
            &mut harness,
            "adversarial_framedumps/nw7/retoggle_hidden_terminal",
        )
        .expect("scenario dump");
        assert!(
            !is_warning_accent(px),
            "terminal (ending HIDDEN, pixel truth): the band is gone — the accent \
             probe reads the backdrop; got {px:?}"
        );

        let after = SignalRuntime::signal_count();
        const SLACK: usize = 2;
        eprintln!(
            "REPORT nw7 rapid-retoggle(hidden): 21 toggles. signal cells \
             {baseline} -> {after} (Δ={}, must be FLAT).",
            after.saturating_sub(baseline)
        );
        assert!(
            after <= baseline + SLACK,
            "LEAK GATE: rapid re-toggling must NOT mint a new slide per flip — \
             signal_count must stay bounded to baseline (+{SLACK}); grew \
             {baseline} -> {after} (Δ={}).",
            after.saturating_sub(baseline)
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}
