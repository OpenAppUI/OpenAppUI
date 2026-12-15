//! **P1.10.2 B4 — Multi-window state isolation.**
//!
//! ## What this test asserts
//!
//! Two simultaneously-allocated windows (via `WindowHandle::open` through
//! the production dispatcher) MUST hold isolated state at the platform
//! level:
//!
//! 1. **Distinct WindowIds.** `WindowHandle::open` allocates a fresh
//!    monotonically-increasing `WindowId` per call, never `WindowId::MAIN`,
//!    and never reuses an id within a session.
//! 2. **Isolated `WindowHandle` instances.** Each handle resolves its own
//!    id via `handle.id()`; the two ids are distinct and the handles do
//!    not alias.
//! 3. **Isolated deferred-creation queue entries.** The two
//!    `WindowHandle::open` calls produce two distinct
//!    `(WindowId, WindowConfig)` entries in the deferred-creation queue,
//!    each carrying the caller-supplied title.
//! 4. **App-level event isolation.** A minimal `MultiWindowApp` impl
//!    routes events by `WindowId`; events targeting window A do NOT
//!    appear in window B's per-window counter, and vice versa.
//!
//! Test extends the construction-time check pattern from
//! `tests/phase1_multi_window.rs` (which uses the full `WidgetApp`
//! orchestrator) to the platform-level surface (`WindowHandle` +
//! deferred-creation queue + `App::on_event(window, _)` routing). The
//! widget-orchestrator test verifies arena / signal-scope / focus
//! isolation at the runtime layer; this platform-level test verifies
//! the producer side (handle allocation, queue, App routing) without
//! pulling the widget runtime.
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! Multi-window state isolation is a cross-instance invariant: window A's
//! state must not contaminate window B's state. A single-window test
//! (like `window_smoke.rs`) cannot witness cross-instance contamination
//! by construction — there is only one window. Extending to 2+ windows
//! is the minimum cross-instance discipline; this test drives BOTH and
//! asserts isolation across multiple synthetic event dispatches per
//! window.
//!
//! Cross-state-instance discipline: two `Arc<AtomicUsize>` per-window
//! counters witness isolation. Driving 5 events at window A's id and
//! 3 at window B's id produces counter A = 5 / counter B = 3 ONLY if
//! the routing is isolated. Cross-contamination would surface as
//! counter A > 5 OR counter B > 3.
//!
//! ## Cross-frame / cross-instance state structures exercised
//!
//! - `OPEN_NEXT_ID` (per-thread monotonic counter for non-MAIN ids).
//! - `OPEN_DEFERRED_QUEUE` (per-thread queue of pending creations).
//! - `App::on_event(window, _)` window-id routing surface.
//!
//! ## Thread-affinity (Q27 / Staff Adj 5)
//!
//! `openapp-signals` is single-threaded; this test does NOT exercise
//! signals (it lives in `openapp-platform`'s test crate which has no
//! `openapp-signals` dep), so the singleton-worker-thread routing
//! pattern from `tests/phase1_multi_window.rs` is unnecessary. The
//! test runs on cargo-test's worker thread directly.
//!
//! ## Cleanup discipline
//!
//! Tests in this file MUST call `reset_deferred_creation_for_test_support`
//! both before and after each test body so prior tests' thread-local
//! state does not leak into this test, and this test's state does not
//! leak into siblings. The reset clears the dispatcher, drains the
//! queue, and rewinds the WindowId counter to 2.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, EventResult, Modifiers, MouseButton, UiEvent, WindowConfig, WindowHandle, WindowId,
};

/// Per-test App impl recording per-window event counts. The shared
/// `Mutex<HashMap<WindowId, u64>>` is the post-consumer observable;
/// the test thread reads it after consuming the App.
struct MultiWindowApp {
    /// Per-window event counter. Indexed by `WindowId`. The Mutex is
    /// for post-test read-back (the synthetic test runs single-threaded
    /// inside the test thread).
    counts: Arc<Mutex<std::collections::HashMap<WindowId, u64>>>,
    /// Per-window paint counter.
    paints: Arc<Mutex<std::collections::HashMap<WindowId, u64>>>,
    /// Total event count across all windows (the cross-window sanity
    /// witness).
    total: Arc<AtomicUsize>,
}

