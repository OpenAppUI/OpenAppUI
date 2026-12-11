use openapp_platform::linux::bus;
use openapp_signals::SignalRuntime;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::object_server::Interface;

pub fn serve<T: Interface>(name: &str, path: &str, object: T) -> Connection {
    zbus::blocking::connection::Builder::session()
        .unwrap()
        .name(name)
        .unwrap()
        .serve_at(path, object)
        .unwrap()
        .method_timeout(Duration::from_secs(2))
        .build()
        .unwrap()
}

pub fn wait(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() && Instant::now() < deadline {
        bus::pump_signals();
        SignalRuntime::flush();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(ready(), "native service contract deadline");
}

/// Observe a negative delivery window while continuing to drive the real UI
/// pump. Callers also exercise a valid event on that same observer, so a dead
/// subscription cannot make filtering look correct.
pub fn quiet(mut unchanged: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_millis(200);
    while Instant::now() < deadline {
        bus::pump_signals();
        SignalRuntime::flush();
        assert!(
            unchanged(),
            "unexpected native callback in the negative delivery window"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn fixture_script(name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let directory = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .next()
        .unwrap();
    let script = directory.join(name);
    std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    script
}

pub fn shell_quote(path: &std::path::Path) -> String {
    format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"))
}

pub const IMAGE: &[u8] = include_bytes!("../../fixtures/tile_teal.png");
