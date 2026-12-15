//! **P1.10.14 / SA67 — M5 (dispatcher integrity under cross-window event storm).**
//!
//! **Producer:** 100 synthetic events of mixed types (MouseDown,
//! MouseUp, KeyDown, TextInput, Scroll) targeting windows A and B in
//! random-interleaved order. The RNG is a fixed-seed xorshift; the
//! 100-event sequence is therefore deterministic.
//!
//! **Consumer:** the `runtime::dispatch_event` trace event (Amendment 1
//! BINDING — added to production by SA67 atomic per AP#7); each event
//! carries `window_id: u64` + `event_kind: &str`. The 1:1 ordered
//! correspondence between the dispatched sequence and the recorded
//! event stream is the LOAD-BEARING witness.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/app.rs:442-447` — `App::on_event` impl:
//!   `self.runtimes.get_mut(&window).map(|r| r.dispatch_event(event))`.
//!   Dispatch is keyed by WindowId on EVERY call; no shared "current
//!   window" cell anywhere in the impl.
//! - `crates/openapp-widget/src/runtime.rs:493-505` — `Runtime::dispatch_event`
//!   emits `runtime::dispatch_event` event with `window_id` field equal
//!   to `self.window_id.raw().get()` (SA67 BINDING — Amendment 1).
//!
//! **v0.1 contract pin.** `App::on_event(window, event)` routes
//! EXCLUSIVELY to `window`'s runtime. There is no shared "current
//! window" state in the dispatcher; interleaving has no effect on
//! routing correctness.
//!
//! **Mutation-resistance witness.** (a) Mutating `Runtime::dispatch_event`
//! to emit a HARDCODED `window_id` value (e.g., always `1`) would break
//! the per-event correspondence — half the recorded events would
//! mismatch the dispatched window. (b) Mutating `App::on_event` to
//! cache `last_window` and consult it on the next call would similarly
//! break the 1:1 correspondence. Either mutation: M5 FAILS RED.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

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

// ── Singleton-worker-thread routing (Q27 / Staff Adj 5). ────────────

use openapp_test_worker::on_main;

/// Hand-rolled xorshift64 PRNG (per the P1.10.14 card Pitfall 5 —
/// avoid the `rand` dev-dep if the workspace doesn't already pin it,
/// which the openapp workspace does NOT). Period 2^64 - 1. Same
/// algorithm as Marsaglia's xorshift64.
struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    fn new(seed: u64) -> Self {
        // xorshift requires non-zero state; the documented seed is
        // non-zero by construction (`0x1010_1414_0000_0001`).
        debug_assert!(seed != 0);
        Self { state: seed }
    }
    fn next_u64(&mut self) -> u64 {
        // Marsaglia xorshift64 — same constants as `xorshift_rng` crate.
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }
    /// Coin flip — picks window A (false) or window B (true).
    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
    /// Returns 0..N (inclusive 0, exclusive N).
    fn next_below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

