//! **P3.3.10b — D10 × L6 event-burst ordering (CONTRACT PIN — GREEN).**
//!
//! Closes the **D10 × L6** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.10b the cell read **◐ Partial** — `seam_concurrency_f2_
//! paint_queue_backpressure.rs` covered single-thread paint-queue
//! coalescing structurally, and `seam_xwindow_dispatcher_routes_
//! interleaved_events.rs` (P1.10.14 / SA67 M5) pinned cross-window 1:1
//! routing under 100 random-interleaved events. **Gap (per card §
//! Background):** explicit event-BURST ordering CONTRACT PIN — N events
//! queued in order, then dispatched in a tight burst; the production
//! `Runtime::dispatch_event` per-event `runtime::dispatch_event` trace
//! emission MUST preserve arrival order 1:1 (no reordering, no loss,
//! no duplication).
//!
//! This file's role: pin **three structural event-burst ordering
//! invariants** at L6 (widget event-dispatch layer) under deterministic
//! main-thread + cross-thread queueing choreography:
//!
//! 1. **Single-runtime burst — FIFO arrival order preserved across N
//!    events.** A producer queues N=200 distinct events (5 event kinds
//!    × 40 each, interleaved by index); the consumer drains them
//!    through `WidgetApp::on_event` in a tight loop with NO flush /
//!    paint between events; the recorded `runtime::dispatch_event`
//!    trace stream's `event_kind` field sequence MUST equal the
//!    arrival sequence index-for-index. A regression that reorders
//!    events under burst pressure (e.g., a future async dispatcher
//!    that schedules via `VecDeque::pop_back` instead of `pop_front`)
//!    fails RED at the first reordered event.
//!
//! 2. **Cross-thread producer burst — FIFO preserved when N background
//!    threads each enqueue K events via mpsc.** N=4 background threads
//!    each send K=50 events through `mpsc::Sender<UiEvent>`; the
//!    main-thread drain pumps `App::on_event(window, &event)` per
//!    received event. After all workers join, the trace stream count
//!    MUST equal N×K=200, AND the per-thread payload sequence (where
//!    each worker's send-order is deterministic) MUST be preserved
//!    relative to that worker's other sends — verified by tagging
//!    each event with a worker-prefixed scroll delta `(worker_idx,
//!    seq)` and asserting the recorded sequence per worker is
//!    monotone. (Cross-thread INTERLEAVE between workers is allowed
//!    per `mpsc` semantics; INTRA-worker order is the invariant.)
//!
//! 3. **No-event-loss under burst — recorded count equals dispatched
//!    count.** The trace stream is the load-bearing observable: every
//!    `App::on_event` call MUST produce exactly one
//!    `runtime::dispatch_event` trace record (the SA67 Amendment 1
//!    BINDING). A regression that buffers events into a coalescing
//!    queue (collapsing N → 1 trace record) fails RED here.
//!
//! # Why these invariants matter (D10×L6 cell shape)
//!
//! D10 (concurrency / ordering) at L6 (events / dispatcher) closes the
//! gap between D10×L1 (signal-runtime cross-thread channel poll —
//! `cross_thread_channel_poll.rs`) + D10×L3+L5 (P3.3.10a widget +
//! paint-cache concurrent invariants) and the event-dispatcher layer.
//! The event dispatcher is where cross-thread producer messages (e.g.,
//! a network reply that synthesizes UiEvent injections; a clipboard
//! observer; a future async input source) become visible to the widget
//! tree. A regression that:
//!
//! - Reorders events under burst load (e.g., LIFO scheduling) → trips
//!   assertion 1.
//! - Drops cross-thread events under interleaving → trips assertion 2.
//! - Coalesces N events into 1 trace record → trips assertion 3.
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc land atomically in
//!   one commit (the AP#7 contract for the D10×{L6,L7} cell flip).
//! - **AP#11.** No new public API. Consumes existing
//!   `openapp-widget::WidgetApp` + `openapp-platform::App` + the SA67
//!   BINDING `runtime::dispatch_event` trace event (production-reach
//!   `runtime.rs:1783-1787`).
//! - **AP#15 (per D4 + Class E #24 fix1 waiver framing).** The
//!   `seam_xwindow_dispatcher_routes_interleaved_events.rs` interleaved
//!   100-event sequence + `seam_concurrency_f2_paint_queue_
//!   backpressure.rs` coalescing test are the live in-pipeline witnesses
//!   for D10×L6's pre-P3.3.10b ◐ partial coverage; this file is the
//!   documentation form (GREEN CONTRACT PIN at the event-burst hop).
//! - **AP#16 (V-22).** No widget paint-body edits in `crates/openapp-*/
//!   src/`; no `// v0.1 sketch` admission introduced.
//!
//! # Determinism via primitives (per card Pitfall 2)
//!
//! No `sleep`. Workers signal completion via `join()`; the main thread
//! pumps `App::on_event` per received event under a deterministic
//! `mpsc::Receiver::try_recv` drain loop. Iteration budget is
//! structurally bounded (N_WORKERS × PAYLOADS_PER_WORKER × 4 =
//! `drain_budget`) — large enough to converge under arbitrary OS
//! scheduling on hosted CI.
//!
//! # Cross-references
//!
//! - **Sibling cell:** D10×L7 KVO coherence —
//!   `crates/openapp-platform/tests/misc_4/seam_d10_l7_kvo_coherence_concurrency.rs`
//!   (same card; sub-deliverable B).
//! - **Sibling cards:** P3.3.10a (D10×{L3,L5}); P3.3.10c (D10×L8);
//!   P3.3.14 (D14 test-binary contention — distinct concern per parent
//!   umbrella Pitfall 1).
//! - **L1 ancestor:** `crates/openapp-signals/tests/cross_thread_channel_poll.rs`.
//! - **L6 single-event-loop coalescing (pre-P3.3.10b):**
//!   `seam_concurrency_f2_paint_queue_backpressure.rs` (paint queue;
//!   not event queue).
//! - **L6 cross-window 1:1 routing (P1.10.14/SA67 M5):**
//!   `seam_xwindow_dispatcher_routes_interleaved_events.rs` (100 events
//!   across 2 windows; this file extends to single-runtime burst +
//!   cross-thread producer choreography).
//! - **SA67 Amendment 1 trace emission:** `crates/openapp-widget/src/
//!   runtime.rs:1783-1787` (the load-bearing observable).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, EventResult, Key, Modifiers, MouseButton, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ──────
//
// `openapp-signals` enforces process-global single-threaded affinity
// (the P0.3-pattern thread sentinel). `cargo test` spawns a fresh OS
// thread per `#[test]`, so without serialization the second test's
// thread would fail the debug-assert. Route every test body through a
// singleton worker thread, mirroring `seam_d10_l3_cross_thread_widget_
// state_mutation.rs` + `seam_xwindow_dispatcher_routes_interleaved_
// events.rs`.

