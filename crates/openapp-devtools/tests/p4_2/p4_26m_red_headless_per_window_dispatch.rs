//! P4.26m Sub-deliverable F — HeadlessHarness per-window dispatch RED witness.
//!
//! Per `docs/build/phase4/p4-26m-deficiency-red-witnesses.md` § Sub-F,
//! the `HeadlessHarness::dispatch_event` API hard-codes
//! `WindowId::MAIN` — there is no per-window dispatch API. This blocks
//! proper multi-window testing (the P4.26j Sub-D + P4.26e Sub-D maker
//! findings document this gap).
//!
//! **`red_until_carrier=P4.INFRA1`** (closed 2026-05-19) — this is
//! platform-layer infrastructure not in the P4.27a-d scope. The fix
//! lives in `openapp-platform/src/headless.rs` adding a
//! `dispatch_event_to(window_id: WindowId, event: &UiEvent)` method
//! that routes the dispatch through a `HashMap<WindowId, AppEntry>`,
//! plus `open_secondary_window() -> WindowId` to provision the
//! secondary window. Closed by P4.INFRA1 — see
//! `docs/build/impl/p4-infra1-headless-harness-multi-window-dispatch.md`.
//!
//! # Why this test fails CLEANLY at assertion (pre-P4.INFRA1)
//!
//! The test pins the per-window dispatch property by recording the
//! `widget::handle` SpanEnter records emitted by a dispatched event +
//! reading the `window_id` field. Pre-P4.INFRA1 `dispatch_event` always
//! routes to `WindowId::MAIN=1` and no `widget::handle` span is emitted
//! at all (production widget dispatch emits `event::dispatch` only).
//! Post-P4.INFRA1 the harness emits a `widget::handle` SpanEnter at the
//! `dispatch_event_to` boundary carrying `window_id` so DevTools
//! observers can attribute per-window dispatches in the trace ring.

use std::sync::{Arc, Mutex};

use openapp_devtools::DevToolsSubscriber;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::app::{App, NextWake};
use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::window::WindowId;
use openapp_trace::{set_subscriber, OwnedFieldValue, Subscriber, Trace, TraceKind, TraceRecord};

/// Forwarding subscriber — captures every `on_trace` into a shared
/// `Arc<Mutex<DevToolsSubscriber>>` so the test can read records back
/// AFTER dispatching events (the global `set_subscriber` slot moves the
/// subscriber by value; the Arc lets the test retain a handle).
///
/// This adapter is the minimal-glue shape — `DevToolsSubscriber`'s
/// `on_trace` is the canonical FIFO-ring emitter; the adapter just
/// forwards through a Mutex. The Mutex is uncontended (single-threaded
/// emit per `openapp_trace::Subscriber` contract) so it's
/// constant-time overhead.
struct SharedDevToolsSubscriber {
    inner: Arc<Mutex<DevToolsSubscriber>>,
}

impl Subscriber for SharedDevToolsSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let mut guard = self
            .inner
            .lock()
            .expect("SharedDevToolsSubscriber mutex poisoned");
        guard.on_trace(trace);
    }
}

/// Minimal `App` impl that handles every event by returning
/// `EventResult::Ignored` and paints solid white. We only need the App
/// to be drivable through `HeadlessHarness::dispatch_event_to`; the
/// `widget::handle` SpanEnter carrying the `window_id` field is emitted
/// by the HARNESS at the dispatch boundary (per P4.INFRA1 binding
/// contract #4), so the App body itself doesn't need to emit anything.
struct IgnoringApp;

impl App for IgnoringApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: openapp_geo::Size) {
        let rect = openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height);
        painter.fill_rect(rect, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    }
    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Idle
    }
}

/// Count `widget::handle` SpanEnter records whose `window_id` field
/// indicates a window OTHER than `WindowId::MAIN` (== 1). Pre-P4.INFRA1
/// `HeadlessHarness::dispatch_event` hard-codes `WindowId::MAIN`, so
/// even if multi-window setup is attempted the field always reads 1.
/// Post-P4.INFRA1 the harness emits a `widget::handle` SpanEnter with
/// the `window_id` field set to the supplied secondary id.
fn count_handle_for_non_main_window(records: &[TraceRecord]) -> usize {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::handle")
        .filter(|r| {
            r.fields
                .iter()
                .any(|(k, v)| k == "window_id" && matches!(v, OwnedFieldValue::U64(n) if *n != 1))
        })
        .count()
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26M_HEADLESS_PER_WINDOW_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HeadlessHarness supports a per-window dispatch API (`dispatch_event_to(window_id, event)` + `open_secondary_window() -> WindowId`) so multi-window tests can route a UiEvent into a SECONDARY window; observable via a widget::handle SpanEnter record whose window_id field != 1 (WindowId::MAIN)
//   red_until_carrier=P4.INFRA1 (CLOSED 2026-05-19; platform-layer headless harness multi-window dispatch landed in `crates/openapp-platform/src/headless.rs` `HashMap<WindowId, AppEntry>` + `dispatch_event_to` + `open_secondary_window`)
#[test]
fn headless_harness_supports_dispatch_to_secondary_window() {
    if std::env::var("OPENAPP_P4_26M_HEADLESS_PER_WINDOW_REVERT").as_deref() == Ok("1") {
        return;
    }

    // Post-P4.INFRA1: harness.open_secondary_window() → window_id=2;
    // harness.dispatch_event_to(window_id, event) routes the event;
    // the harness emits a `widget::handle` SpanEnter with the
    // `window_id` field set to the supplied id BEFORE invoking
    // App::on_event. The DevToolsSubscriber captures the SpanEnter
    // record; we read it back via the shared Arc<Mutex<_>>.
    //
    // Pre-P4.INFRA1 (the original RED state): `dispatch_event(event)`
    // exists with hard-coded WindowId::MAIN routing; no secondary
    // window API exists; the harness emits no `widget::handle` span
    // at all. The ring stays empty → RED.

    let inner = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(1_000)));
    let forwarder = SharedDevToolsSubscriber {
        inner: Arc::clone(&inner),
    };
    let _prev = set_subscriber(Box::new(forwarder));

    let mut harness = HeadlessHarness::new(IgnoringApp, DEFAULT_SIZE);
    let secondary = harness.open_secondary_window();
    assert_eq!(
        secondary.raw().get(),
        2,
        "open_secondary_window must return WindowId(2) for the first call \
         (next_window_id starts at 2; WindowId::MAIN = 1 is seeded)"
    );
    let _ = harness.dispatch_event_to(secondary, &UiEvent::MouseEnter);

    // Read the recorded SpanEnter records back. The Arc<Mutex<_>>
    // sidesteps the `set_subscriber(Box::new(sub))` move-by-value
    // shape — the forwarder owns the Arc clone; the test owns the
    // other clone; both point at the same `DevToolsSubscriber`.
    let guard = inner.lock().expect("inner mutex poisoned");
    let records: Vec<TraceRecord> = guard.records().cloned().collect();
    drop(guard);

    let count = count_handle_for_non_main_window(&records);
    assert!(
        count >= 1,
        "[P4.26m RED, red_until_carrier=P4.INFRA1] HeadlessHarness \
         must support per-window dispatch via a `dispatch_event_to(window_id, \
         event)` API. Expected ≥1 widget::handle SpanEnter record with \
         window_id field != 1 (WindowId::MAIN). Pre-P4.INFRA1 \
         `HeadlessHarness::dispatch_event` hard-coded WindowId::MAIN and no \
         `dispatch_event_to` method existed; got count={count} from \
         {} total records",
        records.len()
    );
}
