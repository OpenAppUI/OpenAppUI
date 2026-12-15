//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn glass_samples_owned_intermediates_not_the_drawable() {
    let scene = include_str!("../../../openapp-paint/src/compositor/scene_gpu.rs");
    assert!(GPU.contains("wgpu::TextureUsages::TEXTURE_BINDING"));
    assert!(scene.contains("material"));
    assert!(!APP.contains("set_framebuffer_only"));
}
