//! The installed spawner must not join executor workers from Windows TLS drop.
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn installed_tokio_spawner_allows_native_thread_exit() {
    const CHILD: &str = "OPENAPP_TEST_TOKIO_TLS_CHILD";
    if openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        let spawner = openapp_async::tokio_spawner();
        let (sent, received) = std::sync::mpsc::channel();
        spawner.spawn_blocking(Box::new(move || sent.send(()).unwrap()));
        received
            .recv_timeout(Duration::from_secs(3))
            .expect("real worker executes");
        openapp_async::install_spawner(spawner);
        // libtest's thread then exits, dropping the retained TLS spawner.
        return;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "seam_win_tokio_thread_exit::installed_tokio_spawner_allows_native_thread_exit",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .spawn()
        .expect("start isolated native TLS witness");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "native TLS child failed: {status}");
            return;
        }
        if Instant::now() >= deadline {
            child.kill().expect("terminate only the witness child");
            child.wait().unwrap();
            panic!("installed Tokio runtime blocked Windows thread exit");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
