//! **Adversarial-conformance card O — C5 rapid re-toggle FASTER than the
//! animation settles.** (Switch / SegmentedControl / DisclosureGroup /
//! NotificationBanner.)
//!
//! # The adversarial axis (C5)
//!
//! Each of these controls answers a user gesture with a *time-extended*
//! visual: the Switch springs its thumb across the track, SegmentedControl
//! slides its selected-segment indicator over ~150 ms (WIDGETS.md §2593),
//! DisclosureGroup eases its body height over `animation_duration` (default
//! 200 ms, WIDGETS.md §2884). The adversary drives the *next* gesture BEFORE
//! that animation has settled — repeatedly, faster than the spring/slide can
//! converge — and asks: does the control converge to the FINAL requested
//! state, or does it strand the visual on a stale side ("stuck-on-stale")?
//!
//! This is the sprung-control analogue of the pinned CrossFade mid-fade
//! re-key witness (`prove_03_crossfade_midfade_key_drop.rs`): a swap that
//! lands mid-animation must re-target, never freeze.
//!
//! # Oracle (documented behavior = the post-condition, NOT no-crash)
//!
//! The value channel of every one of these widgets is a `Signal` written
//! last-write-wins on each activation, so `state.peek()` MUST equal the last
//! requested value the instant it is written (no lost update). The *visual*
//! is driven by an `Animated<T>` (spring / `Animated<Rect>` / `Animated<f32>`)
//! whose target is retargeted on each activation; the documented settled
//! post-condition is:
//!   - **Switch** (WIDGETS.md §7): the thumb rests on the ON side (centroid
//!     right of track mid) iff `value==true`, else the OFF side.
//!   - **SegmentedControl** (§2593): the indicator rect equals the *selected*
//!     segment's measured bounds.
//!   - **DisclosureGroup** (§2884): the animated body height equals the
//!     measured intrinsic height when expanded, else `0`.
//! After the animation settles (`is_animating()==false`) these MUST hold for
//! the FINAL requested state regardless of how many un-settled reversals
//! preceded it. If a widget strands the visual on the wrong side, or never
//! settles (`is_animating()` stuck `true` past a generous cap), that is
//! RED_CODE.
//!
//! **NotificationBanner** carries NO animation at all (WIDGETS.md §3217 — it
//! "sits inline in the content flow", explicitly contrasted with the Toast
//! that "slides in from edge"; the source has zero `Animated`/spring/slide
//! state). The C5 axis is therefore degenerate for it: there is no animation
//! to be "faster than". The documented behavior is an instantaneous
//! `Signal<bool>` visibility gate read at the top of `paint`. This file pins
//! the most defensible coherent behavior (NO_SPEC → doctrine proposal):
//! rapid `visible` toggles converge to the FINAL requested visibility in the
//! painted frame, last-write-wins, with no stranded intermediate — true by
//! construction because there is no animation state to strand.
//!
//! # Band-aid-immune observables (never no-crash alone)
//!
//! - Switch: `Switch::slide_animating_for_test()` (real spring `is_animating`)
//!   + the painted thumb centroid vs track mid pulled from a `MockPainter`
//!   op-stream (the SAME geometry witness `switch_behavior.rs` uses). Reading
//!   the LIVE arena instance, so the settled thumb geometry reflects the real
//!   converged spring value, not a fresh widget.
//! - SegmentedControl: `indicator_rect_for_test()` — the real `Animated<Rect>`
//!   value — must land on the endpoint rect the control itself produces for
//!   the final segment (endpoints captured from the live control, never
//!   hard-coded), and `indicator_is_animating()==false`.
//! - DisclosureGroup: `__current_height_for_test()` (the real `Animated<f32>`
//!   value) must equal the measured body height / 0, `__is_animating_for_test`
//!   false.
//! - NotificationBanner: the read-back framebuffer must match the settled
//!   reference frame for the final visibility (and differ from the other).
//!
//! Everything is driven through the REAL production pipeline: a live
//! `HeadlessHarness<WidgetApp>` (real dispatch installs the animation scope;
//! `advance()` ticks `Runtime::advance_animations`), real header/track click
//! dispatch, and — for SegmentedControl whose indicator retargets in `paint`
//! — the caller-owned `selected` signal written last-write-wins with a real
//! paint frame between each write.
//!
//! Framedumps (owner-mandated for visual cards) land under
//! `scratchpad/adversarial_framedumps/O/` at before / mid-churn / settled.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{
    column, notification_banner, segmented_control, spacer, switch, text, DisclosureGroup,
    SegmentedControl, Switch,
};