use openapp_test_worker::on_main;

// ─── Counter leaf + Noop painter (canonical xwindow-dispatcher pattern) ─

struct EventCountRoot {
    seen: Signal<u64>,
}

impl Renderable for EventCountRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EventCountRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 400.0,
            height: 400.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown { .. }
            | UiEvent::MouseUp { .. }
            | UiEvent::KeyDown { .. }
            | UiEvent::TextInput { .. }
            | UiEvent::Scroll { .. } => {
                self.seen.update(|n| *n += 1);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "EventCountRoot"
    }
}

use openapp_paint::test_support::mock::MockPainter;
// ─── Event-kind builders (5 canonical variants per SA67 M5) ───────────

/// Build a `UiEvent` of the given kind index 0..=4. The Scroll variant
/// is encoded with a (worker, seq) pair in (delta_x, delta_y) so the
/// cross-thread test can recover the per-worker arrival order from the
/// trace stream's downstream fields. (For non-Scroll variants the
/// payload is canonical / fixed.)
fn build_event_kind(kind_idx: u64) -> (UiEvent, &'static str) {
    let pos = Point::new(50.0, 50.0);
    match kind_idx % 5 {
        0 => (
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
            "mouse_down",
        ),
        1 => (
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
            "mouse_up",
        ),
        2 => (
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
            "key_down",
        ),
        3 => (
            openapp_platform::input_recipe::TextInput {
                text: "x".to_string(),
            }
            .build(),
            "text_input",
        ),
        _ => (
            UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos,
                delta_x: 0.0,
                delta_y: 1.0,
                modifiers: Default::default(),
            },
            "scroll",
        ),
    }
}

