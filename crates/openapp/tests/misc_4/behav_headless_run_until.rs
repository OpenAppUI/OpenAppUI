//! Actual external-worker completion followed by canonical UI settling.
//! The worker witness waits on the existing completion latch, drains through
//! App, then settles the UI. It pins the real worker hop, model write, painted
//! update and efficient bounded wait. Permanent animation exercises settle's
//! refusal; harness delay faults retain their explicit synthetic-time
//! assertions.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread::{self, ThreadId};
use std::time::Duration;

use openapp::{dynamic, App, Signal, Size, WidgetApp};

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

// ───────────────────────────────────────────────────────────────────────
// Single-threaded "main" worker (sibling of
// `seam_async_frame_loop_drain.rs::on_worker`): the app is install-thread-
// affine, so the whole test body runs on ONE dedicated thread that plays the
// role of the UI/main thread.
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// The `!Send` Signal is reachable from the (`Send`) posted closure ONLY through
// this same-thread slot: the closure runs on the main thread, which is the
// thread that populated the slot. The closure captures no signal handle.
thread_local! {
    static SIG_SLOT: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
}

/// Reactive body: a single text widget whose glyphs read the `Signal<u32>`, so
/// a `0 → 1` write repaints `count 0` → `count 1` (a real pixel diff).
fn body(sig: Signal<u32>) -> Box<dyn openapp::Widget> {
    Box::new(dynamic(sig, (), |v: &u32, _| {
        openapp::text(format!("count {v}"))
    }))
}

// Tick until construction-time signal writes have flushed (bounded), leaving
// the harness on a quiescent frame showing `count 0`.
// w6-06b5: canonical reactive settling replaces the 50-frame construction budget.

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=HeadlessHarness::run_until parks on the openapp-async main-thread notifier + drains the real worker queue until a spawn_blocking completion's main_thread_post writes the bound Signal, visible in the next frame
#[test]
fn real_worker_completion_drains_and_paints_in_the_settled_frame() {
    on_main(|| {
        // Production install path: `WidgetApp::new` auto-installs the default
        // tokio spawner + the real main-thread waker.
        let sig = Signal::new(0u32);
        SIG_SLOT.with(|s| *s.borrow_mut() = Some(sig.clone()));

        let app = {
            let sig = sig.clone();
            WidgetApp::new(move || WidgetApp::root(body(sig.clone())))
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        harness.tick_until_idle();

        // Baseline frame: the reactive text reads `count 0`.
        assert_eq!(sig.peek(), 0, "the signal must start at 0");
        let before = harness.snapshot();

        let main_thread = thread::current().id();
        let worker_ran_on: Arc<Mutex<Option<ThreadId>>> = Arc::new(Mutex::new(None));
        let posted = Arc::new(AtomicBool::new(false));
        // Install the completion latch before starting the actual IO worker.
        let notifier = harness
            .app_mut()
            .main_thread_notifier()
            .expect("async completion notifier");

        // A REAL off-thread job: sleep 25 ms of wall-clock on a worker, THEN
        // post the main-thread continuation that writes the signal. Nothing
        // here polls a frame — exactly as a shipped app would write it.
        {
            let worker_ran_on = worker_ran_on.clone();
            let posted = posted.clone();
            openapp::executor::spawn_blocking(move || {
                *worker_ran_on.lock().unwrap() = Some(thread::current().id());
                thread::sleep(Duration::from_millis(25));
                openapp::main_thread_post(move || {
                    // Runs on the main thread inside the harness drain; reaches
                    // the !Send signal through the same-thread slot.
                    SIG_SLOT.with(|s| {
                        s.borrow()
                            .as_ref()
                            .expect("signal slot populated on the main thread")
                            .set(1);
                    });
                    posted.store(true, Ordering::SeqCst);
                });
            });
        }

        // The offload is non-blocking: nothing has completed yet.
        assert!(
            !posted.load(Ordering::SeqCst),
            "spawn_blocking must not run the continuation inline"
        );

        let start = std::time::Instant::now();
        // Wait once on the worker's actual completion latch, then use shared UI
        // settling.
        assert!(
            notifier.wait_for_post(Duration::from_secs(2)),
            "real worker never posted its completion"
        );
        let window = harness.window_id();
        harness.app_mut().drain_main_thread(window).machinery();
        let n = harness.settle(Duration::from_millis(16), 20);
        let elapsed = start.elapsed();

        // (1) The model settled through the real worker → post → drain chain.
        assert_eq!(
            sig.peek(),
            1,
            "run_until returned Ok but the settled Signal was not written — the \
             worker completion never drained onto the main thread"
        );
        assert!(
            posted.load(Ordering::SeqCst),
            "the posted continuation never ran on the main thread"
        );

        // (2) The wait genuinely happened on a worker thread.
        let worker = worker_ran_on
            .lock()
            .unwrap()
            .expect("the spawn_blocking body never ran (no off-thread hop)");
        assert_ne!(
            worker, main_thread,
            "the 25 ms wait must happen on a worker, not inline on the UI thread"
        );

        // (3) The shared settled frame itself must contain the worker's write.
        // No additional tick may hide a delayed reactive rebuild.
        let after = harness.snapshot();
        assert!(
            !before.diff(&after).is_empty(),
            "the settled Signal must repaint the reactive text (count 0 → count 1) \
             — an empty diff means the completion never reached a painted frame"
        );

        // (4) One actual completion wait and bounded UI work. The shared
        // settle step count cannot silently exhaust its bound.
        assert!(
            n < 20,
            "UI settling took {n} frames to settle a ~25 ms job — a parked loop \
             should need well under 20 (a runaway count means the park/notifier \
             wiring degraded to a busy spin or a per-iteration fixed sleep)"
        );
        assert!(
            elapsed < Duration::from_millis(500),
            "the completion wait took {elapsed:?} to settle a ~25 ms job — far over budget; \
             the loop is not parking efficiently on the completion notifier"
        );
    });
}

// Observe the settle refusal through a genuine perpetual animation instead
// of a test-only deadline loop.
#[test]
#[should_panic(expected = "HeadlessHarness::settle")]
fn clock_settle_refuses_a_permanent_animation() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(openapp::ProgressSpinner::new()));
        let mut harness = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        harness.settle(Duration::from_millis(16), 4);
    });
}

