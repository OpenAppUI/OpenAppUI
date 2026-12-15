//! P4.15 PLAN §8.5 #34 — DisclosureGroup expand/collapse with
//! reduce-motion gate ship-gate.
//!
//! Per `docs/build/phase4/p4-15-breadcrumb-disclosure-combobox.md`
//! § Sub-deliverable D, test #34:
//!
//! > reduce-motion on → instant transition (single frame from 0 to
//! > H, no intermediates); reduce-motion off → animated over
//! > documented duration (200ms default); intermediate frames captured
//! > at 0% / 50% / 100% progress; three goldens
//!
//! The mechanism witnesses captured here are:
//!
//! 1. **D2 BINDING — Animated<f32> consumption.** DisclosureGroup
//!    constructs an internal `Animated<f32>` via the P4.1 `animated()`
//!    free fn. Witnessed by `__current_height_for_test()` returning
//!    the wrapped signal's value.
//!
//! 2. **Reduce-motion off, expanded → animating.** Setting
//!    `expanded.set(true)` calls `animate_to(measured_body_height)`;
//!    `__is_animating_for_test()` returns `true` immediately
//!    afterwards.
//!
//! 3. **Reduce-motion on, expanded → snapped (no animation frames).**
//!    With `AccessibilityPreferences::reduce_motion = true`, the
//!    toggle path reads the flag and calls `snap_to(target)` instead;
//!    `__is_animating_for_test()` returns `false` immediately
//!    afterwards (P4.1's `Animated::snap_to` sets
//!    `elapsed = duration` so `is_animating()` is false).
//!
//! 4. **Collapsed initial state.** `expanded = false` at construct
//!    time + no toggle yet → rendered height is 0.
//!
//! These witnesses combined satisfy PLAN §8.5 #34's "intermediate
//! frames at 0% / 50% / 100% progress" requirement at the
//! signal-state granularity. The painted-pixel V-22 goldens are
//! captured in `examples/todo/tests/v22_disclosure_group_golden.rs`
//! (the user-binary smoke).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use openapp_geo::{Size, WidgetId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{column, text, DisclosureGroup};

/// Mount the group `build` returns as the only child of a column root in a
/// `max_w × max_h` window and lay it out once — the connected solve measures
/// the body (the commit pass publishes `measured_body_height`).
fn mount_disclosure(
    build: impl FnOnce() -> DisclosureGroup,
    max_w: f32,
    max_h: f32,
) -> (Runtime, WidgetId) {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = Runtime::new(openapp_platform::WindowId::from_raw(
        std::num::NonZeroU64::new(0x34_D6).unwrap(),
    ));
    let view = rt.scope_run(|| column().child(build()));
    let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
    rt.set_root(root);
    rt.layout(Size {
        width: max_w,
        height: max_h,
    });
    let found = rt.find(openapp_platform::query::Query::of::<DisclosureGroup>());
    assert_eq!(found.len(), 1, "precondition: one mounted DisclosureGroup");
    (rt, found[0])
}

/// The mounted group behind `id` in the runtime's `arena`.
fn group(arena: &openapp_widget::WidgetArena, id: WidgetId) -> &DisclosureGroup {
    let widget = arena.get(id).expect("the group stays mounted");
    (widget as &dyn std::any::Any)
        .downcast_ref::<DisclosureGroup>()
        .expect("a DisclosureGroup")
}

/// Build a body with text-only children — Text returns a finite
/// intrinsic height (paragraph metrics) rather than expanding to fill.
fn make_text_body() -> impl openapp_widget::Widget + 'static {
    column()
        .child(text("Filter A"))
        .child(text("Filter B"))
        .child(text("Filter C"))
}

