//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — phase5.0-a11y **A2** (action-path wake-gap)
//! (behavioral pumped witness — idle ActionRequest must wake a real frame)
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase5.0-a11y A2** lands the production
//! wake-predicate term that consults the AccessKit action queue. This is
//! the BEHAVIORAL pumped witness for A2: a runtime/exit-code RED (the
//! subprocess runs to completion and reports the live observation), NOT a
//! compile or setup failure. It owns the end-to-end "idle action → real
//! frame fires → target handler runs" observation through the real pumped
//! loop. Its unit-test companion is the behavioral RED in
//! `crates/openapp-widget/tests/spec_2/spec_red_a11y_action_wake_gap.rs`.
//!
//! ── On-disk gap (re-derived on this tree, HEAD 88fae71d) ─────────────
//!
//! An inbound AccessKit `ActionRequest` is enqueued by
//! `ForwardingActionHandler::do_action` → `self.router.at_thread_send(req)`
//! (`crates/openapp-widget/src/adapter_handle.rs:302-303`), a pure
//! `Sender::send` (`accessibility_publish.rs:683-688`). It is drained
//! ONLY at `Runtime::tick` step-1a (`runtime.rs:7109-7114`:
//! `if let Some(handle) = self.adapter_handle.as_ref() {
//! drain_pending_actions(handle.router()) }`), whose `Action::Click` arm
//! synthesizes a positional `MouseDown`/`MouseUp` at the target widget's
//! bounds centre and `dispatch_event`s it to that widget's
//! `Widget::handle` (`runtime.rs:7115-7152`).
//!
//! But the `about_to_wait` wake predicate at
//! **`crates/openapp-widget/src/app.rs:1585`** is exactly:
//!
//! ```text
//! if SignalRuntime::has_pending() || openapp_async::has_queued_main_thread_work() {
//!     NextWake::Soon
//! } else {
//!     NextWake::Idle
//! }
//! ```
//!
//! — ZERO router/action/adapter term (the entire `about_to_wait` body,
//! app.rs:1467-1590, was grepped: no router/action/adapter reach). And
//! `NextWake::Idle` maps to `winit::ControlFlow::Wait` with NO
//! `request_redraw` fan-out (`crates/openapp-platform/src/app.rs:1117-1121`
//! only fans `request_redraw` on `NextWake::Soon`). So on a truly idle
//! window — no dirty signals, no queued async work — an enqueued
//! `ActionRequest`:
//!   1. never flips the predicate to `Soon`, so
//!   2. no `request_redraw` fires, so
//!   3. no `RedrawRequested` → no `App::draw` → no `Runtime::tick`, so
//!   4. step-1a never drains the queue, so
//!   5. the synthetic `MouseDown` is never dispatched, so
//!   6. the target widget's `Widget::handle` spy stays `false`.
//!
//! Latent on a stock build because the path is doubly dead behind A1 (the
//! macOS adapter never *activates*), but the wake gap itself is greenable
//! by A2's predicate code ALONE: this probe installs a TEST-SUPPORT
//! `AdapterHandle` (the `register_action_handler` + `at_thread_send`
//! channel-poll seam, NO live VoiceOver), so the only thing standing
//! between the idle enqueue and the dispatched click is the missing wake
//! term — which is exactly what A2 adds.
//!
//! ── Why a subprocess (winit recreation latch) ────────────────────────
//!
//! winit 0.30 latches `EVENT_LOOP_CREATED` process-globally on the first
//! `EventLoop` construction and never resets it; the `test-real-winit`
//! runner already owns this process's loop. So this probe re-execs the
//! xtask binary with the `pumped-action-wake-probe` subcommand — a fresh
//! process whose first (and only) event-loop owner is
//! `openapp_platform::run_app_pumped`. See `pumped_ledger1`'s module
//! rustdoc for the full latch rationale.
//!
//! ── The band-aid-immune observable (AP#15 T7) ────────────────────────
//!
//! Per AP#15 T7, `NextWake::Soon` is NOT band-aid-immune (a band-aid can
//! satisfy a `NextWake` return value). This witness therefore asserts the
//! REAL downstream effect, never a wake-return proxy:
//!
//!   * The probe wraps the production `openapp::WidgetApp` and DELEGATES
//!     `about_to_wait` verbatim to it (`self.inner.about_to_wait()`) — it
//!     NEVER forces `NextWake::Soon` itself. The ONLY code that can
//!     schedule a frame after the idle enqueue is the production wake
//!     predicate under test.
//!   * After the window has materialized, drawn at least one real
//!     softbuffer/Skia frame, and *settled to idle* (the production
//!     `about_to_wait` returned `NextWake::Idle` at least once), the probe
//!     enqueues exactly ONE `Action::Click` `ActionRequest` targeting the
//!     root `AxButton`'s published `NodeId` via
//!     `handle.router().at_thread_send(req)` — the EXACT channel a real
//!     `accesskit_macos::Adapter` `ActionHandler` feeds — and then issues
//!     NO further stimulus.
//!   * The observable is a spy `Rc<Cell<bool>>` flipped INSIDE the root
//!     `AxButton`'s live `Widget::handle` body. It flips iff the
//!     real frame fired AND step-1a drained the queue AND the synthetic
//!     click reached the target — i.e. iff the wake predicate scheduled a
//!     frame on the idle action. No `tick` is called by the probe; the
//!     dispatch can only happen through the real pumped loop.
//!
//! ── Exit-code protocol (subprocess → scenario) ───────────────────────
//!
//! - `0` — A2 FIXED: a real frame fired after the idle enqueue AND the
//!   target `AxButton`'s `handle()` spy flipped (the wake predicate woke
//!   the loop on the pending action, step-1a drained it, the click
//!   dispatched). The scenario PASSES.
//! - `3` — A2 OBSERVED LIVE (today's expected RED): the window
//!   materialized, drew, settled to idle, and `about_to_wait` ran AFTER
//!   the enqueue, but NO frame/dispatch followed — the spy stayed
//!   `false`. The idle action did not wake the loop. The scenario FAILS
//!   with the diagnostic.
//! - `1` — INCONCLUSIVE: the seam never reached a drawable/idle MAIN
//!   window, the adapter install path did not run, or the probe never
//!   reached the post-enqueue idle observation point (cannot witness A2).
//!
//! ── AP#18 revert-replay ──────────────────────────────────────────────
//!
//! When A2 wires the third wake arm
//! (`|| self.runtimes.values().any(|rt| rt.has_pending_ax_actions())` at
//! app.rs:1585, reading the new `ActionRequestRouter` pending counter),
//! this probe greens (exit 0). REVERTING that arm (restoring the two-term
//! predicate) re-deadens the idle wake → the spy stays `false` → the
//! probe re-REDs at exit 3. The spy is a live `Widget::handle`
//! observable, not a `NextWake` / `drained.len()` proxy, so a band-aid
//! that merely returns `Soon` without the genuine pending-driven path
//! cannot satisfy it on a truly idle loop.
//!
//! ── DO NOT delete / DO NOT #[ignore] ─────────────────────────────────
//!
//! This is an intentional pre-wiring RED gate, registered un-`#[ignore]`'d
//! by design so the `test-real-winit` runner surfaces it as the live
//! ship-gate for the A2 action-path wake gap. Do NOT delete it, comment
//! it out, weaken/invert its assertion, or skip its registration. It
//! greens ONLY when the real A2 wake-predicate wiring lands; its FAILED
//! line IS the live observation report.
//!
//! ── Registry ─────────────────────────────────────────────────────────
//!
//! `docs/build/phase5.0-a11y/INDEX.md` (entry A2). Source entry:
//! `docs/build/phase5.0-a11y/PLAN_ENTRIES.md` § "A2 — Action-path
//! wake-gap + §12.9 threading-doc foldback". Unit-test companion:
//! `crates/openapp-widget/tests/spec_2/spec_red_a11y_action_wake_gap.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use openapp::Painter;
use openapp_geo::{Size, WidgetId};
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget};

