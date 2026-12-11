//! ASYNC-AUDIT-FIX WITNESS (finding A2, docs/openapp-async-deficiency.md) —
//! the openapp-async main-thread queue is ACTUALLY WIRED into the widget
//! frame loop: a worker-thread `main_thread_post` runs during the next
//! frame, on the main thread, via `Runtime::tick`'s top-of-frame
//! `openapp_async::try_drain_main_thread_queue()` (ARCH §13.3 "the same
//! slot that drains queued widget drops (§12)"); the pending work flips
//! `WidgetApp::about_to_wait` to `NextWake::Soon` (the ARCH §12.2
//! one-state wake path); and the §13.2/§13.3 canonical `spawn_local` →
//! `spawn_blocking` → `main_thread_post` composition completes ACROSS
//! FRAMES over the production `openapp::WidgetApp` + `with_spawner`
//! install path.
//!
//! RED STATE (verified by inspection 2026-06-10 against commit 6127d37):
//! against the unwired tree this file did not compile
//! (`WidgetApp::with_spawner` E0599, `openapp::main_thread_post` E0425);
//! with only the umbrella re-exports landed it would COMPILE but FAIL —
//! `openapp-widget` had no openapp-async edge, `Runtime::tick` contained
//! no drain call, and `about_to_wait` never consulted the queue, so the
//! posted closure would sit enqueued forever and `about_to_wait` would
//! answer `Idle`. NOTE: the authoring sandbox cannot build this crate
//! (winit macOS pin + skia prebuilt fetch); the red/green flip is
//! validated by the macOS CI run, not by an in-sandbox execution.
//!
//! Band-aid-immune observables (AP#15):
//!   - POST DEFERS: the worker's posted closure has NOT run before the
//!     next `tick` (post never runs inline);
//!   - WAKE DECISION: with the post queued, `App::about_to_wait` answers
//!     `NextWake::Soon` — the headless stand-in for the woken event loop
//!     scheduling a frame (the real winit unpark via
//!     `openapp_platform::wake_event_loop` is not reachable headless and
//!     is flagged for macOS CI / manual smoke);
//!   - DRAIN RUNS REAL WORK ON THE MAIN THREAD: the closure's captured
//!     `ThreadId` equals the harness (install) thread and differs from
//!     the posting worker's;
//!   - CROSS-FRAME RESUME: the canonical composition's post-await code
//!     runs on the install thread with the worker-computed value intact
//!     (42), needing MULTIPLE ticks (enqueue → first poll → worker hop →
//!     posted wake → re-poll at a LATER drain) — pinned by requiring the
//!     completion tick index to be ≥ 1 frame after the spawn tick.
//!
//! Threading discipline (ARCH §4.3): every test body routes through the
//! file's singleton worker (`on_worker`) — `WidgetApp::new` constructs
//! `SignalScope`s, and openapp-async's spawner slot + drain contract are
//! install-thread-affine. SHARED-PROCESS NOTE: the openapp-async proxy
//! global is first-install-wins per process; both tests install on the
//! SAME worker thread (`WidgetApp::new`'s default install / the
//! `with_spawner` re-record), which the openapp-async install contract
//! explicitly permits.

#![forbid(unsafe_code)]

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::thread::{self, ThreadId};

use openapp::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, NextWake};

// ───────────────────────────────────────────────────────────────────────
// Single-threaded worker harness (sibling of
// `seam_widget_app_new_auto_installs_default_factories.rs:86-120`; the
// canonical reference is `tests/phase2_textfield_e2e.rs:260-296`).
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

/// Minimal text-only body — no text models, no animations.
fn body() -> Box<dyn openapp::Widget> {
    Box::new(openapp::text("async frame-loop drain witness"))
}