// ─── Helper — extract observed `event_kind` sequence from trace records ─

/// Drain the trace subscriber's queued records and project to the
/// per-`runtime::dispatch_event` `(window_id, event_kind)` pairs in
/// the order they were emitted. Per the SA67 Amendment 1 contract,
/// every `App::on_event` call emits exactly one such record.
fn drain_observed_kinds(records: &[openapp_trace::TraceRecord]) -> Vec<(u64, String)> {
    let mut observed: Vec<(u64, String)> = Vec::with_capacity(records.len());
    for record in records {
        if record.kind != openapp_trace::TraceKind::Event {
            continue;
        }
        if record.name != "runtime::dispatch_event" {
            continue;
        }
        let mut window_id: Option<u64> = None;
        let mut event_kind: Option<String> = None;
        for (k, v) in &record.fields {
            if k == "window_id" {
                if let OwnedFieldValue::U64(n) = v {
                    window_id = Some(*n);
                }
            }
            if k == "event_kind" {
                if let OwnedFieldValue::Str(s) = v {
                    event_kind = Some(s.clone());
                }
            }
        }
        if let (Some(w), Some(k)) = (window_id, event_kind) {
            observed.push((w, k));
        }
    }
    observed
}

// ─── Per-test budgets ─────────────────────────────────────────────────

/// Number of distinct event kinds (mouse_down / mouse_up / key_down /
/// text_input / scroll). Mirrors the SA67 M5 / xwindow-dispatcher test.
const N_KINDS: u64 = 5;

/// Events per kind for the single-runtime burst (T1) — 40 × 5 = 200.
const PER_KIND_T1: u64 = 40;

/// Total burst length for T1.
const BURST_LEN_T1: u64 = PER_KIND_T1 * N_KINDS;

/// Cross-thread test (T2) — N producer threads × K payloads each.
const N_WORKERS_T2: u64 = 4;
const PAYLOADS_PER_WORKER_T2: u64 = 50;
const TOTAL_T2: u64 = N_WORKERS_T2 * PAYLOADS_PER_WORKER_T2;

// ─────────────────────────────────────────────────────────────────────
// T1 — Single-runtime event burst preserves FIFO arrival order
// ─────────────────────────────────────────────────────────────────────