use crate::error::TestError;
use crate::runner::RealWinitHarness;

/// Subprocess exit code meaning "seam worked; A2 observed live" — the
/// window drew + settled idle + `about_to_wait` ran after the enqueue,
/// but the idle action did NOT wake a frame so the target handler never
/// ran.
pub const EXIT_A2_OBSERVED: i32 = 3;

/// Title of the probe's MAIN window.
const MAIN_TITLE: &str = "xtask pumped-action-wake (phase5.0-a11y A2) probe";

/// Pump budget. Generous for "window appears + first redraw + signal
/// flush settles to idle + post-enqueue idle observation"; the probe
/// finishes well under this on a healthy host (it drives the real loop to
/// quiescence twice). Matches the `pumped_ledger1` 150-tick budget class.
const PROBE_MAX_TICKS: u32 = 240;

/// Per-pump-tick timeout — the same 8 ms cadence as the runner's
/// per-tick budget. On an idle (`Wait`) pump this is the upper bound the
/// loop sleeps before returning control to the pump loop so the probe's
/// `about_to_wait` advances its state machine each round.
const PROBE_TICK_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(8);

/// How many consecutive production-`Idle` `about_to_wait` returns the
/// probe waits for before deciding the window is quiescent. >1 so a single
/// transient `Idle` between warmup signal flushes does not trip early.
const IDLE_SETTLE_THRESHOLD: u32 = 8;

