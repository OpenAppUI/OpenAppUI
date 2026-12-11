//! Run the existing Metal matrix scenes, assertions and measurements on Vulkan.
#[path = "support/native_log.rs"]
mod native_log;
#[path = "wgpu_metal_matrix.rs"]
mod shared;
fn main() {
    native_log::init();
    shared::main();
    native_log::check();
}