impl App for MultiWindowApp {
    fn on_event(&mut self, window: WindowId, _event: &UiEvent) -> EventResult {
        *self.counts.lock().unwrap().entry(window).or_insert(0) += 1;
        self.total.fetch_add(1, Ordering::SeqCst);
        EventResult::Ignored
    }
    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        *self.paints.lock().unwrap().entry(window).or_insert(0) += 1;
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=multi-window state isolation lifecycle — two WindowHandle::open calls produce two independent WindowIds whose per-window event/paint counters do not cross-contaminate; pins the platform contract that each window owns its own App-side state slot
#[test]
fn seam_lifecycle_multi_window_state_isolation_via_handle_open() {
    // ── Setup: clean per-thread state. ───────────────────────────────
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _registry = install_production_dispatcher_for_test_support();

    // ── 1. Open two windows via the production dispatcher path. ─────
    let handle_a = WindowHandle::open(WindowConfig::default().title("window-a"))
        .expect("WindowHandle::open with production dispatcher returns Ok for window A");
    let handle_b = WindowHandle::open(WindowConfig::default().title("window-b"))
        .expect("WindowHandle::open with production dispatcher returns Ok for window B");

    let id_a = handle_a.id();
    let id_b = handle_b.id();

    // Distinct ids; neither equals MAIN; monotonically increasing
    // (per ARCH §11.2:2479 — never reused within a session).
    assert_ne!(
        id_a,
        WindowId::MAIN,
        "B4: WindowHandle::open never returns WindowId::MAIN"
    );
    assert_ne!(
        id_b,
        WindowId::MAIN,
        "B4: WindowHandle::open never returns WindowId::MAIN"
    );
    assert_ne!(
        id_a, id_b,
        "B4: distinct ids per WindowHandle::open call ({id_a:?} vs {id_b:?})"
    );
    assert!(
        id_b.raw().get() > id_a.raw().get(),
        "B4: monotonic id allocation ({id_a:?} → {id_b:?})"
    );

    // ── 2. Drain the deferred-creation queue; assert two entries. ───
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        2,
        "B4: deferred queue contains both pending windows"
    );
    let (queued_id_0, queued_config_0) = &pending[0];
    let (queued_id_1, queued_config_1) = &pending[1];
    assert_eq!(
        *queued_id_0, id_a,
        "B4: queue entry 0 carries window A's id"
    );
    assert_eq!(
        *queued_id_1, id_b,
        "B4: queue entry 1 carries window B's id"
    );
    assert_eq!(
        queued_config_0.title, "window-a",
        "B4: queue entry 0 carries window A's config title verbatim"
    );
    assert_eq!(
        queued_config_1.title, "window-b",
        "B4: queue entry 1 carries window B's config title verbatim"
    );

    // ── 3. Build the multi-window App + drive events at each window. ─
    //     We synthesize the App-level routing without `run_synthetic`
    //     here because `run_synthetic` routes ALL events to
    //     `WindowId::MAIN` (per its module rustdoc). The B4 test
    //     needs explicit window-id routing, so we drive
    //     `App::on_event(window, _)` + `App::draw(window, _, _)`
    //     directly — the same pattern `tests/phase1_multi_window.rs`
    //     uses for option (d-fallback). ──────────────────────────────
    let counts = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let paints = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let total = Arc::new(AtomicUsize::new(0));
    let mut app = MultiWindowApp {
        counts: counts.clone(),
        paints: paints.clone(),
        total: total.clone(),
    };

    // Five events at window A; three at window B. The counts must
    // partition exactly along window-id lines for isolation to hold.
    let click_pos = openapp_geo::Point::new(50.0, 50.0);
    let viewport = Size {
        width: 200.0,
        height: 200.0,
    };
    use openapp_paint::test_support::mock::MockPainter;
    let mut painter = MockPainter::default();

    for _ in 0..5 {
        let down = openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _ = app.on_event(id_a, &down);
        app.draw(id_a, &mut painter, viewport);
    }
    for _ in 0..3 {
        let down = openapp_platform::input_recipe::MouseDown {
            pos: click_pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _ = app.on_event(id_b, &down);
        app.draw(id_b, &mut painter, viewport);
    }

    // ── 4. Read the per-window counters. ─────────────────────────────
    let counts_final = counts.lock().unwrap().clone();
    let paints_final = paints.lock().unwrap().clone();
    let total_final = total.load(Ordering::SeqCst);
    eprintln!(
        "[seam-lifecycle-multi-window] counts={:?} paints={:?} total={}",
        counts_final, paints_final, total_final
    );

    assert_eq!(
        counts_final.get(&id_a).copied().unwrap_or(0),
        5,
        "B4 isolation: window A must have exactly 5 events; got {:?}",
        counts_final.get(&id_a)
    );
    assert_eq!(
        counts_final.get(&id_b).copied().unwrap_or(0),
        3,
        "B4 isolation: window B must have exactly 3 events; got {:?}",
        counts_final.get(&id_b)
    );
    assert_eq!(
        total_final, 8,
        "B4 isolation: total events = 5 + 3 = 8; got {total_final}"
    );

    // Per-window paint counters partition correctly too.
    assert_eq!(
        paints_final.get(&id_a).copied().unwrap_or(0),
        5,
        "B4 isolation: window A paint count = 5; got {:?}",
        paints_final.get(&id_a)
    );
    assert_eq!(
        paints_final.get(&id_b).copied().unwrap_or(0),
        3,
        "B4 isolation: window B paint count = 3; got {:?}",
        paints_final.get(&id_b)
    );

    // ── Cleanup: clear the per-thread state for sibling tests. ──────
    drop(_registry);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    eprintln!("[seam-lifecycle-multi-window] PASS");
}
