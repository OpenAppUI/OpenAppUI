//! GREEN characterization pin — `install_spawner` / `install_spawner_with_waker`
//! double-install semantics.
//!
//! # Why this is a pin and NOT a RED witness
//!
//! The wave-4 sweep filed this as a LOW defect ("proxy is first-wins, spawner is
//! last-wins — a silent asymmetry"). On checking the source I disagree with
//! calling it a defect at all: `lib.rs:230-236` documents the asymmetry
//! *precisely*, including the consequence, before the function it describes:
//!
//! > The proxy slot is a first-install-wins `OnceLock`: the runtime must pick
//! > ONE install variant at startup. A later call of either variant leaves the
//! > originally installed proxy (and its waker) in place; only the thread-local
//! > `Spawner` slot is re-recorded.
//!
//! The code matches that sentence exactly. There is no contract contradiction, no
//! unenforced invariant, and no input that produces silent wrong data — a
//! double-install is a startup-configuration mistake whose documented outcome is
//! the one that happens. Writing a RED that asserts "both slots must agree", or
//! "a discarded install must log", would be asserting a design I invented rather
//! than a contract the framework broke — the "invented forms" the house AP#15
//! guidance rules out.
//!
//! What IS worth having is a regression pin, because the asymmetry is surprising
//! enough that someone could "fix" one slot's semantics without noticing it is
//! load-bearing for the other. That is what this file is: it locks the documented
//! behaviour of BOTH slots so a change to either is a deliberate, visible one.
//!
//! If the owner decides the silence should go, the hardening is a diagnostic on
//! the ignored second install (openapp-trace is already a dependency) — at which
//! point this pin's `b_*` test is the thing to update, and it will say so loudly.
//!
//! Run with `--test-threads=1` (the `Spawner` slot is main-thread-only).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openapp_async::{
    drain_main_thread_queue, install_spawner, install_spawner_with_waker, main_thread_post,
    LocalBoxFuture, Spawner,
};

// w4-02: the one shared worker.
use openapp_test_worker::on_main as with_main_thread;

/// A spawner that records which instance received each `spawn_local`.
struct TaggedSpawner {
    tag: &'static str,
    hits: Arc<Mutex<Vec<&'static str>>>,
}

impl Spawner for TaggedSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        self.hits.lock().expect("hits poisoned").push(self.tag);
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        work();
    }
}

/// **PIN (A).** The thread-local `Spawner` slot is **last-install-wins**: a
/// second install re-records it, so subsequent `spawn_local` calls route to the
/// newest spawner.
#[test]
fn a_spawner_slot_is_last_install_wins() {
    let hits = with_main_thread(|| {
        let hits = Arc::new(Mutex::new(Vec::new()));
        install_spawner(Arc::new(TaggedSpawner {
            tag: "first",
            hits: hits.clone(),
        }));
        // w5-99: the handle is unarmed (no cancel_on_drop) — dropping it detaches the task; said explicitly.
        drop(openapp_async::spawn_local(async {}));
        install_spawner(Arc::new(TaggedSpawner {
            tag: "second",
            hits: hits.clone(),
        }));
        drop(openapp_async::spawn_local(async {}));
        hits.lock().expect("hits poisoned").clone()
    });

    assert_eq!(
        hits,
        vec!["first", "second"],
        "the Spawner slot is re-recorded by a second install (documented at \
         lib.rs:230-236), so the newest spawner receives subsequent spawns"
    );
}

/// **PIN (B).** The `MainThreadProxy` slot is first-install-wins, but its WAKER
/// is filled independently (A5-20, `lib.rs` `install_spawner` /
/// `install_spawner_with_waker`): a later `install_spawner_with_waker` UPGRADES
/// the waker-less proxy a prior `install_spawner` pinned, and the FIRST waker
/// wins — a third install's waker is ignored.
#[test]
fn b_a_later_waker_upgrades_a_wakerless_proxy_and_the_first_waker_wins() {
    let (first_waker, third_waker) = with_main_thread(|| {
        // First install: no waker.
        install_spawner(Arc::new(TaggedSpawner {
            tag: "first",
            hits: Arc::new(Mutex::new(Vec::new())),
        }));

        // Second install, WITH a waker: it upgrades the proxy in place.
        static FIRST_WAKER: AtomicUsize = AtomicUsize::new(0);
        static THIRD_WAKER: AtomicUsize = AtomicUsize::new(0);
        FIRST_WAKER.store(0, Ordering::SeqCst);
        THIRD_WAKER.store(0, Ordering::SeqCst);
        install_spawner_with_waker(
            Arc::new(TaggedSpawner {
                tag: "second",
                hits: Arc::new(Mutex::new(Vec::new())),
            }),
            || {
                FIRST_WAKER.fetch_add(1, Ordering::SeqCst);
            },
        );
        // Third install, with ANOTHER waker: the first waker keeps the slot.
        install_spawner_with_waker(
            Arc::new(TaggedSpawner {
                tag: "third",
                hits: Arc::new(Mutex::new(Vec::new())),
            }),
            || {
                THIRD_WAKER.fetch_add(1, Ordering::SeqCst);
            },
        );

        // A post is what signals the event loop through the proxy's waker.
        main_thread_post(|| {});
        drain_main_thread_queue();
        (
            FIRST_WAKER.load(Ordering::SeqCst),
            THIRD_WAKER.load(Ordering::SeqCst),
        )
    });

    assert_eq!(
        (first_waker, third_waker),
        (1, 0),
        "A5-20: the first waker upgrades the waker-less proxy and is called on a post; \
         a later waker is ignored (first waker wins) — lib.rs install_spawner_with_waker"
    );
}