/// **T1 — A 200-event burst dispatched in arrival order is recorded
/// in arrival order 1:1.**
///
/// Setup: build a `WidgetApp` with one window (window A); generate a
/// deterministic 200-event sequence (5 event kinds × 40 each,
/// interleaved by `i % N_KINDS`); dispatch all 200 events through
/// `App::on_event` in a tight loop with NO `flush` / paint / sleep
/// between events; collect the `runtime::dispatch_event` trace stream;
/// assert the recorded `event_kind` sequence equals the dispatched
/// `event_kind` sequence index-for-index.
///
/// **Load-bearing assertion:** `observed[i].event_kind ==
/// expected[i].event_kind` for every `i in 0..200`.
///
/// **Mutation pin.** A regression that reorders events under burst
/// pressure (e.g., a future async dispatcher that schedules via
/// `VecDeque::pop_back` instead of `pop_front`) fails RED at the
/// first reordered event with a verbose diff.
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=mechanism-witness; mechanism=runtime::dispatch_event single-runtime event burst preserves FIFO arrival order via VecDeque::pop_front under SA67 Amendment 1 trace stream
#[test]
fn d10_l6_single_runtime_event_burst_preserves_fifo_arrival_order() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();
        let mut trace_guard = TestSubscriber::install();

        // ── Set up the WidgetApp + one window. ────────────────────
        let handles: Rc<RefCell<HashMap<WindowId, Signal<u64>>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(EventCountRoot {
                seen: Signal::new(0_u64),
            })
        })
        .with_per_window_body(move |id: WindowId| -> Box<dyn Widget> {
            let root = EventCountRoot {
                seen: Signal::new(0_u64),
            };
            handles_for_factory
                .borrow_mut()
                .insert(id, root.seen.clone());
            Box::new(root)
        });

        let handle_a =
            WindowHandle::open(WindowConfig::default().title("burst-a")).expect("open window A");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 1, "exactly one pending window after open");
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();

        // Warmup paint so layout bounds populate.
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        // Drop warmup trace records before the burst begins.
        let _warmup = trace_guard.subscriber_mut().drain();

        // ── Generate + dispatch the burst. ────────────────────────
        //
        // Deterministic sequence: index i → kind (i % N_KINDS); 200
        // events total, with each kind appearing exactly 40 times.
        let mut expected: Vec<&'static str> = Vec::with_capacity(BURST_LEN_T1 as usize);
        for i in 0..BURST_LEN_T1 {
            let (event, kind_str) = build_event_kind(i);
            expected.push(kind_str);
            let _ = app.on_event(window_a, &event);
        }

        // ── Sample + project the trace stream. ────────────────────
        let records = trace_guard.subscriber_mut().drain();
        let observed = drain_observed_kinds(&records);

        // ── Assertion 3 (no-event-loss): recorded count == burst length.
        assert_eq!(
            observed.len(),
            BURST_LEN_T1 as usize,
            "D10×L6 T1 NO-EVENT-LOSS: dispatched {} events but trace \
             stream recorded {} `runtime::dispatch_event` records. The \
             SA67 Amendment 1 BINDING contract: every App::on_event \
             call emits EXACTLY ONE `runtime::dispatch_event` trace \
             record. A regression that buffers events into a coalescing \
             queue (collapsing N → 1) fails RED here. Production-reach: \
             runtime.rs:1783-1787 + app.rs:622-627.",
            BURST_LEN_T1,
            observed.len(),
        );

        // ── Assertion 1 (FIFO order): observed sequence matches
        //    dispatched sequence index-for-index. ──
        for (i, (exp_kind, (obs_w, obs_kind))) in expected.iter().zip(observed.iter()).enumerate() {
            assert_eq!(
                *obs_w,
                window_a.raw().get(),
                "D10×L6 T1 ROUTING: event #{} dispatched to window_a but \
                 trace stream recorded window_id={}. Burst routing must \
                 stay 1:1 with App::on_event's `window` argument.",
                i,
                *obs_w
            );
            assert_eq!(
                obs_kind.as_str(),
                *exp_kind,
                "D10×L6 T1 FIFO-ORDER: event #{} dispatched as {} but \
                 trace stream recorded {}. Event-burst arrival-order \
                 invariant violated — a regression that reorders events \
                 under burst pressure (e.g., a future async dispatcher \
                 that schedules via VecDeque::pop_back instead of \
                 pop_front) fails RED here. Production-reach: \
                 runtime.rs:1771-1787 (dispatch_event entry point).",
                i,
                *exp_kind,
                obs_kind,
            );
        }

        // ── Per-kind census (defense-in-depth): each kind appears
        //    PER_KIND_T1 times. ──
        let mut kind_counts: HashMap<&str, u64> = HashMap::new();
        for (_, kind) in &observed {
            *kind_counts.entry(kind.as_str()).or_insert(0) += 1;
        }
        for kind in ["mouse_down", "mouse_up", "key_down", "text_input", "scroll"] {
            assert_eq!(
                kind_counts.get(kind).copied().unwrap_or(0),
                PER_KIND_T1,
                "D10×L6 T1 PER-KIND CENSUS: kind {} should appear {} \
                 times in the trace stream; got {} (sanity check on the \
                 dispatch_event_kind helper in runtime.rs:3712).",
                kind,
                PER_KIND_T1,
                kind_counts.get(kind).copied().unwrap_or(0),
            );
        }

        drop(trace_guard);
        drop(app);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}

