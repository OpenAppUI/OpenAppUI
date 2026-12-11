//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_pre_present_notification_precedes_frame_submission() {
    let body = APP.split("fn redraw(").nth(1).unwrap();
    assert!(body.find("pre_present_notify()").unwrap() < body.find("state.frame_scene(").unwrap());
    assert!(!APP.contains("struct RealMetalFrame"));
}

#[test]
fn trace_records_ui_draws_inside_the_retained_callback() {
    let body = APP.split("match state.frame_scene(").nth(1).unwrap();
    let draw = body.find("self.app.draw(").unwrap();
    let trace = body.find("TraceEvent::Frame").unwrap();
    assert!(trace < draw);
    // The trace belongs to the callback; a cached viewport-only present must
    // not manufacture a UI draw boundary in recorded input.
    assert!(body[..trace].contains("|painter| {"));
}
