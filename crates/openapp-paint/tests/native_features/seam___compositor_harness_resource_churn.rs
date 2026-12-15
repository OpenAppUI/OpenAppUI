#[path = "../../examples/support/native_log.rs"]
mod native_log;

fn main() {
    native_log::init();
    let result = openapp_paint::__private::compositor::GpuCompositor::resource_churn_for_test();
    assert!(
        result.is_ok(),
        "native resource churn event loop failed: {result:?}"
    );
    native_log::check();
}
