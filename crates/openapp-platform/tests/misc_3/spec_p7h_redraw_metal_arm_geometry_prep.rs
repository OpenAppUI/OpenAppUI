//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_configures_current_extent_before_acquiring() {
    let body = GPU.split("fn scene_inner(").nth(1).unwrap();
    assert!(
        body.find("self.resize(extent)").unwrap() < body.find("get_current_texture()").unwrap()
    );
    assert!(
        body.find(".configure(&s.device, &self.config)").unwrap()
            < body.find("get_current_texture()").unwrap()
    );
    assert!(APP.contains("state.resize((new.width, new.height))"));
}
