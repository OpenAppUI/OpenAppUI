//! phase7.4 airtight covC — coverage: url_image_state DEDUP under a REAL
//! (non-noop) worker-thread spawner + a barrier-blocked FAKE `HttpClient`.
//!
//! The existing dedup witness (`loader_dedup_one_fetch_per_key.rs`) proves
//! "two same-key requests ⇒ exactly one `execute`" only on the SYNCHRONOUS
//! `noop_spawner` path, where `spawn_blocking` runs the fetch inline on the
//! caller thread — so the second request is issued only AFTER the first fetch
//! has already returned. That does not exercise the argument the loader's
//! rustdoc actually makes: the dedup is *map presence on the single-threaded
//! registry*, so a second same-key request dedups even while the first fetch is
//! genuinely IN FLIGHT on another thread.
//!
//! This witness installs a REAL [`Spawner`] whose `spawn_blocking` runs the
//! closure on a fresh OS thread, and a FAKE `HttpClient` whose `execute` BLOCKS
//! on a gate. So request #1's `execute` is provably mid-flight (blocked, count
//! already incremented) on a worker thread at the instant request #2 is issued
//! on the main thread. Request #2 must still dedup ⇒ exactly ONE `execute`.
//!
//! ## Band-aid-immune / production-symbol
//!
//! The observable is a REAL `Arc<AtomicUsize>` incremented inside the injected
//! client's `execute` (loader_support::FakeClient) — not a return value, not a
//! trace proxy, not a source string. The registry-length reads the production
//! `url_image_registry_len_for_test`.
//!
//! ## AP#18 revert-replay
//!
//! Delete the map-presence early-return in the internal `signal_for` (always insert +
//! kick): request #2 then spawns a SECOND worker thread whose `execute`
//! increments the shared count to 2. Both blocked executes are released by the
//! broadcast gate and joined, so the FINAL `assert count == 1` reads 2 → RED
//! (no hang — the gate releases every waiter).

#[allow(unused_imports)]
use crate::loader_support;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_async::{LocalBoxFuture, Spawner};
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_widgets::url_image_loader::{
    url_image_registry_len_for_test, url_image_state, UrlImageState,
};

/// A REAL worker-thread `Spawner`: `spawn_blocking` runs the closure on a fresh
/// OS thread (the genuine "off the main thread" hop `noop_spawner` skips) and
/// retains its `JoinHandle` so the test can join deterministically after the
/// gate opens — no sleep, no poll-race. `spawn_local` is never used by the
/// loader (it routes through `spawn_blocking`), so it is unreachable here.
struct ThreadSpawner {
    handles: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Spawner for ThreadSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        unreachable!("the url image loader never spawns a !Send future");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        let handle = std::thread::Builder::new()
            .name("covC-loader-real-worker".into())
            .spawn(work)
            .expect("spawn real worker thread");
        self.handles
            .lock()
            .expect("handles mutex poisoned")
            .push(handle);
    }
}

/// A broadcast gate: the FAKE client's `execute` records that it reached the
/// gate (`started`) then blocks until `open`; the main thread waits for the
/// first `started`, issues the dedup request, then opens the gate for EVERY
/// blocked execute at once (so a buggy second execute cannot deadlock the join).
struct Gate {
    started: usize,
    open: bool,
}

#[test]
fn same_key_dedups_while_first_execute_is_in_flight() {
    on_main(|| {
        let handles: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        openapp_async::install_spawner(Arc::new(ThreadSpawner {
            handles: Arc::clone(&handles),
        }));

        let gate = Arc::new((
            Mutex::new(Gate {
                started: 0,
                open: false,
            }),
            Condvar::new(),
        ));
        let png = sample_png_bytes(4, 6, [10, 20, 30, 255]);

        // The injected client's `execute` (which increments the shared count via
        // FakeClient) records arrival at the gate and blocks until released.
        let calls = {
            let gate = Arc::clone(&gate);
            install_fake_client(move |_req| {
                let (lock, cvar) = &*gate;
                let mut g = lock.lock().expect("gate poisoned");
                g.started += 1;
                cvar.notify_all(); // wake the main thread waiting on `started`
                while !g.open {
                    g = cvar.wait(g).expect("gate wait poisoned");
                }
                drop(g);
                ok_body(png.clone())
            })
        };

        let src = ImageSource::Url(url::Url::parse("https://img.example/a.png").expect("url"));

        // Request #1 kicks a fetch onto a REAL worker thread; its `execute`
        // blocks at the gate with the count already incremented.
        let _ = url_image_state(&src);

        // Wait until request #1's execute is provably in flight (blocked at the
        // gate) BEFORE issuing request #2.
        {
            let (lock, cvar) = &*gate;
            let mut g = lock.lock().expect("gate poisoned");
            while g.started < 1 {
                g = cvar.wait(g).expect("gate wait poisoned");
            }
        }

        // Request #2 for the SAME key, issued while #1's fetch is mid-flight on
        // the worker thread. Map presence must dedup it — no second kick.
        let _ = url_image_state(&src);

        // In-flight dedup snapshot (best-effort — always 1 on the correct tree,
        // where only one execute ever runs).
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "while request #1's execute is blocked in-flight, request #2 must not have kicked a \
             second execute"
        );
        assert_eq!(
            url_image_registry_len_for_test(),
            1,
            "both same-key handles back a single registry entry"
        );

        // Open the gate for every blocked execute, then JOIN each spawned worker
        // (each finishes its execute + posts `arrive`). A buggy second execute
        // (no dedup) also unblocks here, so the join never deadlocks.
        {
            let (lock, cvar) = &*gate;
            let mut g = lock.lock().expect("gate poisoned");
            g.open = true;
            cvar.notify_all();
        }
        let joined: Vec<JoinHandle<()>> = handles
            .lock()
            .expect("handles mutex poisoned")
            .drain(..)
            .collect();
        for h in joined {
            h.join().expect("worker thread panicked");
        }

        // Drain the worker→main `arrive` hop: decode + set Ready.
        openapp_async::drain_main_thread_queue();

        // FINAL band-aid-immune observable: exactly ONE execute total. Under the
        // AP#18 revert (no dedup), request #2's worker also ran `execute` and
        // this reads 2 → RED.
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "dedup: two same-key requests must fetch EXACTLY once even under a real worker-thread \
             spawner with the first fetch held in flight"
        );

        // Both requests resolve the same cell → Ready after the single arrival.
        assert!(
            matches!(url_image_state(&src), UrlImageState::Ready(_)),
            "the shared cell is Ready after the single arrival"
        );
    });
}
