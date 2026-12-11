//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn native_surface_lifetime_and_resizing_are_owned_by_compositor() {
    assert!(GPU.contains("_window:"));
    assert!(GPU.contains("create_surface_unsafe"));
    assert!(!APP.contains("fn attach_metal_layer("));
    assert!(APP.contains("state.resize((new.width, new.height))"));
}