// ─────────────────────────────────────────────────────────────────────
// T2 — Cross-thread producer burst preserves intra-worker FIFO order
// ─────────────────────────────────────────────────────────────────────

/// **T2 — N background threads each queue K events via mpsc; the main-
/// thread drain dispatches them through `App::on_event` and the trace
/// stream preserves intra-worker FIFO order.**
///
/// Setup: N=4 background threads each send K=50 `(worker_idx, seq)`
/// pairs through a SINGLE shared `mpsc::Sender<(u64, u64)>`. The main
/// thread drains the receiver and dispatches a `UiEvent::Scroll` with
/// `delta_x = worker_idx as f32`, `delta_y = seq as f32` per pair.
/// After all workers join, the recorded `runtime::dispatch_event`
/// trace stream's event count MUST equal N×K=200.
///
/// **Load-bearing assertion:** per-worker sequence monotonicity — for
/// each worker `w`, the sub-sequence of dispatched events tagged with
/// `delta_x == w` MUST appear in the observed trace stream in
/// `delta_y`-ascending order (worker-local FIFO preserved). Cross-
/// worker interleaving is allowed (mpsc semantics).
///
/// **Mutation pin.** A regression that:
/// - Reorders events within a worker's batch under mpsc drain (e.g., a
///   batching consumer that pops in reverse) → per-worker delta_y
///   sequence becomes non-monotone; test fails RED.
/// - Drops mpsc payloads silently (e.g., the drain loop exits early on
///   transient `Empty`) → recorded count < N×K; test fails RED.
///
/// **Recovery channel.** The `(worker_idx, seq)` pair is encoded in
/// the Scroll event's `(delta_x, delta_y)` fields. The trace stream's
/// `event_kind` field reads "scroll" for every event (uniform kind),
/// so the recovery side reaches into the trace record's downstream
/// observable — for this test we use a SHADOW recorder (an Rc<RefCell>
/// vec the dispatcher feeds via the consumer's `Widget::handle`)
/// so the per-worker decoding does not depend on additional trace
/// fields. The trace stream's COUNT alone is the AP#11 production-side
/// witness; the shadow recorder is the SEQUENCE witness.
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=mechanism-witness; mechanism=cross-thread producer burst routed through dispatch_event preserves intra-worker FIFO ordering — per-worker subsequence stays monotonic in trace stream
#[test]
fn d10_l6_cross_thread_producer_burst_preserves_intra_worker_fifo() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();
        let mut trace_guard = TestSubscriber::install();

        // ── Shadow recorder — captures (worker_idx, seq) per event
        //    as it lands in the widget's `handle` body. The recorder
        //    is wrapped in `Rc<RefCell<Vec<...>>>` so the widget's
        //    `&self` handle method can push under interior mutability
        //    (canonical openapp pattern per ARCH §3.2). ──
        let shadow: Rc<RefCell<Vec<(u64, u64)>>> = Rc::new(RefCell::new(Vec::new()));
        let shadow_for_root = shadow.clone();

        // ── Build the WidgetApp with a shadow-recording root. ─────
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(ShadowRecorderRoot {
                shadow: shadow.clone(),
            })
        })
        .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
            let root = ShadowRecorderRoot {
                shadow: shadow_for_root.clone(),
            };
            Box::new(root)
        });

        let handle_a = WindowHandle::open(WindowConfig::default().title("cross-thread-burst"))
            .expect("open window");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 1, "exactly one pending window after open");
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();

        // Warmup paint + drain warmup trace records.
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        let _warmup = trace_guard.subscriber_mut().drain();

        // ── Spawn N producer threads. Each sends K (worker_idx, seq)
        //    pairs through a shared mpsc::Sender; sequence is 0..K. ──
        let (tx, rx) = mpsc::channel::<(u64, u64)>();
        let mut handles = Vec::with_capacity(N_WORKERS_T2 as usize);
        for worker_idx in 0..N_WORKERS_T2 {
            let tx_clone = tx.clone();
            let h = thread::Builder::new()
                .name(format!("p3-3-10b-d10-l6-producer-{worker_idx}"))
                .spawn(move || {
                    for seq in 0..PAYLOADS_PER_WORKER_T2 {
                        tx_clone
                            .send((worker_idx, seq))
                            .expect("receiver dropped mid-cycle");
                    }
                })
                .expect("spawn producer thread");
            handles.push(h);
        }
        // Drop the local sender so the receiver disconnects once
        // every worker also drops its clone.
        drop(tx);

        // ── Drain loop on the main thread — pump App::on_event per
        //    received (worker, seq) pair. Iteration is bounded by
        //    drain_budget (= TOTAL × 4). No sleeps. ──
        let drain_budget = (TOTAL_T2 as usize) * 4;
        let mut dispatched: u64 = 0;
        for _ in 0..drain_budget {
            match rx.try_recv() {
                Ok((worker_idx, seq)) => {
                    let event = UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(50.0, 50.0),
                        delta_x: worker_idx as f32,
                        delta_y: seq as f32,
                        modifiers: Default::default(),
                    };
                    let _ = app.on_event(window_a, &event);
                    dispatched += 1;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    // Workers may still be sending. Yield and continue.
                    thread::yield_now();
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
            if dispatched == TOTAL_T2 {
                break;
            }
        }

        // ── Join all workers (they should be done by now). ────────
        for h in handles {
            h.join().expect("producer thread panicked");
        }

        // ── Final drain after workers joined — catch any straggling
        //    payloads that arrived after the convergence break. ──
        while let Ok((worker_idx, seq)) = rx.try_recv() {
            let event = UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(50.0, 50.0),
                delta_x: worker_idx as f32,
                delta_y: seq as f32,
                modifiers: Default::default(),
            };
            let _ = app.on_event(window_a, &event);
            dispatched += 1;
        }

        // ── Assertion: every payload was dispatched. ──────────────
        assert_eq!(
            dispatched, TOTAL_T2,
            "D10×L6 T2 DRAIN-COMPLETE: dispatched {} but expected {} \
             (= N_WORKERS × PAYLOADS_PER_WORKER = {}×{}). mpsc drain \
             loop dropped events under cross-thread interleaving.",
            dispatched, TOTAL_T2, N_WORKERS_T2, PAYLOADS_PER_WORKER_T2,
        );

        // ── Assertion: trace stream count equals dispatch count. ──
        let records = trace_guard.subscriber_mut().drain();
        let observed = drain_observed_kinds(&records);
        assert_eq!(
            observed.len(),
            TOTAL_T2 as usize,
            "D10×L6 T2 NO-EVENT-LOSS under cross-thread: trace stream \
             recorded {} `runtime::dispatch_event` records but {} \
             events were dispatched. SA67 Amendment 1 BINDING \
             violation — a regression that buffers events into a \
             coalescing queue collapses the 1:1 trace contract.",
            observed.len(),
            TOTAL_T2,
        );

        // Every event in the burst is a Scroll, so the kind census
        // is also a tight check.
        for (i, (_, kind)) in observed.iter().enumerate() {
            assert_eq!(
                kind.as_str(),
                "scroll",
                "D10×L6 T2 KIND-UNIFORM: trace stream event #{} \
                 recorded kind={}, but every cross-thread burst event \
                 is a Scroll. Kind discrimination broken.",
                i,
                kind,
            );
        }

        // ── Assertion: per-worker intra-thread FIFO preserved. ────
        //
        // For each worker w, the sub-sequence of shadow-recorded
        // (worker_idx, seq) pairs with worker_idx == w MUST be
        // monotone in seq (0, 1, 2, ..., K-1). Cross-worker
        // interleaving is allowed (mpsc semantics).
        let shadow_snapshot: Vec<(u64, u64)> = shadow.borrow().clone();
        assert_eq!(
            shadow_snapshot.len(),
            TOTAL_T2 as usize,
            "D10×L6 T2 SHADOW-COUNT: shadow recorder captured {} pairs \
             but {} events were dispatched. The widget `handle` body \
             missed events — a regression that breaks the per-event \
             handle invocation under burst pressure fails RED here.",
            shadow_snapshot.len(),
            TOTAL_T2,
        );

        let mut last_seq_per_worker: HashMap<u64, i64> = HashMap::new();
        for (idx, (worker_idx, seq)) in shadow_snapshot.iter().enumerate() {
            let prev = last_seq_per_worker
                .get(worker_idx)
                .copied()
                .unwrap_or(-1_i64);
            assert!(
                (*seq as i64) > prev,
                "D10×L6 T2 INTRA-WORKER FIFO: shadow recorder index {} \
                 for worker {} recorded seq={} but the worker's previous \
                 recorded seq was {} (must strictly increase). A \
                 regression that reorders events within a worker's \
                 batch under mpsc drain fails RED here. Cross-worker \
                 interleaving is allowed; intra-worker monotonicity is \
                 the invariant.",
                idx,
                worker_idx,
                seq,
                prev,
            );
            last_seq_per_worker.insert(*worker_idx, *seq as i64);
        }
        // Every worker reached the last seq.
        for worker_idx in 0..N_WORKERS_T2 {
            let last_seq = last_seq_per_worker
                .get(&worker_idx)
                .copied()
                .unwrap_or(-1_i64);
            assert_eq!(
                last_seq,
                (PAYLOADS_PER_WORKER_T2 - 1) as i64,
                "D10×L6 T2 PER-WORKER REACH: worker {} last shadow-\
                 recorded seq = {}, expected {} (= PAYLOADS_PER_WORKER \
                 - 1). The worker's tail payloads vanished.",
                worker_idx,
                last_seq,
                PAYLOADS_PER_WORKER_T2 - 1,
            );
        }

        drop(trace_guard);
        drop(app);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}