// ── framedump plumbing ────────────────────────────────────────────────────

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(
        h,
        &format!("adversarial_framedumps/O/{}", name.trim_end_matches(".png")),
    )
    .expect("scenario dump");
}

// ── click dispatch (real three-phase pointer through the harness) ─────────

// A generous window: the widget sits at the top-left, empty space below.
const WIN: Size = Size {
    width: 260.0,
    height: 140.0,
};

// ══════════════════════════════════════════════════════════════════════════
// Switch — spring re-toggled faster than it settles
// ══════════════════════════════════════════════════════════════════════════

/// Track mid-x + thumb centroid-x from a `MockPainter` op-stream — the exact
/// geometry witness `switch_behavior.rs::track_mid_and_thumb_centroid` uses.
/// The track is the widest fill; the thumb is the (only) square-ish fill.
fn track_mid_and_thumb_centroid(mock: &common::MockPainter) -> Option<(f32, f32)> {
    let fills: Vec<Rect> = mock.calls.iter().filter_map(|c| c.rect()).collect();
    let track = fills
        .iter()
        .max_by(|a, b| a.size.width.partial_cmp(&b.size.width).unwrap())?;
    let track_mid_x = track.origin.x + track.size.width / 2.0;
    let thumb = fills.iter().find(|r| {
        (r.size.width - r.size.height).abs() < 1.0
            && r.size.width > 1.0
            && r.size.width < track.size.width - 1.0
    })?;
    let thumb_centroid_x = thumb.origin.x + thumb.size.width / 2.0;
    Some((track_mid_x, thumb_centroid_x))
}

/// Run `f` against the live, arena-registered widget of the given concrete
/// type, downcast from its `dyn Widget`. Binds the arena guard to a local so
/// the borrow outlives the `.get()` temporary (E0716).
fn with_widget<T: 'static, R>(
    h: &HeadlessHarness<WidgetApp>,
    type_name: &str,
    f: impl FnOnce(&T) -> R,
) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let id = {
        (rt).find(openapp_platform::query::Query::type_name(type_name))
            .first()
            .copied()
            .expect("find_widget_id: declared query target is present")
    };
    let arena = rt.arena();
    let w = arena.get(id).unwrap();
    let t = (w as &dyn std::any::Any)
        .downcast_ref::<T>()
        .expect("downcast live arena widget");
    f(t)
}

/// Read the live arena `Switch`'s `is_animating` (real spring state).
fn switch_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    with_widget::<Switch, _>(h, "Switch", |sw| sw.slide_animating_for_test())
}

/// Paint the LIVE arena `Switch` into a `MockPainter` (inside a transient
/// signal scope, as `switch_behavior.rs` does) and return (thumb_centroid_x −
/// track_mid_x): positive ⇒ thumb on the ON (right) side, negative ⇒ OFF.
fn switch_thumb_side(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_widget::<Switch, _>(h, "Switch", |sw| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 120.0,
                height: 30.0,
            },
        };
        // A transient scope: the switch's paint reads the (already-allocated)
        // process prefs signal; a fresh scope is the established idiom.
        let scope = SignalScope::new();
        let (mid, thumb) = scope.run(|| {
            track_mid_and_thumb_centroid(&common::paint_into_mock(sw, bounds))
                .expect("Switch::paint records a track fill + a square thumb fill")
        });
        thumb - mid
    })
}

