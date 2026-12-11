//! Preparation-only witnesses for pointer presentation #2/#4.
//!
//! The Image test uses the production URL loader with an offline blocked transport.
//! After warmup only `advance_live` services application work: no forced drawing,
//! signal flushing, queue drain, or input. This tests scheduling AFTER a wake; it
//! records the async wake callback, but does not prove native OS wake delivery.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use openapp::{Container, CursorIcon, Signal, Styled, WidgetApp};
use openapp_geo::Point;
use openapp_net::{HttpClient, NetError, Request, Response};
use openapp_paint::ImageSource;
use openapp_platform::event::Modifiers;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_widgets::ImageWidget;

static WAKE_CALLS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn on_main(f: impl FnOnce() + Send + 'static) {
    openapp_test_worker::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_async::install_spawner_with_waker(openapp_async::tokio_spawner(), || {
                WAKE_CALLS.fetch_add(1, Ordering::SeqCst);
            });
        });
        f()
    })
}

struct BlockedImage {
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
    completed: mpsc::Sender<()>,
    png: Vec<u8>,
}
impl HttpClient for BlockedImage {
    fn execute(&self, _: &Request) -> Result<Response, NetError> {
        self.started.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .expect("fixture must release the offline transport");
        self.completed.send(()).unwrap();
        Ok(Response::new(200, Vec::new(), self.png.clone()))
    }
}

fn magenta_pixels(bytes: &[u8]) -> usize {
    bytes
        .chunks_exact(4)
        .filter(|p| p[0] > 230 && p[1] < 25 && p[2] > 230 && p[3] > 230)
        .count()
}

#[test]
fn idle_image_worker_completion_schedules_and_changes_pixels_without_input() {
    on_main(|| {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (completed_tx, completed_rx) = mpsc::channel();
        openapp_net::install_http_client(Arc::new(BlockedImage {
            started: started_tx,
            release: Mutex::new(release_rx),
            completed: completed_tx,
            png: openapp_paint::test_support::fixtures::sample_png_bytes(
                32,
                32,
                [255, 0, 255, 255],
            ),
        }))
        .expect("standalone binary installs exactly one offline client");
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(ImageWidget::new(
                ImageSource::url("https://offline.invalid/pointer-readiness.png").unwrap(),
            ))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("real loader worker started");
        let before = harness.framebuffer_rgba();
        assert_eq!(
            magenta_pixels(&before),
            0,
            "worker remains blocked during warmup"
        );
        for _ in 0..3 {
            assert!(
                !harness.advance_live(Duration::from_millis(1)).painted,
                "fixture must reach a clean idle window before worker release"
            );
        }
        assert!(!openapp_async::has_queued_main_thread_work());
        let wakes_before_completion = WAKE_CALLS.load(Ordering::SeqCst);
        release_tx.send(()).unwrap();
        completed_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("transport returned image bytes");
        // Observe the posted continuation without consuming it. The worker sends
        // `completed` immediately before return, so posting can follow that send.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !openapp_async::has_queued_main_thread_work()
            || WAKE_CALLS.load(Ordering::SeqCst) == wakes_before_completion
        {
            assert!(
                Instant::now() < deadline,
                "loader did not post its completion and request a wake"
            );
            thread::yield_now();
        }
        let mut paints = 0;
        for _ in 0..4 {
            paints += usize::from(harness.advance_live(Duration::from_millis(1)).painted);
        }
        let after = harness.framebuffer_rgba();
        assert!(paints > 0, "idle completion must schedule a real redraw");
        assert_ne!(before, after, "rendered framebuffer must change");
        assert!(
            magenta_pixels(&after) >= 32 * 32,
            "decoded fixture pixels must reach the framebuffer"
        );
        assert!(
            !harness.advance_live(Duration::from_millis(1)).painted,
            "a completed static image must return to idle"
        );
    });
}

fn cursor_fixture() -> (
    HeadlessHarness<WidgetApp>,
    Signal<CursorIcon>,
    Rc<RefCell<Vec<CursorIcon>>>,
) {
    let cursor = Signal::new(CursorIcon::Pointer);
    let bound = cursor.clone();
    let app = WidgetApp::new_once(move || WidgetApp::root(Container::new().cursor(bound)));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let applied = Rc::new(RefCell::new(Vec::new()));
    let sink = applied.clone();
    harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("registered window")
        .bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| sink.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(10.0, 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    assert_eq!(applied.borrow().last(), Some(&CursorIcon::Pointer));
    applied.borrow_mut().clear();
    (harness, cursor, applied)
}

#[test]
fn moving_pointer_control_observes_changed_cursor_property() {
    on_main(|| {
        let (mut harness, cursor, applied) = cursor_fixture();
        cursor.set(CursorIcon::Crosshair);
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(11.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(applied.borrow().last(), Some(&CursorIcon::Crosshair));
    });
}

#[test]
fn stationary_cursor_property_updates_through_live_scheduler_without_rendering() {
    on_main(|| {
        let (mut harness, cursor, applied) = cursor_fixture();
        cursor.set(CursorIcon::Crosshair);
        let mut paints = 0;
        for _ in 0..3 {
            paints += usize::from(harness.advance_live(Duration::from_millis(1)).painted);
        }
        assert_eq!(applied.borrow().as_slice(), &[CursorIcon::Crosshair]);
        assert_eq!(
            paints, 0,
            "cursor-only change must not render an application frame"
        );
    });
}

#[test]
fn cursor_only_signal_change_does_not_start_render_frame() {
    on_main(|| {
        let (mut harness, cursor, _applied) = cursor_fixture();
        cursor.set(CursorIcon::Crosshair);
        let paints: usize = (0..3)
            .map(|_| usize::from(harness.advance_live(Duration::from_millis(1)).painted))
            .sum();
        // Independent of cursor correctness, so a stale-icon failure in the
        // other acceptance gate cannot hide an unnecessary rendering failure.
        assert_eq!(paints, 0, "cursor-only invalidation must stay frameless");
    });
}

#[test]
fn stationary_cursor_is_served_before_future_timer_without_rendering() {
    on_main(|| {
        let (mut harness, cursor, applied) = cursor_fixture();
        let fires = Rc::new(std::cell::Cell::new(0));
        let fired = fires.clone();
        let _timer = harness
            .app_mut()
            .inner_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .scope_run(|| {
                openapp_widget::timer::interval(Duration::from_secs(60), move || {
                    fired.set(fired.get() + 1)
                })
            });
        cursor.set(CursorIcon::Crosshair);
        let mut paints = 0;
        for _ in 0..3 {
            paints += usize::from(harness.advance_live(Duration::from_millis(1)).painted);
        }
        assert_eq!(fires.get(), 0, "fixture never reaches the timer deadline");
        assert_eq!(
            applied.borrow().as_slice(),
            &[CursorIcon::Crosshair],
            "pointer work cannot wait for a future timer"
        );
        assert_eq!(paints, 0, "cursor-only work cannot request a frame");
    });
}