/// How many consecutive `about_to_wait` rounds with NO new `App::draw`
/// the probe requires before enqueuing. This is the load-bearing
/// confounder guard: macOS sends OS-driven `RedrawRequested` frames
/// (window exposure / first-paint / focus) INDEPENDENT of the framework's
/// `request_redraw`, which would run `tick` → drain → dispatch the action
/// and false-green the witness. Waiting for the window to go draw-quiet
/// drains that exposure burst, so after the enqueue a frame fires ONLY if
/// something schedules one — and the verdict additionally requires the
/// PRODUCTION wake predicate to have returned `Soon` post-enqueue (see
/// `saw_soon_after_enqueue`), so a stray OS frame cannot count as a wake.
const DRAW_QUIET_SETTLE_ROUNDS: u32 = 40;

/// The BOUNDED post-enqueue observation window, in pump rounds. A wired
/// A2 fires the wake frame within ~1-2 rounds (next `about_to_wait` →
/// `Soon` → `request_redraw` → frame); this is generous slack for the
/// loaded-host / Skia path. It is deliberately SMALL so a far-later
/// periodic frame (theme/async) — which would drain the stale queued
/// action and confound the spy — lands OUTSIDE the window and cannot
/// count. The spy is snapshotted at the window boundary, then MAIN is
/// closed to end the run.
const POST_ENQUEUE_OBSERVE_ROUNDS: u32 = 12;

// ── Fixture: a button-shaped leaf that publishes an AccessKit node AND
//    flips a spy `Cell<bool>` whenever its `handle()` body runs. Mirrors
//    the P4.11.18b unit witness's `AxButton` so the published `NodeId` is
//    `node_id_for(id) = NodeId(id.raw())` and an inbound `Action::Click`
//    can target it. ───────────────────────────────────────────────────
struct AxButton {
    label: &'static str,
    /// Flipped `true` the first time this widget's `handle()` runs — the
    /// band-aid-immune observable shared with the probe `App`.
    handled: Rc<Cell<bool>>,
}

impl Renderable for AxButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}

