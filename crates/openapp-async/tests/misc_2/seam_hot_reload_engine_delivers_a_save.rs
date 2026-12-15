//! The one hot-reload engine's success path: a watched file's save reaches
//! the main thread as the newest value read, and a registered drain that
//! applies it runs in `pump_pending_reloads`.
#![cfg(feature = "hot-reload")]

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_async::hot_reload::{drain_newest, register_reload, watch_file};
use openapp_async::pump_pending_reloads;

/// Far above the 100 ms debounce window: a gate runs on a loaded host.
const BUDGET: Duration = Duration::from_secs(10);
/// How often an unapplied file is written again (a lost FS event is re-issued).
const REWRITE_EVERY: Duration = Duration::from_secs(1);

#[test]
fn a_save_reaches_the_drain_as_the_newest_value() {
    let dir = std::env::temp_dir().join(format!(
        "openapp-async-hot-reload-{}-{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("value.txt");
    std::fs::write(&file, "first").expect("initial");

    let read_path = file.clone();
    let started = watch_file(&file, move || std::fs::read_to_string(&read_path).ok());
    assert!(started.is_ok(), "the watch starts on an existing file");
    let (_watch, rx) = started.expect("watch");

    // The drain the producer registers: apply the newest queued value.
    let applied: Rc<Cell<Option<String>>> = Rc::new(Cell::new(None));
    let sink = applied.clone();
    register_reload(move || {
        let (newest, live) = drain_newest(&rx);
        let sets = usize::from(newest.is_some());
        if let Some(value) = newest {
            sink.set(Some(value));
        }
        (sets, live)
    });

    let start = Instant::now();
    let mut last_write = start;
    std::fs::write(&file, "second").expect("save");
    loop {
        let _ = pump_pending_reloads();
        let seen = applied.take();
        if let Some(value) = seen.clone() {
            assert_eq!(
                value, "second",
                "the drain applies the newest saved content"
            );
            break;
        }
        assert!(start.elapsed() < BUDGET, "the save never reached the drain");
        if last_write.elapsed() >= REWRITE_EVERY {
            std::fs::write(&file, "second").expect("rewrite");
            last_write = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(applied.take().is_none(), "one save, one application");
    let _ = std::fs::remove_dir_all(&dir);
}
