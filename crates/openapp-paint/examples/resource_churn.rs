//! Native main-thread resource lifetime witness; GPU unavailability is a failure.
#[cfg(all(
    any(target_os = "macos", windows),
    feature = "__compositor-harness",
    feature = "__test-support"
))]
#[path = "support/native_log.rs"]
mod native_log;
#[cfg(all(
    any(target_os = "macos", windows),
    feature = "__compositor-harness",
    feature = "__test-support"
))]
fn main() {
    native_log::init();
    openapp_paint::__private::compositor::GpuCompositor::resource_churn_for_test()
        .expect("native resource churn event loop");
    native_log::check();
}
#[cfg(not(all(
    any(target_os = "macos", windows),
    feature = "__compositor-harness",
    feature = "__test-support"
)))]
fn main() {
    panic!("requires a native GPU and __compositor-test-support or __vulkan-test-support");
}