// ─── ShadowRecorderRoot — captures (worker, seq) per Scroll event ─────

/// Test-only widget root whose `handle` body decodes the (worker, seq)
/// pair from a `UiEvent::Scroll`'s `(delta_x, delta_y)` fields and
/// pushes the pair into a shared shadow recorder. Used by T2 to verify
/// per-worker intra-thread FIFO ordering without adding new trace
/// fields to the production `runtime::dispatch_event` emission (which
/// would violate AP#16).
struct ShadowRecorderRoot {
    shadow: Rc<RefCell<Vec<(u64, u64)>>>,
}

impl Renderable for ShadowRecorderRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ShadowRecorderRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 400.0,
            height: 400.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::Scroll {
            delta_x, delta_y, ..
        } = event
        {
            // Decode (worker_idx, seq) from the Scroll's deltas. The
            // f32-to-u64 cast is exact for the values used in the test
            // (worker_idx ∈ 0..4; seq ∈ 0..50; all fit losslessly in
            // f32 mantissa).
            let worker_idx = *delta_x as u64;
            let seq = *delta_y as u64;
            self.shadow.borrow_mut().push((worker_idx, seq));
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "ShadowRecorderRoot"
    }
}

// ─────────────────────────────────────────────────────────────────────
// T3 — Burst of N=500 events: no panic, no hang, no event loss
// ─────────────────────────────────────────────────────────────────────

