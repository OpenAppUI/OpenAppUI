//! One process-local worker for thread-affine tests.
//!
//! Every caller shares the same worker and receives its closure's result or
//! original panic payload. The worker is a background test thread; native
//! main-thread probes retain their own harness. Platform-specific setup belongs
//! in a thin caller adapter, keeping this leaf independent of framework crates.

#![forbid(unsafe_code)]

/// Declared reset ownership and guarded execution for test state.
pub mod reset_registry;

use std::any::Any;
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;

type Job = Box<dyn FnOnce() + Send + 'static>;
type JobResult = Box<dyn Any + Send>;
type ReturningJob = Box<dyn FnOnce() -> JobResult + Send>;

// Twenty-two existing signal-test workers request 32 MiB for deep graphs; the
// soak worker requests 4 MiB. Preserve the largest observed stack requirement
// when consolidating their queues (reserved address space, not eagerly used RAM).
const WORKER_STACK_SIZE: usize = 32 * 1024 * 1024;

fn worker_sender() -> &'static Mutex<mpsc::Sender<Job>> {
    static SENDER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        thread::Builder::new()
            // The headless harness recognizes "worker" and does not mistake
            // this name for the test name forwarded by its caller adapter.
            .name("openapp-test-worker".into())
            .stack_size(WORKER_STACK_SIZE)
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    job();
                }
            })
            .expect("spawn shared OpenApp test worker");
        Mutex::new(sender)
    })
}

/// Run `f` on the shared worker and return its result on the calling thread.
///
/// Panics resume on the caller with their original payload; the worker remains
/// available for later jobs. Call from the test's calling thread, as in the
/// existing singleton-worker harnesses: a synchronous call from inside a worker
/// job would wait on that same occupied queue.
///
/// ```
/// assert_eq!(openapp_test_worker::on_main(|| 2 + 3), 5);
/// ```
pub fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let result = run_on_worker(Box::new(move || -> JobResult { Box::new(f()) }));
    *result.downcast::<R>().expect("worker result type mismatch")
}

// Every test closure has a distinct F. Keep channel management, unwinding and
// queue synchronization out of the generic adapter so rustc compiles this body
// once in this crate, rather than again for each closure in every test binary.
#[inline(never)]
fn run_on_worker(f: ReturningJob) -> JobResult {
    let (done_sender, done_receiver) = mpsc::channel::<thread::Result<JobResult>>();
    let job: Job = Box::new(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        let _ = done_sender.send(result);
    });
    {
        let sender = worker_sender()
            .lock()
            .expect("worker sender mutex poisoned");
        sender.send(job).expect("worker thread vanished");
    }
    match done_receiver.recv().expect("worker dropped result channel") {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::on_main;
    use std::cell::Cell;
    use std::sync::mpsc;
    use std::thread::{self, ThreadId};

    struct DropReport(mpsc::Sender<ThreadId>);

    impl Drop for DropReport {
        fn drop(&mut self) {
            let _ = self.0.send(thread::current().id());
        }
    }

    #[test]
    fn returns_zero_sized_and_non_sync_send_values() {
        on_main(|| ());
        assert_eq!(on_main(|| Cell::new(42)).get(), 42);
    }

    #[test]
    fn moves_owned_results_without_cloning() {
        struct Owned(Vec<u8>);
        let captured = Owned(vec![1, 2, 3]);
        let result = on_main(move || captured);
        assert_eq!(result.0, vec![1, 2, 3]);
    }

    #[test]
    fn drops_closure_captures_on_worker() {
        let (sender, receiver) = mpsc::channel();
        let captured = DropReport(sender);
        let worker = on_main(move || {
            drop(captured);
            thread::current().id()
        });
        assert_ne!(worker, thread::current().id());
        assert_eq!(receiver.into_iter().collect::<Vec<_>>(), vec![worker]);
    }

    #[test]
    fn drops_returned_values_on_calling_thread() {
        let (sender, receiver) = mpsc::channel();
        let value = on_main(move || DropReport(sender));
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        drop(value);
        assert_eq!(
            receiver.into_iter().collect::<Vec<_>>(),
            vec![thread::current().id()]
        );
    }

    #[test]
    fn resumes_original_panic_payload_and_reuses_worker() {
        #[derive(Debug, PartialEq)]
        struct PanicMarker(u64);
        let worker = on_main(|| thread::current().id());
        let panic = std::panic::catch_unwind(|| {
            on_main::<(), _>(|| std::panic::panic_any(PanicMarker(73)));
        })
        .expect_err("worker panic must resume on caller");
        assert_eq!(
            *panic
                .downcast::<PanicMarker>()
                .expect("original panic type"),
            PanicMarker(73)
        );
        assert_eq!(on_main(|| thread::current().id()), worker);
    }

    #[test]
    fn concurrent_callers_receive_their_own_typed_results() {
        let numbers = thread::spawn(|| {
            (0..16)
                .map(|n| on_main(move || (n * 2, thread::current().id())))
                .collect::<Vec<_>>()
        });
        let strings = thread::spawn(|| {
            (0..16)
                .map(|n| on_main(move || (format!("result-{n}"), thread::current().id())))
                .collect::<Vec<_>>()
        });
        let cells = thread::spawn(|| {
            (0..16)
                .map(|n| on_main(move || (Cell::new(n), thread::current().id())))
                .collect::<Vec<_>>()
        });
        let numbers = numbers.join().expect("number caller");
        let strings = strings.join().expect("string caller");
        let cells = cells.join().expect("cell caller");
        let worker = numbers[0].1;
        for n in 0..16 {
            assert_eq!(numbers[n], (n * 2, worker));
            assert_eq!(strings[n], (format!("result-{n}"), worker));
            assert_eq!((cells[n].0.get(), cells[n].1), (n, worker));
        }
    }
}
