//! Run the existing Metal session lifecycle witness on Vulkan.
#[path = "support/native_log.rs"]
mod native_log;
#[path = "wgpu_metal_session.rs"]
mod shared;
fn main() {
    native_log::init();
    shared::main();
    native_log::check();
}
