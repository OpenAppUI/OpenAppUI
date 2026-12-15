//! BEHAVIORAL WITNESS — the reduce-motion-OFF (DEFAULT) ease-open path must
//! NOT freeze the body at height 0.
//!
//! Companion to `wf_disclosure_signal_disclosure_register_and_effect.rs` arm3.
//! Reads the LIVE animated height via `__current_height_for_test` (arena
//! downcast, NO pixel readback) and drives the easing with `advance()`
//! (explicit synthetic dt) — so these are deterministic + load-immune.
//!
//! The freeze bug: `commit_layout_side_effect` promoted the 0 `pending`
//! staging into `measured_body_height` on EVERY commit pass, clobbering the
//! natural height the async effect had written from the Signal; the
//! reconciliation driver eased toward 0, the effect's retarget is gated on
//! `!is_animating`, and the once-published change-guarded Signal never
//! re-fires — so the body FROZE at 0. Fixed by preferring the published
//! `natural_body_height_signal` over the pending staging in
//! `commit_layout_side_effect`.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, Point, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, spacer, text, DisclosureGroup};
use std::time::Duration;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn dg_current_height(harness: &HeadlessHarness<WidgetApp>) -> f32 {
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
    dg.__current_height_for_test()
}

/// Ease well past a 300 ms curve (10 × 60 ms = 600 ms).
fn ease(harness: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..10 {
        harness.advance(Duration::from_millis(60));
    }
}

/// THE FREEZE REPRODUCTION (independent of arm3, different file, load-immune):
/// an initially-expanded group whose body's inline intrinsic is the cap (a
/// flex-grow `spacer()`) so its natural height flows ONLY through the async
/// Signal. Under reduce-motion OFF it must ease open, not freeze at 0.
#[test]
fn initially_expanded_spacer_body_eases_open_reduce_motion_off() {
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

        let expanded = Signal::new(true);
        let app = WidgetApp::new_once(move || {
            let body = column()
                .child(text("Row 1"))
                .child(spacer())
                .child(text("Row 2"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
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
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        ease(&mut harness);

        let h = dg_current_height(&harness);
        assert!(
            h > 1.0,
            "initially-expanded spacer-body group must ease open (reduce-motion OFF); \
             got current_height={h} (0 = the FREEZE)"
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// REGRESSION GUARD — a SIMPLE (non-spacer, finite-intrinsic) body already
/// works (its inline `measured` is non-zero); the freeze fix must not break it.
#[test]
fn initially_expanded_simple_body_eases_open_reduce_motion_off() {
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

        let expanded = Signal::new(true);
        let app = WidgetApp::new_once(move || {
            let body = column().child(text("Row 1")).child(text("Row 2"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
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
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        ease(&mut harness);

        let h = dg_current_height(&harness);
        assert!(
            h > 1.0,
            "initially-expanded simple-body group must ease open (reduce-motion OFF); \
             got current_height={h}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(true);
    });
}

/// Collapsed group CLICKED open must ease to a non-zero height under
/// reduce-motion OFF (the production toggle path).
#[test]
fn click_expand_eases_open_reduce_motion_off() {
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

        let expanded = Signal::new(false); // starts COLLAPSED
        let app = WidgetApp::new_once({
            let expanded = expanded.clone();
            move || {
                let body = column()
                    .child(text("Filter A"))
                    .child(spacer())
                    .child(text("Filter B"));
                let dg = DisclosureGroup::new("Section", expanded).body(body);
                WidgetApp::root(column().child(dg))
            }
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
        }; // header paints + natural-measure settles

        // Production header-click toggle (top 32px band, centred).
        let pos = Point::new(40.0, 16.0);
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(expanded.peek(), "click expanded the group");
        ease(&mut harness);

        let h = dg_current_height(&harness);
        assert!(
            h > 1.0,
            "click-expanded group must ease open (reduce-motion OFF); \
             got current_height={h} (0 = the freeze)"
        );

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
