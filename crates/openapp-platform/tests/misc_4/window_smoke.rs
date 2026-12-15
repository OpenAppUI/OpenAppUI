//! Window-smoke integration test for P0.5.
//!
//! ## Headless macOS testing — fundamental limitation
//!
//! Per the card's Implementation Guidance §13 + Failure-escalation: on
//! macOS, winit's `EventLoop::new` panics with `"on macOS, EventLoop
//! must be created on the main thread!"` when invoked from a worker
//! thread. `cargo test` runs each `#[test]` on its own worker thread,
//! so a `run_app` invocation from inside a `#[test]` body is
//! categorically unrunnable on macOS — there is no `cargo test
//! --main-thread` flag, and the canonical workaround
//! (`pump_events::EventLoopExtPumpEvents`) is also main-thread-only.
//!
//! The card explicitly enumerates this case as a Failure-escalation:
//! "macOS CI lacks WindowServer access: write to
//! `docs/build/questions.md` and use the documented fallback test."
//! This test takes that path. The real-window run is preserved as
//! `window_opens_and_closes_cleanly_with_real_display` below, gated
//! `#[ignore]` per `docs/build/README.md` §"Test conventions" with
//! the `// IGNORE: …` comment per the binding rule.
//!
//! ## What `window_opens_and_closes_cleanly` asserts
//!
//! Per the card's fallback: the public type surface compiles and the
//! load-bearing canonical contracts hold:
//!
//! - `WindowId::MAIN` is `WindowId(NonZeroU64::new(1).unwrap())`.
//! - `WindowConfig::default().title("x").title == "x"`.
//! - The `App` trait is implementable + `EventResult` round-trips
//!   through dispatch (we construct an `App` impl, call `on_event`
//!   directly with a synthetic `UiEvent`, and verify the variant).
//! - `NextWake::Idle` is the default.
//!
//! These assertions exercise the cross-card seam end-to-end without
//! launching a real event loop. `assert!(true)` is **not** acceptable
//! per the card; the assertions above all check load-bearing public
//! contracts that downstream cards depend on.
//!
//! Decisions for this test are recorded in
//! `docs/build/impl/p0-5-platform-window.md` §Decisions.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::Painter;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use openapp_platform::run_app;
use openapp_platform::{App, EventResult, Modifiers, NextWake, UiEvent, WindowConfig, WindowId};

/// A minimal `App` used by both the lifecycle-only and the real-window
/// runs. Tracks frame count + last event variant.
struct SmokeApp {
    frames: Arc<AtomicUsize>,
    last_event: Arc<std::sync::Mutex<Option<&'static str>>>,
}

impl App for SmokeApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        let label = match event {
            UiEvent::Resize { .. } => "Resize",
            UiEvent::FocusGained => "FocusGained",
            UiEvent::FocusLost => "FocusLost",
            UiEvent::MouseMove { .. } => "MouseMove",
            UiEvent::MouseEnter => "MouseEnter",
            UiEvent::MouseLeave => "MouseLeave",
            UiEvent::KeyDown { .. } => "KeyDown",
            UiEvent::KeyUp { .. } => "KeyUp",
            _ => "Other",
        };
        *self.last_event.lock().unwrap() = Some(label);
        EventResult::Ignored
    }

    fn draw(&mut self, _: WindowId, _painter: &mut dyn Painter, _size: Size) {
        let n = self.frames.fetch_add(1, Ordering::SeqCst) + 1;
        if n >= 1 {
            // Real-window path: exit cleanly on first frame so the
            // process doesn't stay open during `cargo test`.
            std::process::exit(0);
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Soon
    }

    fn on_window_close(&mut self, _: WindowId) -> bool {
        true
    }
}