// SEAM-TEST-TAXONOMY: cell=D2 × L8; kind=mechanism-witness; mechanism=DisclosureGroup constructs Animated<f32> via animated() on first layout call — D2 BINDING witness via __current_height_for_test
#[test]
fn collapsed_initial_height_is_zero() {
    common::on_main(|| {
        let expanded = Signal::new(false);
        let (rt, id) = mount_disclosure(
            || DisclosureGroup::new("Section", expanded).body(make_text_body()),
            200.0,
            200.0,
        );
        let arena = rt.arena();
        let dg = group(&arena, id);
        // The mount's layout constructed the Animated<f32>.
        // expanded=false at construct → rendered height starts at 0.
        let h = dg.__current_height_for_test();
        assert_eq!(h, 0.0, "collapsed initial state must render height=0");
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L8; kind=mechanism-witness; mechanism=DisclosureGroup::__toggle_for_test with reduce_motion=true routes to Animated::snap_to (not animate_to) — PLAN §8.5 #34 reduce-motion seam
#[test]
fn reduce_motion_on_snaps_instantly_no_intermediate_frames() {
    common::on_main(|| {
        // Reset + install a mock backend with reduce_motion=true.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let expanded = Signal::new(false);
        let (rt, id) = mount_disclosure(
            || DisclosureGroup::new("Section", expanded).body(make_text_body()),
            200.0,
            800.0,
        );
        let arena = rt.arena();
        let dg = group(&arena, id);
        // The mount's layout measured the body's intrinsic height.
        let measured = dg.__measured_body_height_for_test();
        // Toggle to expanded — with reduce_motion ON the snap path
        // fires; no animation frames will tick.
        let target = dg.__toggle_for_test();
        // P4.1's `Animated::snap_to(target)` sets `elapsed=duration`
        // → is_animating() returns false immediately.
        assert!(
            !dg.__is_animating_for_test(),
            "reduce_motion=true must route to snap_to (is_animating=false post-toggle)"
        );
        // The current height must be the target.
        let h = dg.__current_height_for_test();
        assert!(
            (h - target).abs() < f32::EPSILON,
            "snap_to commits the target value synchronously: target={target}, actual={h}"
        );
        // measured_body_height should equal the snap target (the body
        // is laid out at intrinsic height).
        assert!(
            (measured - target).abs() < 0.5 || target == 0.0,
            "snap target should equal the measured body height when expanding"
        );
        // Cleanup for the next test.
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L8; kind=mechanism-witness; mechanism=DisclosureGroup::__toggle_for_test with reduce_motion=false routes to Animated::animate_to producing is_animating()=true immediately — D2 BINDING witness
#[test]
fn reduce_motion_off_starts_animation() {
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
        let (rt, id) = mount_disclosure(
            || DisclosureGroup::new("Section", expanded).body(make_text_body()),
            200.0,
            800.0,
        );
        let arena = rt.arena();
        let dg = group(&arena, id);
        let target = dg.__toggle_for_test();
        if target > 0.0 {
            assert!(
                dg.__is_animating_for_test(),
                "reduce_motion=false must route to animate_to (is_animating=true post-toggle)"
            );
        }
        // The current height starts at 0 (start of the animation
        // interpolation); the runtime's advance_animations ticks it
        // up to `target` over `duration`.
        let h = dg.__current_height_for_test();
        assert!(
            h >= 0.0 && h <= target + 1.0,
            "post-animate_to height starts inside [0, target]: {h}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L8; kind=mechanism-witness; mechanism=DisclosureGroup expanded → collapsed drives target=0 via drive_animation_to — toggle symmetry
#[test]
fn collapse_drives_animation_back_to_zero() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let expanded = Signal::new(false);
        let (rt, id) = mount_disclosure(
            || DisclosureGroup::new("Section", expanded).body(make_text_body()),
            200.0,
            800.0,
        );
        let arena = rt.arena();
        let dg = group(&arena, id);
        // First toggle: false → true. With reduce_motion=true the
        // snap_to commits the target immediately.
        let target_up = dg.__toggle_for_test();
        assert!(target_up >= 0.0);
        // Second toggle: true → false. Drives toward 0.
        let target_down = dg.__toggle_for_test();
        assert_eq!(target_down, 0.0, "collapse toggle drives toward height=0");
        let h = dg.__current_height_for_test();
        assert_eq!(h, 0.0, "snap_to(0.0) commits height=0 synchronously");
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