/// Counter leaf — tracks how many events landed in this widget's
/// runtime arena via its Widget::handle. (Not strictly required
/// for M5's load-bearing trace-event assertion, but a useful sanity
/// witness: the event-count signal MUST match the dispatched count
/// for that window's window_id.)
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
        // Count every dispatched event reaching the widget. Some
        // event kinds (FocusGained/Lost emitted by focus-change
        // drains) might be unrelated to our injected sequence, so we
        // ONLY count the kinds we inject below. Mouse-move +
        // non-tested variants are ignored.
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
/// Build the next deterministic event of a given kind. The kind index
/// (0..=4) maps to the 5 event variants M5 covers.
fn build_event(kind: u64) -> (UiEvent, &'static str) {
    let pos = Point::new(50.0, 50.0);
    match kind % 5 {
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

/// **M5 — Dispatcher integrity under interleaved cross-window event
/// storm.** A fixed-seed RNG produces 100 (window, event) pairs; the
/// test dispatches them via `App::on_event` and asserts the
/// `runtime::dispatch_event` trace stream's `window_id` + `event_kind`
/// fields match the dispatched pairs in order.
#[test]
fn seam_xwindow_dispatcher_routes_interleaved_events() {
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

        // TestSubscriber MUST be installed before any dispatch so we
        // capture the SA67-required `runtime::dispatch_event` events
        // from the very first dispatch.
        let mut trace_guard = TestSubscriber::install();

        let handles: Rc<RefCell<std::collections::HashMap<WindowId, Signal<u64>>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new(|| {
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
            WindowHandle::open(WindowConfig::default().title("dispatch-a")).expect("open A");
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("dispatch-b")).expect("open B");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();
        let window_b = handle_b.id();

        // Warmup paint to populate layout bounds for hit-test.
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);

        // Clear the trace buffer so warmup paint events don't pollute
        // the assertion. The subsequent dispatch sequence is the
        // load-bearing window into the production routing path.
        let _warmup_drain = trace_guard.subscriber_mut().drain();

        // ── Generate 100 deterministic (window, event_kind) pairs. ──
        const SEQ_LEN: usize = 100;
        const SEED: u64 = 0x1010_1414_0000_0001;
        let mut rng = XorShift64::new(SEED);

        // The expected sequence the test computes as it dispatches;
        // each entry pairs the target window_id (u64) and the
        // expected `event_kind` discriminator. M5's load-bearing
        // assertion compares this against the recorded trace stream.
        let mut expected: Vec<(u64, &'static str)> = Vec::with_capacity(SEQ_LEN);
        let mut count_a = 0_u64;
        let mut count_b = 0_u64;

        for _ in 0..SEQ_LEN {
            let to_b = rng.next_bool();
            let kind_idx = rng.next_below(5);
            let (event, kind_str) = build_event(kind_idx);
            let window = if to_b { window_b } else { window_a };
            if to_b {
                count_b += 1;
            } else {
                count_a += 1;
            }
            expected.push((window.raw().get(), kind_str));
            let _ = app.on_event(window, &event);
        }

        // ── Pin down expected per-window counts (documented for
        //    fixed seed determinism — if seed changes, counts shift). ──
        assert_eq!(
            count_a + count_b,
            SEQ_LEN as u64,
            "M5 sanity — total events equals sequence length"
        );

        // ── Sample the recorded trace stream. ───────────────────────
        let records = trace_guard.subscriber_mut().drain();

        // Filter to only the `runtime::dispatch_event` named events
        // (SA67 Amendment 1 emission). Extract (window_id, event_kind).
        let mut observed: Vec<(u64, String)> = Vec::with_capacity(SEQ_LEN);
        for record in &records {
            if record.kind != openapp_trace::TraceKind::Event {
                continue;
            }
            if record.name != "runtime::dispatch_event" {
                continue;
            }
            let mut window_id: Option<u64> = None;
            let mut event_kind: Option<String> = None;
            for (k, v) in &record.fields {
                if *k == "window_id" {
                    if let OwnedFieldValue::U64(n) = v {
                        window_id = Some(*n);
                    }
                }
                if *k == "event_kind" {
                    if let OwnedFieldValue::Str(s) = v {
                        event_kind = Some(s.clone());
                    }
                }
            }
            if let (Some(w), Some(k)) = (window_id, event_kind) {
                observed.push((w, k));
            }
        }

        // ── LOAD-BEARING — observed count matches dispatched count. ──
        assert_eq!(
            observed.len(),
            SEQ_LEN,
            "M5 BINDING — runtime::dispatch_event emission MUST fire \
             exactly once per `App::on_event` call. Got {} observed \
             events, expected {}. Mutation target: remove the \
             openapp_trace::event! emission at runtime.rs:493 (SA67 \
             Amendment 1) — under that mutation observed.len() == 0, \
             test FAILS RED. Production-reach: runtime.rs:493-505 \
             SA67 BINDING dispatch entry-point emission.",
            observed.len(),
            SEQ_LEN
        );

        // ── LOAD-BEARING — 1:1 ORDERED correspondence between
        //    expected and observed. The dispatched window_id MUST
        //    match the recorded window_id at every index. ──
        for (i, ((exp_w, exp_kind), (obs_w, obs_kind))) in
            expected.iter().zip(observed.iter()).enumerate()
        {
            assert_eq!(
                *obs_w, *exp_w,
                "M5 BINDING — event #{} dispatched to window_id={} but \
                 trace stream recorded window_id={}. Dispatcher routing \
                 broke 1:1 correspondence under interleaved sequence. \
                 Mutation target: replace `self.window_id.raw().get()` \
                 in the runtime.rs:493-505 emission with a hardcoded \
                 constant (e.g., always 1u64) — under that mutation \
                 EVERY recorded window_id collapses to 1, test FAILS \
                 RED for the first event that's actually dispatched to \
                 window_id != 1. Production-reach: runtime.rs:493 + \
                 app.rs:443-447 (HashMap routing).",
                i, *exp_w, *obs_w
            );
            assert_eq!(
                *obs_kind, *exp_kind,
                "M5 BINDING — event #{} kind discriminator mismatch: \
                 dispatched={}, recorded={}",
                i, *exp_kind, *obs_kind
            );
        }

        // ── Per-window event-count signal sanity (defense-in-depth). ──
        let sig_a = handles
            .borrow()
            .get(&window_a)
            .cloned()
            .expect("A's signal");
        let sig_b = handles
            .borrow()
            .get(&window_b)
            .cloned()
            .expect("B's signal");
        // The Widget::handle path increments seen for MouseDown,
        // MouseUp, KeyDown, TextInput, Scroll — all 5 of our kinds.
        // For events that hit-test resolves to the leaf widget. Spatial
        // events (mouse_down/up/scroll) need hit-test resolution against
        // bounds; non-spatial (key_down/text_input) need a focused
        // widget. NOT every dispatched event lands in the leaf — but
        // the trace-event count above is exhaustive. We assert the
        // signal counts as a soft witness: NEITHER signal exceeds its
        // dispatched count.
        assert!(
            sig_a.peek() <= count_a,
            "M5 sanity — A's seen count ({}) does NOT exceed dispatched \
             count ({})",
            sig_a.peek(),
            count_a
        );
        assert!(
            sig_b.peek() <= count_b,
            "M5 sanity — B's seen count ({}) does NOT exceed dispatched \
             count ({})",
            sig_b.peek(),
            count_b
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