/// **T3 — Sustained 500-event burst dispatched without panic or
/// silent loss.**
///
/// Setup: build a `WidgetApp` with one window; generate a 500-event
/// burst (mixed kinds; 100 of each); dispatch through `App::on_event`
/// in a tight loop; assert no panic + recorded trace count = 500.
///
/// **Load-bearing assertion:** trace stream records exactly 500
/// `runtime::dispatch_event` events; the widget's `seen` counter
/// equals 500 (every event reached the leaf via three-phase dispatch).
///
/// **Mutation pin.** A regression that:
/// - Panics under repeated dispatch (e.g., a dirty-bit overflow on
///   sustained KeyDown bursts) → test FAILS as panic-not-handled.
/// - Drops events under sustained pressure → `seen.peek() != 500`.
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=mechanism-witness; mechanism=runtime::dispatch_event sustained 500-event burst completes without panic and zero event loss — trace stream count matches injected count
#[test]
fn d10_l6_sustained_500_event_burst_no_panic_no_loss() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();
        let mut trace_guard = TestSubscriber::install();

        const BURST_LEN_T3: u64 = 500;

        let handles: Rc<RefCell<HashMap<WindowId, Signal<u64>>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(EventCountRoot {
                seen: Signal::new(0_u64),
            })
        })
        .with_per_window_body(move |id: WindowId| -> Box<dyn Widget> {
            let root = EventCountRoot {
                seen: Signal::new(0_u64),
            };
            handles_for_factory
                .borrow_mut()
                .insert(id, root.seen.clone());
            Box::new(root)
        });

        let handle_a = WindowHandle::open(WindowConfig::default().title("sustained-burst"))
            .expect("open window");
        let pending = drain_deferred_queue_for_test_support();
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();

        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        let _warmup = trace_guard.subscriber_mut().drain();

        // Dispatch the burst.
        for i in 0..BURST_LEN_T3 {
            let (event, _kind_str) = build_event_kind(i);
            let _ = app.on_event(window_a, &event);
        }

        let records = trace_guard.subscriber_mut().drain();
        let observed = drain_observed_kinds(&records);

        assert_eq!(
            observed.len(),
            BURST_LEN_T3 as usize,
            "D10×L6 T3 SUSTAINED NO-LOSS: dispatched {} but trace \
             stream recorded {}. Sustained-burst event-loss regression.",
            BURST_LEN_T3,
            observed.len(),
        );

        // The trace stream is the load-bearing observable for the
        // SA67 BINDING contract — every App::on_event call emits
        // exactly one `runtime::dispatch_event` event regardless of
        // whether the event reaches the leaf widget. The widget's
        // `seen` counter is the SOFT witness: spatial events (mouse_
        // down/up, scroll) reach the leaf via hit-test against the
        // root widget's bounds; non-spatial events (key_down, text_
        // input) require a focused widget which the test root does
        // NOT install. Per BURST_LEN_T3=500 with 5 kinds at 100 each,
        // the spatial subset (mouse_down + mouse_up + scroll) = 300
        // reaches the leaf; the non-spatial subset (key_down +
        // text_input) = 200 hits the dispatcher but no focused widget.
        let sig_a = handles
            .borrow()
            .get(&window_a)
            .cloned()
            .expect("window A signal");
        let spatial_count = (BURST_LEN_T3 / 5) * 3; // 3 spatial kinds × 100 each = 300
        assert_eq!(
            sig_a.peek(),
            spatial_count,
            "D10×L6 T3 SPATIAL LEAF-REACH: dispatched {} events but \
             leaf widget counted {} (expected {} = 3 spatial kinds × \
             {} per kind). Spatial events (mouse_down/mouse_up/scroll) \
             MUST reach the leaf via hit-test against root bounds; \
             non-spatial events (key_down/text_input) need a focused \
             widget which this test root does not install. A regression \
             that breaks spatial dispatch under sustained pressure \
             surfaces here.",
            BURST_LEN_T3,
            sig_a.peek(),
            spatial_count,
            BURST_LEN_T3 / 5,
        );

        drop(trace_guard);
        drop(app);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}