/// Tick until `about_to_wait` settles to `Idle` (construction-time signal
/// writes flushed), bounded. Returns the number of warmup ticks consumed.
fn settle_idle(harness: &mut HeadlessHarness<openapp::WidgetApp>) -> u64 {
    for n in 0..50 {
        if matches!(harness.tick(), NextWake::Idle) {
            return n + 1;
        }
    }
    panic!("harness never settled to NextWake::Idle within 50 warmup ticks");
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=Runtime::tick top-of-frame try_drain_main_thread_queue runs worker main_thread_post closures on the main thread; about_to_wait pending-work OR-arm answers Soon
#[test]
fn worker_main_thread_post_runs_during_next_frame_on_main_thread() {
    on_worker(|| {
        // Production construction path: `openapp::WidgetApp::new`
        // auto-installs the default spawner + the real waker (A2 fix).
        let app = openapp::WidgetApp::new(|| openapp::WidgetApp::root(body()));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 240.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        settle_idle(&mut harness);
        let main_thread = thread::current().id();

        // Worker-thread post (the §13.3 worker→main hop).
        let ran_on: Arc<Mutex<Option<ThreadId>>> = Arc::new(Mutex::new(None));
        let worker_thread = {
            let ran_on = ran_on.clone();
            thread::spawn(move || {
                let me = thread::current().id();
                openapp::main_thread_post(move || {
                    *ran_on.lock().unwrap() = Some(thread::current().id());
                });
                me
            })
            .join()
            .expect("posting worker panicked")
        };
        assert_ne!(worker_thread, main_thread, "the hop must be genuine");

        // (1) POST DEFERS — nothing ran yet (no frame has drained).
        assert!(
            ran_on.lock().unwrap().is_none(),
            "main_thread_post must DEFER: the closure ran before any frame \
             drained the queue (§13.3 'top of next frame' contract)"
        );

        // (2)+(3) WAKE + FRAMELESS DRAIN — on a fully idle app no window
        //     owes a frame, so the woken loop's `about_to_wait` runs the
        //     queued closure RIGHT THERE (the 2026-08-28 starvation fix:
        //     pre-fix it answered `Soon` while the per-window fan-out
        //     selected nobody, so the job starved until an input event).
        //     The closure writes no UI state, so the app settles straight
        //     to `Idle` — zero frames spent on frameless work.
        let wake = App::about_to_wait(harness.app_mut());
        let ran = ran_on.lock().unwrap();
        let ran_thread = ran.expect(
            "the posted closure did not run at the idle-app about_to_wait \
             — the frameless starving-work drain is not wired (2026-08-28 \
             async-repaint stall)",
        );
        assert_eq!(
            ran_thread, main_thread,
            "the worker→main hop must complete ON the main (harness) thread"
        );
        drop(ran);
        assert!(
            matches!(wake, NextWake::Idle),
            "a drained closure that dirtied nothing must not schedule a \
             frame — about_to_wait settles straight to Idle"
        );

        // (4) Queue settles back to Idle — an idle app schedules nothing.
        assert!(
            matches!(App::about_to_wait(harness.app_mut()), NextWake::Idle),
            "after the drain consumed the queue, about_to_wait must settle \
             back to Idle"
        );
    });
}

/// The `!Send` future for the §13.2/§13.3 canonical composition (shape
/// borrowed from openapp-async's own
/// `tests/drive_canonical_composition_tokio.rs`, simplified): first poll
/// hops to a worker via `spawn_blocking`; the worker computes 42 and
/// `main_thread_post`s a closure that delivers the value and wakes the
/// task; the resume records its `ThreadId` + the value and completes.
struct AwaitBlockingResult {
    started: bool,
    waker_slot: Arc<Mutex<Option<Waker>>>,
    result: Arc<Mutex<Option<u32>>>,
    worker_id: Arc<Mutex<Option<ThreadId>>>,
    resume_id: Arc<Mutex<Option<ThreadId>>>,
    got: Arc<Mutex<Option<u32>>>,
    done: Arc<AtomicBool>,
    _not_send: Rc<()>,
}

impl Future for AwaitBlockingResult {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        *self.waker_slot.lock().expect("waker slot poisoned") = Some(cx.waker().clone());
        if !self.started {
            self.started = true;
            let waker_slot = self.waker_slot.clone();
            let result = self.result.clone();
            let worker_id = self.worker_id.clone();
            openapp::executor::spawn_blocking(move || {
                *worker_id.lock().expect("worker id poisoned") = Some(thread::current().id());
                let v: u32 = 6 * 7;
                openapp::main_thread_post(move || {
                    *result.lock().expect("result poisoned") = Some(v);
                    if let Some(w) = waker_slot.lock().expect("waker slot poisoned").take() {
                        w.wake();
                    }
                });
            });
            return Poll::Pending;
        }
        if let Some(v) = self.result.lock().expect("result poisoned").take() {
            *self.resume_id.lock().expect("resume id poisoned") = Some(thread::current().id());
            *self.got.lock().expect("got poisoned") = Some(v);
            self.done.store(true, Ordering::SeqCst);
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=spawn_local future installed via WidgetApp::with_spawner(tokio_spawner) resumes across harness frames on the main thread (drive ticks ride the drained queue)
#[test]
fn spawn_local_canonical_composition_resumes_across_frames_on_main_thread() {
    on_worker(|| {
        // Production §13.2 install chain: builder over the umbrella
        // newtype, real tokio spawner (always compiled — openapp-async's
        // default `tokio` feature), real waker wired by the builder.
        let app = openapp::WidgetApp::new(|| openapp::WidgetApp::root(body()))
            .with_spawner(openapp::tokio_spawner());
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 240.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        settle_idle(&mut harness);
        let main_thread = thread::current().id();

        let worker_id = Arc::new(Mutex::new(None::<ThreadId>));
        let resume_id = Arc::new(Mutex::new(None::<ThreadId>));
        let got = Arc::new(Mutex::new(None::<u32>));
        let done = Arc::new(AtomicBool::new(false));

        drop(openapp::executor::spawn_local(AwaitBlockingResult {
            started: false,
            waker_slot: Arc::new(Mutex::new(None)),
            result: Arc::new(Mutex::new(None)),
            worker_id: worker_id.clone(),
            resume_id: resume_id.clone(),
            got: got.clone(),
            done: done.clone(),
            _not_send: Rc::new(()),
        }));

        // Non-blocking enqueue: spawn_local returned; nothing completed.
        assert!(!done.load(Ordering::SeqCst), "spawn_local must not drive");

        // Play the frame loop. The composition needs MULTIPLE frames:
        // tick A polls the future (first drive tick), the worker hops +
        // posts, a LATER tick's drain re-polls to completion.
        let mut completion_tick = None;
        for i in 0..200u32 {
            let _ = harness.tick();
            if done.load(Ordering::SeqCst) {
                completion_tick = Some(i);
                break;
            }
            // The worker hop is real wall-clock work; give it room.
            thread::sleep(std::time::Duration::from_millis(1));
        }
        let completion_tick = completion_tick.expect(
            "the §13.2/§13.3 canonical composition never completed within \
             200 frames — spawn_local futures are not being driven by the \
             frame-loop drain (deficiency A2)",
        );
        assert!(
            completion_tick >= 1,
            "completion on tick 0 would mean the future was driven to \
             completion inside spawn_local/one tick — the A1 anti-contract; \
             resume must land at a LATER frame's drain"
        );

        let worker = worker_id
            .lock()
            .unwrap()
            .expect("spawn_blocking closure never ran (no off-thread hop)");
        assert_ne!(worker, main_thread, "the spawn_blocking hop must be real");
        let resume = resume_id
            .lock()
            .unwrap()
            .expect("post-await code never ran (future never resumed)");
        assert_eq!(
            resume, main_thread,
            "post-await code MUST resume on the main thread (§13.2 Critical \
             invariant), where the frame loop drains"
        );
        assert_eq!(
            *got.lock().unwrap(),
            Some(42),
            "the awaited value must arrive intact through the worker → post \
             → drain → wake → re-poll chain"
        );

        // Council-review hardening (2026-06-10): leave the process-global
        // queue/drive state QUIESCENT. Both tests in this binary share the
        // process-global MainThreadProxy + drive-tick state; a stale armed
        // tick left behind here could make the sibling test's settles-to-Idle
        // assertion fail order-dependently. Settle, then pin emptiness.
        settle_idle(&mut harness);
        assert!(
            !openapp::has_queued_main_thread_work(),
            "the composition must leave the main-thread queue empty once \
             settled — a leftover armed drive tick would leak into sibling \
             tests in this shared test binary"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// ASYNC-WAKE FAN-OUT WITNESS (disk-treemap live regression, 2026-08-28):
// the queued-work `Soon` reaches a frame ONLY through the per-window
// redraw fan-out (`App::window_needs_redraw`, the P4.7c flameflood
// window-scoping). Queued async main-thread work is UNATTRIBUTABLE — a
// worker's `main_thread_post` / a `spawn_local` drive tick can target any
// window's state — so per the flameflood fix's own doctrine it must keep
// the conservative GLOBAL wake: EVERY window owes a frame while work is
// queued. Without that arm the wake decision says `Soon`, the fan-out
// selects NOBODY, no frame runs `Runtime::tick`'s top-of-frame drain, and
// the queued job starves until a real input event forces a frame — live
// symptom: a `spawn_interval`-driven progressive UI repaints only under
// mouse movement (confirmed with a tick-count probe: 0 ticks in 8 s of an
// input-free scan).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn queued_frameless_drain_runs_starving_async_work() {
    on_worker(|| {
        let app = openapp::WidgetApp::new(|| openapp::WidgetApp::root(body()));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 320.0,
                height: 240.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        settle_idle(&mut harness);

        // Idle baseline: the settled window owes nothing.
        assert!(
            !harness
                .app()
                .window_needs_redraw(openapp_platform::WindowId::MAIN),
            "a settled idle window must not owe a frame"
        );

        let ran = Arc::new(AtomicBool::new(false));
        {
            let ran = ran.clone();
            openapp::main_thread_post(move || ran.store(true, Ordering::SeqCst));
        }

        // Queued work must NOT force any window awake (the P4.7c redx
        // quiesce depends on that — a global-broadcast arm here cascades
        // frames in multi-window topologies)…
        assert!(
            !harness
                .app()
                .window_needs_redraw(openapp_platform::WindowId::MAIN),
            "queued async work must not force windows to owe frames"
        );
        assert!(
            !ran.load(Ordering::SeqCst),
            "the post must defer until the loop's next about_to_wait"
        );

        // …and the loop's about_to_wait must run it FRAMELESSLY instead:
        // pre-fix this returned `Soon` while the fan-out selected nobody,
        // so the job starved until a real input event (live symptom: a
        // spawn_interval-driven progressive scan repainted only under
        // mouse movement — 0 pump ticks in 8 s).
        let wake = App::about_to_wait(harness.app_mut());
        assert!(
            ran.load(Ordering::SeqCst),
            "about_to_wait must drain starving async work when no window \
             owes a frame (the 2026-08-28 async-repaint stall)"
        );
        assert!(
            matches!(wake, NextWake::Idle),
            "work that dirtied nothing settles straight to Idle — the \
             frameless drain must not latch a wake"
        );
    });
}

/// Deferred native-control Events precede a completion posted after the input.
/// A ready disk result must not replace the workbook ahead of a queued Cancel.
fn queued_control_precedes_async_completion(frameless: bool) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    on_worker(move || {
        let app = openapp::WidgetApp::new(|| openapp::WidgetApp::root(body()));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        settle_idle(&mut h);
        let applied = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicUsize::new(usize::MAX));
        let input = openapp::Event::new();
        let changed = applied.clone();
        let _listener = input.subscribe(move |_: &()| {
            changed.store(1, Ordering::SeqCst);
        });
        input.fire(());
        let current = applied.clone();
        let captured = observed.clone();
        openapp::main_thread_post(move || {
            captured.store(current.load(Ordering::SeqCst), Ordering::SeqCst);
        });
        assert_eq!(
            applied.load(Ordering::SeqCst),
            0,
            "Event remains deferred before the framework boundary"
        );
        if frameless {
            h.app_mut().about_to_wait();
        } else {
            h.tick();
        }
        assert_eq!(
            observed.load(Ordering::SeqCst),
            1,
            "queued input must run before the later async completion"
        );
    });
}
#[test]
fn queued_control_event_precedes_frame_start_completion() {
    queued_control_precedes_async_completion(false);
}
#[test]
fn queued_control_event_precedes_frameless_completion() {
    queued_control_precedes_async_completion(true);
}