// Advance frames until the spring settles, up to a generous cap. Returns the
// number of frames it took (`None` ⇒ never settled = the stuck-on-stale bug).

fn mount_switch(state: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(switch(state).label("Wi-Fi")));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

// A point comfortably inside the switch track (mounted at the window origin;
// the hit-test routes any in-bounds primary click to the leaf).
const SWITCH_HIT: Point = openapp_geo::space::Point::new(12.0, 12.0);

/// N rapid activations (N odd ⇒ ends ON). The bound signal must land on the
/// last requested value the instant it is written, and the spring must be
/// mid-flight between the un-settled reversals; after settle the thumb must
/// rest on the ON side.
#[test]
fn switch_odd_rapid_retoggle_converges_on() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        set_reduce_motion_for_test(false);

        let state = Signal::<bool>::new(false);
        let mut h = mount_switch(state.clone());
        dump(&mut h, "switch_00_before_off.png");

        // 7 reversals faster than the spring settles.
        let mut saw_midflight = false;
        for i in 0..7u32 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = SWITCH_HIT;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            // Value channel is last-write-wins: it MUST reflect this click NOW,
            // regardless of the still-in-flight thumb (no lost update).
            let expect_on = i % 2 == 0; // off→on on even-indexed clicks
            assert_eq!(
                state.peek(),
                expect_on,
                "switch C5 — after activation #{i} the bound signal must be the \
                 last requested value ({expect_on}); a mid-flight spring must not \
                 stall the controlled write"
            );
            // Advance only a sliver — far less than the spring's settle time —
            // so the NEXT click lands mid-animation.
            h.advance(Duration::from_millis(6));
            if switch_animating(&h) {
                saw_midflight = true;
            }
            if i == 3 {
                dump(&mut h, "switch_01_midchurn.png");
            }
        }
        assert!(
            saw_midflight,
            "switch C5 — the adversarial condition requires the spring to be \
             in flight between reversals; it never was (nothing to be 'faster \
             than')"
        );

        // Final requested state after 7 toggles from OFF = ON.
        assert!(state.peek(), "switch C5 — 7 toggles from off ⇒ final = on");

        let frames = h.settle(Duration::from_millis(16), 600);
        assert!(
            frames < 600,
            "switch C5 — the spring never settled within 600 frames (~9.6s of \
             virtual time) after the rapid churn: stuck-on-stale / perpetual \
             animation (RED_CODE)"
        );
        assert!(
            !switch_animating(&h),
            "switch C5 — post-settle is_animating must be false"
        );
        let side = switch_thumb_side(&h);
        assert!(
            side > 0.0,
            "switch C5 — final value=on, but the settled thumb centroid is on \
             the OFF side (offset {side:.2} from track mid): the visual is \
             stranded opposite the converged value (stuck-on-stale)"
        );
        dump(&mut h, "switch_02_settled_on.png");

        set_reduce_motion_for_test(true);
    });
}

/// N even ⇒ ends back OFF: proves the spring converges back to the origin
/// side even after rapid churn — no "stuck-on" latch.
#[test]
fn switch_even_rapid_retoggle_converges_off() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        set_reduce_motion_for_test(false);

        let state = Signal::<bool>::new(false);
        let mut h = mount_switch(state.clone());

        let mut saw_midflight = false;
        for i in 0..8u32 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = SWITCH_HIT;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            let expect_on = i % 2 == 0;
            assert_eq!(
                state.peek(),
                expect_on,
                "switch C5 — activation #{i}: last-write-wins value must be {expect_on}"
            );
            h.advance(Duration::from_millis(6));
            if switch_animating(&h) {
                saw_midflight = true;
            }
        }
        assert!(
            saw_midflight,
            "switch C5 — spring must have been in flight mid-churn"
        );
        assert!(
            !state.peek(),
            "switch C5 — 8 toggles from off ⇒ final = off"
        );

        let frames = h.settle(Duration::from_millis(16), 600);
        assert!(frames < 600, "switch C5 — spring never settled (RED_CODE)");
        let side = switch_thumb_side(&h);
        assert!(
            side < 0.0,
            "switch C5 — final value=off, but the settled thumb centroid is on \
             the ON side (offset {side:.2}): stranded opposite the value"
        );
        dump(&mut h, "switch_03_settled_off.png");

        set_reduce_motion_for_test(true);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// SegmentedControl — indicator re-selected faster than the ~150 ms slide