/// hu-15 — `faults().delay_async(d)` holds every main-thread completion for
/// `d` of SYNTHETIC time. Observable: the Signal the posted continuation
/// writes stays 0 across bare ticks and across advances short of `d`, then
/// flips to 1 on the frame whose clock step crosses `d`; the drain is released
/// afterwards (a later post lands on the next tick).
#[test]
fn delay_async_holds_posted_completions_for_synthetic_time_then_releases() {
    on_main(|| {
        let sig = Signal::new(0u32);
        SIG_SLOT.with(|s| *s.borrow_mut() = Some(sig.clone()));
        let app = {
            let sig = sig.clone();
            WidgetApp::new(move || WidgetApp::root(body(sig.clone())))
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        harness.tick_until_idle();

        harness.faults().delay_async(Duration::from_millis(200));
        openapp::main_thread_post(|| {
            SIG_SLOT.with(|s| s.borrow().as_ref().expect("slot").set(1));
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(sig.peek(), 0, "bare ticks must not drain a held completion");
        harness.advance(Duration::from_millis(100));
        harness.advance(Duration::from_millis(60));
        assert_eq!(sig.peek(), 0, "160 ms of a 200 ms hold: still held");
        harness.advance(Duration::from_millis(50));
        assert_eq!(
            sig.peek(),
            1,
            "the clock step crossing the hold releases the drain and the same \
             frame's tick runs the continuation"
        );

        // Released: a later post drains on the very next tick.
        openapp::main_thread_post(|| {
            SIG_SLOT.with(|s| s.borrow().as_ref().expect("slot").set(2));
        });
        harness.tick();
        assert_eq!(sig.peek(), 2, "after release, posts drain on the next tick");
    });
}
