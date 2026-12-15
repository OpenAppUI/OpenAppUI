//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_initialization_failure_warns_and_falls_back() {
    let body = APP
        .split("fn build_window_backend(")
        .nth(1)
        .unwrap()
        .split("fn build_softbuffer_backend(")
        .next()
        .unwrap();
    assert!(body.contains("GpuCompositor::new"));
    assert!(body.contains("Err(error)"));
    assert!(body.contains("wgpu {resolved:?} initialization failed: {error}"));
    assert!(body.contains("return self.build_softbuffer_backend(win_rc)"));
}