// ══════════════════════════════════════════════════════════════════════════

fn seg_indicator_x(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_widget::<SegmentedControl<i32>, _>(h, "SegmentedControl", |ctrl| {
        ctrl.indicator_rect_for_test()
            .expect("indicator constructed after first paint")
            .origin
            .x
    })
}

fn seg_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    with_widget::<SegmentedControl<i32>, _>(h, "SegmentedControl", |ctrl| {
        ctrl.indicator_is_animating()
    })
}

// Advance until the indicator slide settles (or the cap = stuck).

#[test]
fn segmented_rapid_reselect_converges_to_final_segment() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        set_reduce_motion_for_test(false);

        let selected = Signal::<i32>::new(0);
        let sel = selected.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                segmented_control(sel)
                    .segment(0, "All")
                    .segment(1, "Active")
                    .segment(2, "Done"),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        }; // first paint snaps the indicator to segment 0
        dump(&mut h, "segmented_00_before_seg0.png");

        // Capture the control's OWN resting endpoints (never hard-coded): the
        // indicator x when settled at segment 0 and at segment 2.
        let x_seg0 = seg_indicator_x(&h);

        // The indicator retargets in `paint` (on a `selected` change), so paint
        // one frame after the write to kick `animate_to`, THEN settle.
        selected.set(2);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.settle(Duration::from_millis(16), 300) < 300,
            "seg slide to 2 must settle"
        );
        let x_seg2 = seg_indicator_x(&h);
        assert!(
            (x_seg2 - x_seg0).abs() > 1.0,
            "seg C5 — segments 0 and 2 must produce distinct indicator x \
             (got {x_seg0:.1} vs {x_seg2:.1}); the endpoints are the oracle"
        );

        // Reset to segment 0, settle, then run the rapid churn.
        selected.set(0);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.settle(Duration::from_millis(16), 300) < 300,
            "reset to 0 must settle"
        );

        // Rapid re-select 0↔2, one short frame between each write, so the slide
        // never reaches an endpoint before it is re-targeted. End on segment 2.
        let mut saw_midflight = false;
        let churn = [2, 0, 2, 0, 2];
        for (i, &seg) in churn.iter().enumerate() {
            selected.set(seg);
            // A single short frame: paint picks up the new selection and
            // re-targets the Animated<Rect>; the tick advances it a sliver.
            h.advance(Duration::from_millis(12));
            assert_eq!(
                selected.peek(),
                seg,
                "seg C5 — selection is last-write-wins; must read {seg} immediately"
            );
            if seg_animating(&h) {
                saw_midflight = true;
            }
            if i == 2 {
                dump(&mut h, "segmented_01_midchurn.png");
            }
        }
        assert!(
            saw_midflight,
            "seg C5 — indicator must have been sliding mid-churn (nothing to be \
             'faster than' otherwise)"
        );

        // Final requested segment = 2.
        let frames = h.settle(Duration::from_millis(16), 400);
        assert!(
            frames < 400,
            "seg C5 — the indicator slide never settled after the rapid churn: \
             perpetual animation / stuck-on-stale (RED_CODE)"
        );
        let x_final = seg_indicator_x(&h);
        assert!(
            (x_final - x_seg2).abs() < 1.0,
            "seg C5 — final selection=2 but the settled indicator x={x_final:.1} \
             is NOT the segment-2 endpoint {x_seg2:.1} (it is nearer the seg-0 \
             endpoint {x_seg0:.1}): the indicator is stranded on a stale segment"
        );
        assert!(
            !seg_animating(&h),
            "seg C5 — post-settle indicator_is_animating must be false"
        );
        dump(&mut h, "segmented_02_settled_seg2.png");

        set_reduce_motion_for_test(true);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// DisclosureGroup — body height eased, re-toggled faster than it settles
