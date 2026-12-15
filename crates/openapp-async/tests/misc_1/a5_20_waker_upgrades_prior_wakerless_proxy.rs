//! audit-2026-09 A5-20 WITNESS — a real main-thread waker installed by
//! `install_spawner_with_waker` AFTER a stray plain `install_spawner` must
//! still FIRE.
//!
//! THE BUG (pre-fix): `install_spawner` pinned a waker-LESS `MainThreadProxy`
//! into the process-global first-install-wins `OnceLock`. A later
//! `install_spawner_with_waker` (the shape `WidgetApp::new` uses) constructed a
//! SECOND proxy carrying the real runtime waker, but the first-install-wins
//! slot DROPPED it — so `post` forever resolved the waker-less proxy and a
//! worker completion never woke the idle event loop. Calling the plain
//! `install_spawner` before `WidgetApp::new` therefore permanently stranded
//! every worker result.
//!
//! THE FIX: the proxy's waker lives in its own `OnceLock`, filled INDEPENDENTLY
//! of the proxy's construction, and `install_spawner_with_waker` wires its
//! waker onto whichever proxy already occupies the global slot (upgrade in
//! place — first WAKER wins). So the real waker installed after a plain
//! `install_spawner` takes effect.
//!
//! Band-aid-immune observables (AP#15), all real process facts:
//!   (1) WAKE FIRES — a fire-count incremented by the REAL waker closure, once
//!       per worker-thread `main_thread_post` (not a return value, not a flag
//!       production code sets). Pre-fix this stays 0 (the waker is on the
//!       dropped proxy) → RED.
//!   (2) FIFO GROUND TRUTH — the ordered run-buffer of payloads the
//!       wake-driven drains executed equals `[0..POSTS]` exactly. Pre-fix the
//!       jobs sit undrained (no wake → no drain) so the buffer is empty → RED.
//!
//! AP#18 revert-replay: revert the `install_proxy_with_waker` upgrade (back to
//! first-install-wins `install_proxy(MainThreadProxy::with_waker(..))`) → the
//! real waker is dropped, fires == 0, RED.
//!
//! SINGLE TEST PER PROCESS: the proxy global is first-install-wins; nextest's
//! process-per-test isolation gives each `#[test]` a fresh `OnceLock`. Under
//! libtest run with `--test-threads=1`.

use openapp_async::{
    drain_main_thread_queue, install_spawner, install_spawner_with_waker, main_thread_post,
    noop_spawner, LocalBoxFuture, Spawner,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

const POSTS: usize = 10;

/// Minimal `Spawner` — `install_spawner` needs SOME `Arc<dyn Spawner>` to also
/// pin the waker-less `MainThreadProxy` this witness upgrades. The `spawn_*`
/// methods are never called (only the proxy/queue/waker path is tested).
struct QueueOnlySpawner;
impl Spawner for QueueOnlySpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        unreachable!("A5-20 waker-upgrade witness never spawns a future");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("A5-20 waker-upgrade witness never spawns a closure");
    }
}

#[test]
fn waker_installed_after_plain_install_spawner_still_fires() {
    // 1. A stray PLAIN install_spawner FIRST — pins a waker-less proxy in the
    //    first-install-wins global slot (the pre-`WidgetApp::new` footgun).
    install_spawner(Arc::new(QueueOnlySpawner));

    // 2. The runtime LATER installs its real main-thread waker (the shape
    //    WidgetApp::new uses). Post-fix this UPGRADES the already-pinned
    //    waker-less proxy in place.
    let fires = Arc::new(AtomicUsize::new(0));
    let ran: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let fires = fires.clone();
        install_spawner_with_waker(noop_spawner(), move || {
            fires.fetch_add(1, Ordering::SeqCst);
            // Drain on the firing thread — the same contract-bend the sibling
            // `install_spawner_with_waker_seam` witness documents: the queue is
            // the `Send + Sync` proxy and the jobs here are thread-agnostic.
            drain_main_thread_queue();
        });
    }

    // 3. Post POSTS jobs from a WORKER thread (the §13.3 worker→main hop). Each
    //    post must fire the UPGRADED waker synchronously after enqueuing.
    {
        let ran = ran.clone();
        thread::spawn(move || {
            for i in 0..POSTS {
                let ran = ran.clone();
                main_thread_post(move || {
                    ran.lock().unwrap().push(i);
                });
            }
        })
        .join()
        .expect("worker thread panicked");
    }

    // (1) The waker installed AFTER the plain install_spawner FIRED — once per
    //     post. Pre-fix it is stranded on the dropped proxy → 0.
    assert_eq!(
        fires.load(Ordering::SeqCst),
        POSTS,
        "A5-20: a real waker installed by install_spawner_with_waker AFTER a \
         plain install_spawner must still fire (the waker-less proxy is \
         upgraded in place, not left pinned wake-less)"
    );

    // (2) FIFO ground truth: the wake-driven drains ran every posted job
    //     exactly once, in order. Pre-fix nothing wakes → nothing drains.
    let ran_now = ran.lock().unwrap().clone();
    let expected: Vec<usize> = (0..POSTS).collect();
    assert_eq!(
        ran_now, expected,
        "the upgraded waker's drains must run every posted job exactly once, \
         FIFO — a stranded (never-woken) queue leaves this empty"
    );
}
