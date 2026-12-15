//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_frame_owns_the_per_frame_autorelease_pool() {
    let frame = GPU
        .split("pub fn frame_scene(")
        .nth(1)
        .unwrap()
        .split("fn scene_inner(")
        .next()
        .unwrap();
    assert!(frame.contains("native::scope"));
    let metal = include_str!("../../../openapp-paint/src/compositor/metal.rs");
    assert!(metal.contains("pub(super) fn scope<T>"));
    assert!(metal.contains("objc2_p0::rc::autoreleasepool(|_| f())"));
    assert!(frame.contains("self.scene_inner("));
}