// ══════════════════════════════════════════════════════════════════════════

fn dg_height(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_widget::<DisclosureGroup, _>(h, "DisclosureGroup", |dg| dg.__current_height_for_test())
}

fn dg_measured(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_widget::<DisclosureGroup, _>(h, "DisclosureGroup", |dg| {
        dg.__measured_body_height_for_test()
    })
}

fn dg_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    with_widget::<DisclosureGroup, _>(h, "DisclosureGroup", |dg| dg.__is_animating_for_test())
}

// The header band is the top ~32 px; a click there toggles `expanded`.
const DG_HEADER_HIT: Point = openapp_geo::space::Point::new(40.0, 16.0);

#[test]
fn disclosure_rapid_retoggle_converges() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        set_reduce_motion_for_test(false);

        let expanded = Signal::new(false); // starts collapsed
        let exp = expanded.clone();
        let app = WidgetApp::new_once(move || {
            let body = column()
                .child(text("Filter A"))
                .child(spacer())
                .child(text("Filter B"));
            let dg = DisclosureGroup::new("Section", exp).body(body);
            WidgetApp::root(column().child(dg))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        }; // header paints + the body's natural height is measured

        let measured = dg_measured(&h);
        assert!(
            measured > 1.0,
            "disclosure C5 — the body must have a measured intrinsic height > 0 \
             before the toggle test is meaningful (got {measured:.1})"
        );
        dump(&mut h, "disclosure_00_before_collapsed.png");

        // Rapid header clicks, one short frame between each, faster than the
        // 200 ms ease. 5 clicks from collapsed ⇒ final = expanded.
        let mut saw_midflight = false;
        for i in 0..5u32 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = DG_HEADER_HIT;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            let expect_expanded = i % 2 == 0;
            assert_eq!(
                expanded.peek(),
                expect_expanded,
                "disclosure C5 — click #{i}: expanded must be last-write-wins \
                 ({expect_expanded}) even with the height ease in flight"
            );
            h.advance(Duration::from_millis(20)); // « the 200 ms duration
            if dg_animating(&h) {
                saw_midflight = true;
            }
            if i == 2 {
                dump(&mut h, "disclosure_01_midchurn.png");
            }
        }
        assert!(
            saw_midflight,
            "disclosure C5 — the height ease must have been in flight mid-churn"
        );
        assert!(
            expanded.peek(),
            "disclosure C5 — 5 toggles from collapsed ⇒ final = expanded"
        );

        let frames = h.settle(Duration::from_millis(16), 400);
        assert!(
            frames < 400,
            "disclosure C5 — the height animation never settled after the rapid \
             churn: perpetual animation / stuck-on-stale (RED_CODE)"
        );
        let h_final = dg_height(&h);
        assert!(
            (h_final - measured).abs() < 1.0,
            "disclosure C5 — final=expanded, but the settled height {h_final:.1} \
             is NOT the measured body height {measured:.1}: the body is stranded \
             mid-ease (stuck-on-stale)"
        );
        dump(&mut h, "disclosure_02_settled_expanded.png");

        // One more toggle back to collapsed to prove symmetric convergence.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = DG_HEADER_HIT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert!(!expanded.peek(), "disclosure C5 — 6th toggle ⇒ collapsed");
        assert!(
            h.settle(Duration::from_millis(16), 400) < 400,
            "disclosure C5 — collapse must settle"
        );
        let h_collapsed = dg_height(&h);
        assert!(
            h_collapsed.abs() < 1.0,
            "disclosure C5 — final=collapsed, but the settled height \
             {h_collapsed:.1} is not ~0: stranded open"
        );
        dump(&mut h, "disclosure_03_settled_collapsed.png");

        set_reduce_motion_for_test(true);
    });
}