impl Widget for AxButton {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp::space::Committed>,
    ) -> EventResult {
        // The spy: an event reached THIS widget's handler. On an idle
        // window with NO other stimulus, the ONLY event that can arrive is
        // the synthetic MouseDown/MouseUp the step-1a drain dispatches for
        // the enqueued `Action::Click` — which only runs if the wake
        // predicate scheduled a frame on the pending action.
        self.handled.set(true);
        EventResult::Handled
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

/// Discard backend mirroring the production `NoopAdapterBackend` — keeps
/// the __test-support `AdapterHandle` free of the macOS version-split
/// outbound path (independent of this inbound wake gap; the same shape
/// the P4.11.18b unit witness uses).
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// `node_id_for` mirror (production: `accessibility_publish.rs:310-312`):
/// the published `NodeId` is the `WidgetId`'s raw value, so the inbound
/// `ActionRequest::target_node` recovers the target `WidgetId` via the
/// step-1a `NonZeroU64::new(req.target_node.0)` round-trip.
fn node_id_for(id: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

/// Probe `App`: wraps the production `openapp::WidgetApp` and DELEGATES
/// every `App` trait method to it (so the production `about_to_wait` wake
/// predicate is the one under test — verbatim), while interposing the A2
/// probe state machine: install a __test-support `AdapterHandle` on MAIN
/// after `window_created`, wait for the window to settle to idle, enqueue
/// ONE `ActionRequest`, and observe whether a real frame + dispatch
/// follows.
struct ActionWakeProbeApp {
    /// The real production orchestrator. Its `about_to_wait` is the wake
    /// predicate this witness gates on.
    inner: openapp::WidgetApp,
    /// Shared spy flipped inside the root `AxButton`'s `handle()`.
    spy: Rc<Cell<bool>>,
    /// The router clone the probe keeps so it can `at_thread_send` into
    /// the SAME channel the installed `AdapterHandle` drains.
    router: Arc<ActionRequestRouter>,
    /// The root `AxButton`'s `WidgetId` (the `WidgetApp::new` root), read
    /// once the MAIN runtime exists. The probe targets its published
    /// `NodeId`.
    target_id: Option<WidgetId>,
    /// MAIN's `WindowHandle`, stashed in `window_created` so the probe can
    /// close the window at the end of the bounded post-enqueue observation
    /// window — ending the run BEFORE any later periodic frame (theme /
    /// async / power) can drain the queued action and confound the spy.
    main_handle: Option<WindowHandle>,

    // ── observation state ──
    /// `about_to_wait` tick counter (the probe's clock).
    ticks: u32,
    /// Window ids `window_created` fired for.
    window_created_ids: Vec<WindowId>,
    /// Deduped window ids that received at least one `draw`.
    draw_ids: Vec<WindowId>,
    /// Whether the probe installed its __test-support adapter on MAIN.
    adapter_installed: bool,
    /// Consecutive production-`Idle` `about_to_wait` returns observed
    /// (resets to 0 on any non-`Idle` return). When this reaches
    /// `IDLE_SETTLE_THRESHOLD` the window's wake predicate is quiescent.
    consecutive_idle: u32,
    /// The `ticks` value at the most recent `App::draw` (any window). The
    /// probe enqueues only once `ticks - last_draw_tick` exceeds
    /// `DRAW_QUIET_SETTLE_ROUNDS`, so the OS exposure-repaint burst has
    /// drained and a post-enqueue frame can be attributed to the wake.
    last_draw_tick: u32,
    /// Tick the single `ActionRequest` was enqueued (`None` until then).
    enqueue_tick: Option<u32>,
    /// Whether the PRODUCTION `about_to_wait` returned `NextWake::Soon`
    /// WITHIN the bounded post-enqueue observation window. This is the
    /// wake-path attribution: a GREEN verdict requires this true (the
    /// predicate observed the pending action in the rounds immediately
    /// after the enqueue), so a later periodic frame whose `Soon` lands
    /// outside the window cannot count.
    saw_soon_in_window: bool,
    /// The spy state CAPTURED at the end of the bounded observation window
    /// (`POST_ENQUEUE_OBSERVE_ROUNDS` rounds after the enqueue), NOT at end
    /// of run. This is the load-bearing observable: a wired A2 fires the
    /// wake frame within ~1-2 rounds so the spy is `true` here; an unwired
    /// A2 leaves it `false` here even though a much-later periodic frame
    /// would eventually drain the stale queued action.
    spy_at_window_end: Option<bool>,
    /// Whether the probe has issued the MAIN close that ends the run.
    closed: bool,
    /// Draw count snapshot at enqueue time, used only for the report.
    draws_at_enqueue: u32,
    /// Total `draw` calls observed (any window) — report colour.
    draw_calls: u32,
}

impl ActionWakeProbeApp {
    fn new() -> Self {
        let spy = Rc::new(Cell::new(false));
        let spy_for_body = Rc::clone(&spy);
        let body = move || {
            openapp::WidgetApp::root(AxButton {
                label: "A2 Target",
                handled: Rc::clone(&spy_for_body),
            })
        };
        // The production umbrella constructor: installs the default
        // factories + the real async spawner + the real event-loop waker,
        // and roots `body` at MAIN. Its `about_to_wait` forwards to the
        // inner `openapp_widget::WidgetApp` wake predicate (app.rs:1585) —
        // the exact code A2 changes.
        let inner = openapp::WidgetApp::new(body);
        // The router the probe enqueues through. A no-op main-thread
        // handler is all the __test-support path needs (the step-1a drain's
        // OWN inbound routing — not this closure — dispatches the click;
        // the closure is the queue-feeder, mirroring app.rs:1773).
        let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
        Self {
            inner,
            spy,
            router,
            target_id: None,
            main_handle: None,
            ticks: 0,
            window_created_ids: Vec::new(),
            draw_ids: Vec::new(),
            adapter_installed: false,
            consecutive_idle: 0,
            last_draw_tick: 0,
            enqueue_tick: None,
            saw_soon_in_window: false,
            spy_at_window_end: None,
            closed: false,
            draws_at_enqueue: 0,
            draw_calls: 0,
        }
    }
}

impl App for ActionWakeProbeApp {
    fn primary_window(&self) -> WindowId {
        self.inner.primary_window()
    }

    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        self.inner.on_event(window, event)
    }

    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        if !self.draw_ids.contains(&window) {
            self.draw_ids.push(window);
        }
        self.draw_calls += 1;
        // Stamp the most-recent draw tick so `about_to_wait`'s draw-quiet
        // settle gate can wait out the OS exposure-repaint burst before
        // enqueuing the idle action.
        self.last_draw_tick = self.ticks;
        // Delegate the real frame (layout + paint + Runtime::tick, whose
        // step-1a drain is the seam the wake must reach).
        self.inner.draw(window, painter, size);
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Once the MAIN runtime exists, read the root `AxButton`'s
        // `WidgetId` (the `WidgetApp::new` root) and install the
        // __test-support `AdapterHandle` so the step-1a drain runs against a
        // queue the probe can feed. Install AFTER the inner
        // `window_created` (handled below) has run its own macOS install,
        // so the probe's mock wins (last set_adapter_handle wins).
        if !self.adapter_installed {
            if let Some(runtime) = self.inner.inner_mut().runtime_mut(WindowId::MAIN) {
                if let Some(root) = runtime.root() {
                    self.target_id = Some(root);
                    let handle =
                        AdapterHandle::new(Box::new(NoopBackend), Arc::clone(&self.router));
                    runtime.set_adapter_handle(handle);
                    self.adapter_installed = true;
                }
            }
        }

        // Delegate to the PRODUCTION wake predicate. This is the value the
        // witness gates on — the probe never substitutes its own wake.
        let wake = self.inner.about_to_wait();
        let is_soon = matches!(wake, NextWake::Soon);

        let main_drew = self.draw_ids.contains(&WindowId::MAIN);
        let draw_quiet_rounds = self.ticks.saturating_sub(self.last_draw_tick);

        if self.enqueue_tick.is_none() {
            // Pre-enqueue: settle the window. Track consecutive production
            // `Idle` returns AND wait out the OS exposure-repaint burst
            // (no new draw for `DRAW_QUIET_SETTLE_ROUNDS`). Both must hold
            // so the loop is genuinely quiescent — no pending signal work
            // AND no OS frame in flight — before the single enqueue.
            if matches!(wake, NextWake::Idle) {
                self.consecutive_idle += 1;
            } else {
                self.consecutive_idle = 0;
            }
            if self.adapter_installed
                && main_drew
                && self.consecutive_idle >= IDLE_SETTLE_THRESHOLD
                && draw_quiet_rounds >= DRAW_QUIET_SETTLE_ROUNDS
            {
                if let Some(target) = self.target_id {
                    // Enqueue exactly ONE inbound `Action::Click` targeting
                    // the root's published `NodeId` — exactly what a
                    // VoiceOver "press" feeds through
                    // `accesskit_macos::Adapter`'s `ActionHandler` →
                    // `at_thread_send`. NO other stimulus is issued after
                    // this point.
                    let req = accesskit::ActionRequest {
                        action: accesskit::Action::Click,
                        target_tree: accesskit::TreeId::ROOT,
                        target_node: node_id_for(target),
                        data: None,
                    };
                    self.router.at_thread_send(req);
                    self.enqueue_tick = Some(self.ticks);
                    self.draws_at_enqueue = self.draw_calls;
                }
            }
        } else if let Some(enq) = self.enqueue_tick {
            // Post-enqueue: observe a BOUNDED window. A wired A2 fires the
            // wake frame within ~1-2 rounds (the very next `about_to_wait`
            // sees the pending action → `Soon` → `request_redraw` → a real
            // frame whose step-1a drain dispatches the click → the spy
            // flips). An unwired A2 leaves the loop in `Wait`, so within
            // this short window no frame fires and the spy stays `false`.
            //
            // Bounding the observation is load-bearing: the queued action
            // is drained by ANY later frame, and a stock `openapp::WidgetApp`
            // emits an occasional periodic frame (theme follow-system /
            // async drive tick) hundreds of rounds later. Capturing the spy
            // at the window boundary — then closing MAIN to end the run —
            // attributes the dispatch to the wake only if it happened
            // promptly, never to a far-later periodic frame.
            let in_window = self.ticks.saturating_sub(enq) <= POST_ENQUEUE_OBSERVE_ROUNDS;
            if in_window {
                if is_soon {
                    // The production predicate answered `Soon` inside the
                    // window — the wake-path attribution. Only A2's term can
                    // make the predicate return `Soon` on this otherwise-
                    // idle window (no dirty signals, no queued async work in
                    // these rounds; the only new pending state is the
                    // enqueued AccessKit action).
                    self.saw_soon_in_window = true;
                }
            } else if self.spy_at_window_end.is_none() {
                // Window closed: snapshot the spy and close MAIN so the run
                // ends before any later periodic frame can drain the stale
                // queued action and flip the spy post-hoc.
                self.spy_at_window_end = Some(self.spy.get());
                if !self.closed {
                    if let Some(h) = self.main_handle.take() {
                        h.close();
                        self.closed = true;
                    }
                }
            }
        }

        // Return the PRODUCTION wake verbatim. If A2's term is wired, the
        // pending action makes this `Soon` → `request_redraw` →
        // `RedrawRequested` → a real frame whose step-1a drain dispatches
        // the click → the spy flips. If not (today), it stays `Idle` →
        // `Wait` → no frame → the spy never flips. The probe NEVER coerces
        // this to `Soon` itself.
        wake
    }

    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        self.inner.create_window(config)
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        self.inner.on_window_close(window)
    }

    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        self.window_created_ids.push(id);
        if id == WindowId::MAIN {
            // Stash MAIN's handle so the probe can close the window at the
            // end of the bounded observation window (ends the run before a
            // later periodic frame can confound the spy).
            self.main_handle = Some(handle.clone());
        }
        // Run the production per-window allocation + install path FIRST
        // (on macOS this may install a real `accesskit_macos` adapter via
        // `ns_view_ptr()`); the probe's own __test-support adapter install
        // in `about_to_wait` runs after and overwrites it, so the queue
        // the probe feeds is the one the drain reads.
        self.inner.window_created(id, config, handle);
    }

    fn clear_color(&self, window: WindowId) -> openapp::Color {
        self.inner.clear_color(window)
    }
}

