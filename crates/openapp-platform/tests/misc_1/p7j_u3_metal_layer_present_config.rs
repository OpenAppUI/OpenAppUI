//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_explicitly_selects_vsync() {
    assert!(GPU.contains("config.present_mode = wgpu::PresentMode::AutoVsync"));
    assert!(GPU.contains(".get_default_config"));
}
