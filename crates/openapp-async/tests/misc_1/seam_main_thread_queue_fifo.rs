//! E5 WITNESS — post() enqueues FIFO-per-thread; drain_main_thread_queue() runs
//! every closure on the main thread in order.
//! Card: P5.0.6 (docs/build/phase5.0/p5-0-06-main-thread-queue-and-drain.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Observable: a shared Mutex<Vec<u32>> the drained closures push into + the
//! ThreadId each ran on. Band-aid-immune (AP#15): a real ordered buffer +
//! process-level thread identity, NOT a return value of post/drain, NOT a bool
//! flag the code-under-test flips, NOT a trace event / NextWake proxy.
//!
//!   - A band-aid that runs the closure inline at `post` time (skipping the
//!     queue) is caught by the post-must-DEFER assertion (the vec is EMPTY
//!     before `drain`).
//!   - A band-aid that runs the closures off the main thread is caught by the
//!     per-closure `assert_eq!(current().id(), main_id)`.
//!   - A band-aid that reorders is caught by the exact `[0,1,2,3,4]` equality.
//!   The three together require the genuine FIFO-queue-then-drain-on-main wiring.
//!
//! is_red = false — compile-then-behave. The `post`/`drain` BODIES this witness
//! exercises do not exist until P5.0.6 lands; before it the assertions cannot
//! even compile (no body), so there is no RED runtime state to drive first.
//! Authored at execution against P5.0.6's real post/drain bodies (greenfield).
//!
//! RUN with `--test-threads=1`: `install_spawner` writes the process-global
//! `MainThreadProxy` `OnceLock` (first install wins); serializing keeps the test
//! and any sibling from racing on that shared global slot.

use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_post, Spawner};
use std::sync::{Arc, Mutex};

// Local minimal Spawner — P5.0.6 depends on P5.0.1 only, NOT on P5.0.3's
// reference spawners. `install_spawner` needs SOME `Arc<dyn Spawner>` to install
// the `MainThreadProxy` this witness exercises; this card supplies a trivial
// in-test one so the witness has no dependency on the (sibling-independent)
// reference-spawner card. The `spawn_*` methods are never called by this witness
// — only the `MainThreadProxy` / queue path is under test.
struct TestSpawner;
impl Spawner for TestSpawner {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {
        unreachable!("queue witness never spawns");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("queue witness never spawns");
    }
}

#[test]
fn single_thread_post_then_drain_is_fifo_on_main_thread() {
    install_spawner(Arc::new(TestSpawner)); // also installs the MainThreadProxy
    let log = Arc::new(Mutex::new(Vec::<u32>::new()));
    let main_id = std::thread::current().id();

    for i in 0..5u32 {
        let log = log.clone();
        main_thread_post(move || {
            assert_eq!(
                std::thread::current().id(),
                main_id,
                "must run on main thread"
            );
            log.lock().unwrap().push(i);
        });
    }
    // Nothing ran yet (deferred to drain):
    assert!(
        log.lock().unwrap().is_empty(),
        "post must DEFER, not run inline"
    );

    drain_main_thread_queue(); // runs all 5 on the main thread, FIFO
    assert_eq!(
        *log.lock().unwrap(),
        vec![0, 1, 2, 3, 4],
        "FIFO order on the main thread"
    );
}