/// Subprocess body for the `pumped-action-wake-probe` subcommand: drive
/// the `ActionWakeProbeApp` (wrapping a real `openapp::WidgetApp`) through
/// `run_app_pumped` on this fresh process's main thread, then report the
/// observation + return the exit code per the module-level protocol.
///
/// A real macOS window flashes briefly while the probe pumps — expected.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 360.0,
        height: 220.0,
    });

    let probe = match run_app_pumped(
        config,
        ActionWakeProbeApp::new(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-action-wake] run_app_pumped failed: {e}");
            return 1;
        }
    };

    // The load-bearing observable: the spy state captured at the END of
    // the bounded post-enqueue observation window (NOT at end of run — a
    // far-later periodic frame would drain the stale queued action and
    // flip the run-end spy regardless of the wake path).
    let spy_in_window = probe.spy_at_window_end;
    let final_spy = probe.spy.get();
    let post_enqueue_draws = probe.draw_calls.saturating_sub(probe.draws_at_enqueue);

    let fmt_ids = |ids: &[WindowId]| -> String {
        let raws: Vec<u64> = ids.iter().map(|id| id.raw().get()).collect();
        format!("{raws:?}")
    };
    eprintln!(
        "[pumped-action-wake] pumped {} ticks max ({}ms per tick)",
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT.as_millis()
    );
    eprintln!(
        "[pumped-action-wake] ticks={} window_created={} draw_windows={} draw_calls={} \
         adapter_installed={} target_id={:?} consecutive_idle={} last_draw_tick={} \
         enqueue_tick={:?} saw_soon_in_window={} spy_at_window_end={:?} \
         post_enqueue_draws={} final_spy={} closed={}",
        probe.ticks,
        fmt_ids(&probe.window_created_ids),
        fmt_ids(&probe.draw_ids),
        probe.draw_calls,
        probe.adapter_installed,
        probe.target_id.map(|id| id.raw().get()),
        probe.consecutive_idle,
        probe.last_draw_tick,
        probe.enqueue_tick,
        probe.saw_soon_in_window,
        spy_in_window,
        post_enqueue_draws,
        final_spy,
        probe.closed,
    );

    // Seam-liveness gate: conclusive ONLY if the real loop reached a
    // drawable MAIN window, installed the adapter, enqueued the idle
    // action on a quiescent loop, and completed the bounded observation
    // window (so `spy_at_window_end` was captured).
    let main_drew = probe.draw_ids.contains(&WindowId::MAIN);
    if probe.ticks == 0 || !main_drew || !probe.adapter_installed {
        eprintln!(
            "[pumped-action-wake] INCONCLUSIVE: the pumped loop never reached a \
             drawable MAIN window with the __test-support adapter installed — cannot \
             witness the A2 action wake gap"
        );
        return 1;
    }
    if probe.enqueue_tick.is_none() {
        eprintln!(
            "[pumped-action-wake] INCONCLUSIVE: the window never reached a quiescent \
             state ({IDLE_SETTLE_THRESHOLD} consecutive production-`Idle` returns AND \
             {DRAW_QUIET_SETTLE_ROUNDS} draw-quiet rounds), so the idle \
             `ActionRequest` was never enqueued — the witness needs a draw-quiet, \
             signal-quiet loop to isolate the wake gap from warmup/exposure activity"
        );
        return 1;
    }
    let Some(spy_at_end) = spy_in_window else {
        eprintln!(
            "[pumped-action-wake] INCONCLUSIVE: the bounded \
             {POST_ENQUEUE_OBSERVE_ROUNDS}-round observation window never completed \
             (tick budget exhausted right after the enqueue) — raise PROBE_MAX_TICKS"
        );
        return 1;
    };

    // GREEN requires BOTH the genuine downstream effect (the spy flipped
    // WITHIN the bounded window) AND the wake-path attribution (the
    // production predicate answered `Soon` within the window). Requiring
    // both, and bounding the window, is what makes the witness immune to a
    // far-later periodic frame: such a frame drains the stale queued action
    // outside the window, so it can flip the run-end spy but neither
    // `spy_at_window_end` nor `saw_soon_in_window`.
    if spy_at_end && probe.saw_soon_in_window {
        eprintln!(
            "[pumped-action-wake] A2 FIXED: the idle `ActionRequest` woke a real \
             frame within the bounded window (the production `about_to_wait` returned \
             `Soon` after the enqueue) and the target `AxButton`'s `handle()` ran \
             (step-1a drained the queued action; the synthetic click dispatched)"
        );
        return 0;
    }
    if spy_at_end && !probe.saw_soon_in_window {
        eprintln!(
            "[pumped-action-wake] INCONCLUSIVE: the target handler ran within the \
             window (spy flipped) but the production `about_to_wait` NEVER returned \
             `Soon` in the window — the draining frame was an OS-driven \
             `RedrawRequested` (window exposure/focus), NOT a wake the predicate \
             scheduled. Cannot attribute the dispatch to the A2 wake path; re-run \
             (raise DRAW_QUIET_SETTLE_ROUNDS if this recurs)"
        );
        return 1;
    }

    // `spy_at_window_end == false` after a clean draw-quiet enqueue + a
    // completed bounded observation window: the idle action did NOT wake a
    // frame within the window. This is today's RED.
    eprintln!(
        "[pumped-action-wake] A2 OBSERVED LIVE: after enqueuing ONE `Action::Click` \
         `ActionRequest` on the quiescent MAIN window with NO other stimulus, NO \
         frame fired within the bounded {POST_ENQUEUE_OBSERVE_ROUNDS}-round window \
         and the target handler never ran (spy_at_window_end={spy_at_end}, \
         saw_soon_in_window={}, {post_enqueue_draws} post-enqueue draws total). The \
         `about_to_wait` wake predicate (crates/openapp-widget/src/app.rs:1585) does \
         not consult the AccessKit action queue, so the enqueued action never flips \
         the wake to `Soon`, no `request_redraw` fires, `tick` never runs, and the \
         step-1a drain never dispatches the click. See \
         docs/build/phase5.0-a11y/PLAN_ENTRIES.md § A2.",
        probe.saw_soon_in_window
    );
    EXIT_A2_OBSERVED
}