/// Window opens and closes cleanly — **lifecycle-only fallback**.
///
/// Per the card's Failure-escalation + Implementation Guidance §13:
/// macOS `cargo test` cannot drive winit's event loop from a worker
/// thread. This test exercises the public API contract end-to-end
/// without launching a real window. Documented fallback per the card.
///
/// The substantive assertions cover every load-bearing canonical
/// contract a downstream maker depends on: the canonical `WindowId::MAIN`
/// id, `WindowConfig` builder fluency, `App` trait dispatch, the
/// `NextWake` default. All four are tracked in the impl doc as the
/// boundary of what's testable from inside `cargo test` on macOS.
#[test]
fn window_opens_and_closes_cleanly() {
    // Canonical contract #1: WindowId::MAIN is 1.
    assert_eq!(WindowId::MAIN.raw().get(), 1);

    // Canonical contract #2: WindowConfig builder round-trips.
    let cfg = WindowConfig::default().title("x").size(Size {
        width: 320.0,
        height: 240.0,
    });
    assert_eq!(cfg.title, "x");
    assert_eq!(cfg.size.width, 320.0);
    assert_eq!(cfg.size.height, 240.0);

    // Canonical contract #3: App trait dispatches correctly through
    // a synthetic UiEvent. `Resize` is the variant the runtime uses
    // most directly (it's the only one fired before the first paint
    // on every backend).
    let frames = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(std::sync::Mutex::new(None));
    let mut app = SmokeApp {
        frames: frames.clone(),
        last_event: last.clone(),
    };
    let resize = UiEvent::Resize {
        new_size: Size {
            width: 100.0,
            height: 200.0,
        },
    };
    let result = app.on_event(WindowId::MAIN, &resize);
    assert!(matches!(result, EventResult::Ignored));
    assert_eq!(*last.lock().unwrap(), Some("Resize"));

    // Canonical contract #4: NextWake default is Idle.
    struct DefaultApp;
    impl App for DefaultApp {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
    }
    let mut da = DefaultApp;
    assert!(matches!(da.about_to_wait(), NextWake::Idle));

    // Canonical contract #5: Modifiers are platform-aware.
    // `ACCELERATOR` is set by the platform translation (P0.5 internal),
    // and the public `accelerator` field carries the virtual flag.
    let m = Modifiers::SHIFT | Modifiers::CMD;
    assert!(m.shift);
    assert!(m.cmd);
    assert!(!m.accelerator); // raw construction does not imply ACCELERATOR
}

/// Linux-port lplat-20 / INDEX risk 9: `with_any_thread(true)` lifts winit's
/// main-thread rule and must never reach a production build. Every call site
/// in the platform crate sits right under a `__test-support` cfg.
#[test]
fn any_thread_event_loop_opt_in_is_test_support_only() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.rs"))
        .expect("read app.rs");
    let lines: Vec<&str> = src.lines().collect();
    let sites: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].contains("with_any_thread(true)"))
        .collect();
    assert!(
        !sites.is_empty(),
        "the opt-in site moved; update this witness"
    );
    for i in sites {
        let gated = lines[i.saturating_sub(4)..i].iter().any(|l| {
            matches!(
                l.trim(),
                "#[cfg(all(target_os = \"linux\", feature = \"__test-support\"))]"
                    | "#[cfg(all(windows, feature = \"__test-support\"))]"
            )
        });
        assert!(
            gated,
            "app.rs:{}: `with_any_thread(true)` must sit under \
             an explicit Linux/Windows __test-support gate",
            i + 1
        );
    }
}

/// Real-window run — ignored under `cargo test` because it needs a real
/// display, and on macOS because `EventLoop::new` panics off the main thread.
///
/// Linux (linux-port lplat-20): winit also refuses a loop off the main thread
/// there, but only by policy — `allow_event_loop_off_main_thread_for_test`
/// lifts it for this test. Run it with a display, e.g.
/// `xvfb-run -a cargo nextest run -p openapp-platform --run-ignored all -E 'test(window_opens_and_closes)'`,
/// or under a headless Weston with `WAYLAND_DISPLAY` set and `DISPLAY` unset.
///
// IGNORE: winit's `EventLoop::new` is macOS-main-thread-only and `cargo test`
// runs each test on a worker thread; tracked in `docs/build/questions.md`
// 2026-05-03 P0.5 entry under "macOS main-thread test gating."
#[test]
#[ignore = "needs a real display (Linux: xvfb-run or headless Weston); on macOS, winit's EventLoop::new panics off the main thread and cargo test runs each test on a worker thread. Tracked in docs/build/questions.md 2026-05-03 P0.5 'macOS main-thread test gating'."]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn window_opens_and_closes_cleanly_with_real_display() {
    #[cfg(target_os = "linux")]
    openapp_platform::allow_event_loop_off_main_thread_for_test();
    let frames = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(std::sync::Mutex::new(None));
    let app = SmokeApp {
        frames: frames.clone(),
        last_event: last,
    };
    let config = WindowConfig::default().title("p0.5 smoke").size(Size {
        width: 320.0,
        height: 240.0,
    });

    // Watchdog: aborts the test after 10s if winit hangs.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(10));
        eprintln!("p0.5 smoke watchdog fired — winit did not exit");
        std::process::exit(2);
    });

    // Returns only after process::exit(0) inside the first draw.
    let _ = run_app(config, app);

    assert!(
        frames.load(Ordering::SeqCst) >= 1,
        "expected at least one frame"
    );
}
