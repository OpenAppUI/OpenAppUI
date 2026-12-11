//! **anti-vapor feature-coverage seam — `fs-watch` positive outcome.**
//!
//! The `fs-watch` feature activates the notify-backed `FsWatch` +
//! `pump_fs_watches` worker->main bridge. This seam pins the POSITIVE
//! path — a real filesystem write surfaces as `Some(FsEvent)` on the
//! watch's Signal after pumping — named to the `seam_<feature>_*`
//! convention the anti-vapor scanner matches.

use std::time::{Duration, Instant};

use openapp_platform_services::{pump_fs_watches, FsWatch};

#[test]
fn seam_fs_watch_write_surfaces_some_event_via_pump() {
    let dir = std::env::temp_dir().join(format!("openapp-seam-fs-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create watch dir");

    let watch = FsWatch::__watch_for_test(&dir, false);
    assert!(
        watch.is_ok(),
        "watching an existing dir must resolve Ok; got an Err"
    );
    let watch = watch.unwrap();
    let events = watch.events_signal();

    // Trigger a real filesystem event.
    std::fs::write(dir.join("probe.txt"), b"x").expect("write probe file");

    // Deadline-bounded pump loop: the notify worker delivers on its own
    // thread; `pump_fs_watches` drains the worker->main channel into the
    // Signal on THIS thread.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        pump_fs_watches();
        if events.get().is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no FsEvent surfaced within 10s of a real write — the \
             worker->main pump bridge is not delivering"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let ev = events.get();
    assert!(
        ev.is_some(),
        "a real write must surface Some(FsEvent) after pumping"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