// ══════════════════════════════════════════════════════════════════════════
// NotificationBanner — NO animation (NO_SPEC): rapid visibility toggles must
// still converge to the final requested visibility in the painted frame.
// ══════════════════════════════════════════════════════════════════════════

/// Sum of absolute per-channel differences between two RGBA framebuffers.
fn frame_diff(a: &[u8], b: &[u8]) -> u64 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| x.abs_diff(y) as u64)
        .sum()
}

#[test]
fn notification_banner_rapid_visibility_converges() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        set_reduce_motion_for_test(false);

        let visible = Signal::new(true);
        let vis = visible.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column().child(notification_banner("You have unsaved changes.").visible(vis)),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Reference frames: settled-visible and settled-hidden.
        let frame_visible = h.framebuffer_rgba();
        dump(&mut h, "banner_00_visible.png");

        visible.set(false);
        // The exit slide runs on the harness clock; settle it so the hidden
        // reference is the fully hidden frame, not a mid-slide one.
        h.settle(Duration::from_millis(16), 96);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let frame_hidden = h.framebuffer_rgba();
        dump(&mut h, "banner_01_hidden.png");

        // The banner must actually change the framebuffer between shown/hidden,
        // else there is nothing observable to converge to.
        assert!(
            frame_diff(&frame_visible, &frame_hidden) > 0,
            "banner NO_SPEC — visible and hidden frames are identical; the \
             visibility gate leaves no observable to test"
        );

        // Rapid visibility churn with a single paint frame between each write.
        // There is NO animation, so this is degenerate C5 — but the paint MUST
        // still track the last write. End on `false` (hidden).
        for (i, on) in [true, false, true, false].into_iter().enumerate() {
            visible.set(on);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                visible.peek(),
                on,
                "banner — visibility is last-write-wins; must read {on} at step {i}"
            );
        }
        // Final requested = hidden: the painted frame must match the hidden
        // reference, not the visible one.
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let frame_after_hidden = h.framebuffer_rgba();
        assert!(
            frame_diff(&frame_after_hidden, &frame_hidden)
                < frame_diff(&frame_after_hidden, &frame_visible),
            "banner NO_SPEC — after a rapid churn ending hidden, the painted \
             frame is closer to the VISIBLE reference than the hidden one: the \
             visibility gate stranded a stale shown banner"
        );
        dump(&mut h, "banner_02_settled_hidden.png");

        // And symmetrically ending on `true` (shown).
        for on in [false, true, false, true] {
            visible.set(on);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        // nw7 (commit 849f8dda5) gave the banner an owner-approved ~250ms
        // entrance/exit slide, so the churn ending shown leaves the entrance
        // slide MID-FLIGHT (bare `tick_n` advances no animation clock — only
        // `advance`/`settle` do). SETTLE the slide to rest before the pixel
        // compare, mirroring the nw7 witness's `settle`
        // (apinw_nw7_notification_banner_entrance_exit.rs). The adversarial
        // intent is PRESERVED, not weakened: rapid churn ending shown must
        // still CONVERGE — settle before the cap AND land on the SHOWN
        // reference (last-write-wins, no stranded stale-hidden band).
        let steps = h.settle(Duration::from_millis(16), 96);
        assert!(
            steps < 96,
            "banner — after a rapid churn ending shown the entrance slide must \
             SETTLE before the 96-step cap; it ran the full {steps} steps ⇒ a \
             mid-flight toggle wedged the slide"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let frame_after_visible = h.framebuffer_rgba();
        assert!(
            frame_diff(&frame_after_visible, &frame_visible)
                < frame_diff(&frame_after_visible, &frame_hidden),
            "banner NO_SPEC — after a rapid churn ending shown, the painted \
             frame is closer to the HIDDEN reference: the gate stranded a stale \
             hidden banner"
        );
        dump(&mut h, "banner_03_settled_visible.png");

        set_reduce_motion_for_test(true);
    });
}
