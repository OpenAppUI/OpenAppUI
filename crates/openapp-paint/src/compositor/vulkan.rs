//! Vulkan-only native pieces (Windows and Linux). Shared execution lives in
//! gpu.rs; Skia draws with Graphite on the wgpu device (graphite.rs) and needs
//! no Vulkan handles, so only the backend choice and the test audit remain.

pub(super) const BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN;
pub(super) fn scope<T>(f: impl FnOnce() -> T) -> T {
    f()
}
pub(super) fn prepare() {
    #[cfg(all(
        test,
        any(target_os = "macos", windows, feature = "__vulkan-test-support")
    ))]
    audit::prepare();
}

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
mod audit {
    struct Logger;
    static LOGGER: Logger = Logger;
    impl log::Log for Logger {
        fn enabled(&self, m: &log::Metadata<'_>) -> bool {
            m.level() <= log::Level::Warn
        }
        fn log(&self, record: &log::Record<'_>) {
            if self.enabled(record.metadata()) {
                eprintln!("{} {}: {}", record.level(), record.target(), record.args());
            }
        }
        fn flush(&self) {}
    }
    pub(super) fn prepare() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            assert_eq!(
                std::env::var("VK_INSTANCE_LAYERS").as_deref(),
                Ok("VK_LAYER_KHRONOS_validation")
            );
            assert_eq!(std::env::var("VK_LAYER_VALIDATE_SYNC").as_deref(), Ok("1"));
            log::set_logger(&LOGGER).expect("GPU test validation logger");
            log::set_max_level(log::LevelFilter::Warn);
        });
    }
}