/// Registered `test-real-winit` scenario: re-exec the current xtask binary
/// with the `pumped-action-wake-probe` subcommand (fresh process — see the
/// module rustdoc for the winit recreation-latch rationale), forward its
/// report, and translate its exit code into the house PASSED/FAILED
/// result.
///
/// EXPECTED TODAY: FAILED with "A2 OBSERVED LIVE" — this scenario is the
/// behavioral RED witness for the phase5.0-a11y A2 action-path wake gap
/// and flips GREEN when the production wake-predicate term lands.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers in
/// the standard `TestFn` table.
pub fn action_wake_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    let exe = std::env::current_exe()
        .map_err(|e| TestError::Other(format!("current_exe() failed: {e}")))?;
    let output = std::process::Command::new(&exe)
        .arg("pumped-action-wake-probe")
        .output()
        .map_err(|e| {
            TestError::Other(format!(
                "failed to spawn pumped action-wake probe subprocess {}: {e}",
                exe.display()
            ))
        })?;

    // Forward the probe's report so the observation lands in the runner's
    // output stream.
    eprint!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));

    match output.status.code() {
        Some(0) => Ok(()),
        Some(code) if code == EXIT_A2_OBSERVED => Err(TestError::Assertion(
            "A2 OBSERVED LIVE: an inbound `Action::Click` ActionRequest enqueued on \
             an otherwise-idle window (via the __test-support AdapterHandle router's \
             at_thread_send) did NOT wake a frame — the target widget's \
             Widget::handle never ran. The about_to_wait wake predicate \
             (crates/openapp-widget/src/app.rs:1585) consults only \
             SignalRuntime::has_pending() and openapp_async::has_queued_main_thread_work(), \
             never the AccessKit action queue, so on an idle window the enqueued \
             action never flips the wake to Soon and the step-1a drain never \
             dispatches it. See docs/build/phase5.0-a11y/PLAN_ENTRIES.md § A2."
                .to_owned(),
        )),
        code => Err(TestError::Other(format!(
            "pumped action-wake probe subprocess inconclusive (exit {code:?}) — the \
             seam did not reach a drawable+idle MAIN window with the adapter \
             installed and one action enqueued; see the forwarded \
             [pumped-action-wake] report above"
        ))),
    }
}
