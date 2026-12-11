//! Actual inspector animation values pause on independent native visibility axes.
use openapp_platform::App as _;
use openapp_widget::animation::{animated, Easing};
use std::time::Duration;

fn assert_pause(minimized: bool) {
    let mut inspector = crate::common::lifecycle::Inspector::new();
    let animation = inspector
        .app
        .runtime_mut(inspector.window)
        .unwrap()
        .scope_run(|| animated(0.0f32, Duration::from_secs(1), Easing::Linear));
    animation.animate_to(1.0);
    inspector
        .app
        .runtime_mut(inspector.window)
        .unwrap()
        .advance_animations(Duration::from_millis(100));
    let before = animation.value_signal().get();
    assert!(
        before > 0.0 && before < 1.0,
        "baseline animation must actually advance"
    );
    if minimized {
        inspector.app.on_window_minimized(inspector.window, true);
    } else {
        inspector.app.on_window_occluded(inspector.window, true);
    }
    for _ in 0..10 {
        assert!(!inspector
            .app
            .runtime_mut(inspector.window)
            .unwrap()
            .advance_animations(Duration::from_millis(100)));
    }
    assert_eq!(
        animation.value_signal().get(),
        before,
        "hidden animation must hold its exact value"
    );
    // Clearing one visibility axis must not resume while the other remains set.
    if minimized {
        inspector.app.on_window_occluded(inspector.window, true);
        inspector.app.on_window_minimized(inspector.window, false);
    } else {
        inspector.app.on_window_minimized(inspector.window, true);
        inspector.app.on_window_occluded(inspector.window, false);
    }
    assert!(!inspector
        .app
        .runtime_mut(inspector.window)
        .unwrap()
        .advance_animations(Duration::from_millis(100)));
    assert_eq!(animation.value_signal().get(), before);
    inspector.app.on_window_minimized(inspector.window, false);
    inspector.app.on_window_occluded(inspector.window, false);
    assert!(inspector
        .app
        .runtime_mut(inspector.window)
        .unwrap()
        .advance_animations(Duration::from_millis(100)));
    assert!(
        animation.value_signal().get() > before,
        "restored animation must continue"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=actual inspector animation pauses when minimized and resumes only after both visibility axes clear
#[test]
fn devtools_window_animations_pause_when_minimized() {
    crate::common::on_main(|| assert_pause(true));
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=actual inspector animation pauses when occluded and resumes only after both visibility axes clear
#[test]
fn devtools_window_animations_pause_when_occluded() {
    crate::common::on_main(|| assert_pause(false));
}
