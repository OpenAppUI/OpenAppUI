//! Phase 7.4 · C2 WITNESS W7 — a `fetch(...).await` RESUMES on the install
//! thread (the `!Send` invariant, net-specialized; ARCHITECTURE.md §13.2/§13.5).
//!
//! A `spawn_local`-ed task awaits `fetch` over a `file://` URL. The transfer
//! runs OFF the install thread (`unblock` → `spawn_blocking` = a real thread
//! hop, reading the file off-main), and the code AFTER the `.await` captures
//! `thread::current().id()`. The load-bearing assertion is the resume identity:
//! the post-await id == the install id.
//!
//! This composes `unblock` and introduces no new wake mechanism, so the
//! cross-thread WAKE itself is delegated to the openapp-async C1 W6 real-spawner
//! arm; under this manual-drive spawner the drive loop re-polls on a timer.
//! W7's assertion — WHERE resumption happens — is sound regardless of
//! eager-vs-woken completion. Singleton worker + `shared_lock` (`--test-threads=1`).

use std::cell::RefCell;
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_net::{fetch, Request};

// ----- thread + serialization harness (mirrors the openapp-async seams) ------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer (none
    // dereferences it), so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

thread_local! {
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

/// Enqueues `spawn_local` futures onto the install thread (the test drives them)
/// and runs `spawn_blocking` as a REAL thread hop so `fetch`'s transfer runs
/// genuinely off-thread.
struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        PENDING.with(|q| q.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

fn drive_pending_to_completion() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        drain_main_thread_queue();
        let mut fut = match PENDING.with(|q| q.borrow_mut().pop()) {
            Some(f) => f,
            None => return,
        };
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(()) => return,
            Poll::Pending => {
                PENDING.with(|q| q.borrow_mut().push(fut));
                if Instant::now() >= deadline {
                    panic!("fetch future never resumed within the deadline");
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

// ----- the witness ----------------------------------------------------------

#[test]
fn fetch_await_resumes_on_the_install_thread() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // A hermetic file:// target (transfer runs off-thread; success is incidental
    // — the witness pins WHERE the await resumes, not the Ok-ness).
    let mut tmp = tempfile::NamedTempFile::new().expect("temp file");
    tmp.write_all(b"resume-witness").expect("write temp bytes");
    let url = url::Url::from_file_path(tmp.path())
        .expect("absolute path -> file url")
        .to_string();

    let (resume_id, install_id) = with_main_thread(move || {
        let install = thread::current().id();
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        let resume_slot = Arc::new(Mutex::new(None::<ThreadId>));
        let rs = Arc::clone(&resume_slot);

        drop(spawn_local(async move {
            let _ = fetch(Request::get(url)).await;
            // POST-AWAIT: runs wherever the `!Send` future is RESUMED.
            *rs.lock().expect("resume_slot poisoned") = Some(thread::current().id());
        }));

        drive_pending_to_completion();

        let resume = *resume_slot.lock().expect("resume_slot poisoned");
        (resume, install)
    });

    let resume = resume_id.expect("post-await code never ran (the fetch future never resumed)");
    assert_eq!(
        resume, install_id,
        "a fetch(...).await MUST resume ON the install thread (the !Send invariant, §13.5)"
    );
}
