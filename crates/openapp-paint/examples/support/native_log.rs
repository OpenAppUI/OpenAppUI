use std::sync::atomic::{AtomicUsize, Ordering};
static ERRORS: AtomicUsize = AtomicUsize::new(0);
struct Logger;
impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record<'_>) {
        if r.level() == log::Level::Error {
            ERRORS.fetch_add(1, Ordering::Relaxed);
        }
        if self.enabled(r.metadata()) {
            eprintln!("{} {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}
pub fn init() {
    static LOGGER: Logger = Logger;
    log::set_logger(&LOGGER).unwrap();
    log::set_max_level(log::LevelFilter::Info);
}
pub fn check() {
    assert_eq!(
        ERRORS.load(Ordering::Relaxed),
        0,
        "native GPU logged errors"
    );
}
